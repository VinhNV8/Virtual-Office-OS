//! Web UI (G3 xem, G4 CEO điều hành). Server chỉ nghe 127.0.0.1. Trang đọc từ index SQLite;
//! file `office/` là gốc, đổi file thì `watch` dựng lại index và trang tự tải lại.
//! Nút bấm của CEO chỉ **ghi file** (`ops`), commit git, rồi dựng lại index; không ghi thẳng vào DB.

mod data;
pub mod fmt;
mod pages;
mod proposals;
mod repo;
mod room;
mod chat;
mod settings;

use crate::config::{Config, Workers};
use crate::dispatcher;
use crate::model::RunExit;
use crate::model::{Issue, Level};
use crate::guard::Snapshot;
use crate::live::LiveEvent;
use crate::ops::{Ceo, Change, NewRequest, Plan, TaskAction};
use crate::runner::{self, Events, Outcome, Spec};
use crate::store::Office;
use crate::{git, index, rules};
use anyhow::Result;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub struct Inner {
    pub root: PathBuf,
    pub db: PathBuf,
    started: u128,
    version: AtomicU64,
    issues: Mutex<Vec<Issue>>,
    config: Mutex<Option<Config>>,
    refresh_lock: Mutex<()>,
    write_lock: Mutex<()>,
    fingerprint: Mutex<Option<u64>>,
    flash: Mutex<Option<Flash>>,
    /// Các lần chạy đang diễn ra: tối đa `workers` (vo.toml), vùng ghi không trùng nhau
    active: Mutex<Vec<Arc<RunHandle>>>,
    /// Mọi lần chạy từ khi mở server (cho màn Live)
    runs: Mutex<HashMap<String, Arc<RunHandle>>>,
    pub run_opts: Mutex<runner::Options>,
    /// Dispatcher tự động (G6)
    pub auto: Mutex<Auto>,
    /// Hàng đợi tính lại mỗi lần dữ liệu đổi (màn Tổng quan)
    queue: Mutex<Vec<dispatcher::Item>>,
    /// Đánh thức vòng Dispatcher ngay (xong 1 lần chạy, CEO thao tác, bấm Tiếp tục)
    wake: tokio::sync::Notify,
    /// "Hôm nay" cố định cho các trang web (chỉ test đặt, để dữ liệu mẫu không bị trôi ra ngoài khoảng 7 ngày). `None` = ngày của máy
    pub today: Mutex<Option<chrono::NaiveDate>>,
}

/// Trạng thái Dispatcher tự động.
#[derive(Debug, Clone, Default)]
pub struct Auto {
    /// Vòng tự chạy đã bật (chỉ `vo serve`; test gọi `tick` tay)
    pub looping: bool,
    /// CEO bấm Tạm dừng. Lưu ở `.vo/dispatcher-paused` nên mở lại vẫn giữ
    pub paused: bool,
    /// Tạm dừng vì bị giới hạn gói, tới giờ này thì tự chạy lại
    pub until: Option<chrono::NaiveDateTime>,
    /// Số lần bị giới hạn gói liên tiếp (thời gian chờ tăng gấp đôi mỗi lần)
    pub strikes: u32,
    /// Lúc đặt đợt tạm dừng hiện tại (việc bắt đầu trước lúc này bị giới hạn thì cùng 1 đợt)
    pub limited_at: Option<chrono::NaiveDateTime>,
    /// `workers = "auto"`: mức đã học. Lưu ở `.vo/workers-auto` nên mở lại vẫn giữ
    pub adapt: dispatcher::Adapt,
    /// Việc Dispatcher làm gần nhất, hoặc lý do không chạy được
    pub last: String,
    /// Báo cáo / sao lưu tự động gần nhất (G7)
    pub chores: String,
    /// G12.4: giới hạn gói theo từng bộ não. Bộ não đang bị giới hạn thì vai trò của nó chạy bằng bộ não dự phòng
    /// (`fallback`) hoặc chờ. Chỉ khi mọi bộ não đang dùng đều bị giới hạn thì cả Dispatcher tạm dừng (`until`)
    pub limits: std::collections::BTreeMap<crate::brain::Brain, Limit>,
}

/// Giới hạn gói của 1 bộ não (G12.4).
#[derive(Debug, Clone, Default)]
pub struct Limit {
    /// Tới giờ này thì dùng lại được
    pub until: Option<chrono::NaiveDateTime>,
    /// Số đợt bị giới hạn liên tiếp (thời gian chờ tăng gấp đôi mỗi đợt)
    pub strikes: u32,
    /// Lúc đặt đợt hiện tại (việc bắt đầu trước lúc này bị giới hạn thì cùng 1 đợt)
    pub limited_at: Option<chrono::NaiveDateTime>,
}

impl Limit {
    pub fn active(&self, now: chrono::NaiveDateTime) -> bool {
        self.until.is_some_and(|u| now < u)
    }
}

/// Bộ não sẽ chạy việc của vai trò `role` lúc `now` (G12.4): bộ não của vai trò, hoặc bộ não dự phòng nếu bộ não của vai trò
/// đang bị giới hạn gói. `Err(lý do)` = cả 2 đều không dùng được, việc phải chờ.
pub fn pick_brain(
    cfg: &Config,
    limits: &std::collections::BTreeMap<crate::brain::Brain, Limit>,
    role: &crate::config::AgentCfg,
    cmd: runner::Cmd,
    now: chrono::NaiveDateTime,
) -> std::result::Result<crate::brain::Brain, String> {
    let busy = |b: &crate::brain::Brain| limits.get(b).filter(|l| l.active(now)).and_then(|l| l.until);
    let Some(u) = busy(&role.brain) else { return Ok(role.brain) };
    let why = format!("{} hết lượt gói tới {}", role.brain.label(), u.format("%H:%M"));
    match role.fallback.filter(|f| *f != role.brain) {
        Some(f) if cmd == runner::Cmd::Reply && !f.supports_room(cfg) => Err(format!("{why}, bộ não dự phòng {} chưa trả lời được trong phòng dự án", f.label())),
        Some(f) => match busy(&f) {
            None => Ok(f),
            Some(u2) => Err(format!("{why}, bộ não dự phòng {} cũng hết lượt tới {}", f.label(), u2.format("%H:%M"))),
        },
        None => Err(why),
    }
}

/// 1 lần chạy agent do web khởi động.
pub struct RunHandle {
    pub spec: Spec,
    pub events: Events,
    stop: tokio::sync::watch::Sender<bool>,
    /// File CEO sửa qua web trong lúc chạy: không tính là của agent
    external: Mutex<BTreeSet<String>>,
    /// Các lần chạy khác diễn ra cùng lúc (dù chỉ 1 đoạn): file trong vùng của chúng không tính là của agent này
    peers: Mutex<Vec<runner::Peer>>,
    pub outcome: Mutex<Option<Result<Outcome, String>>>,
}

impl RunHandle {
    pub fn done(&self) -> bool {
        self.outcome.lock().unwrap().is_some()
    }
}

/// Thông báo hiện 1 lần ở đầu trang sau khi CEO thao tác.
#[derive(Debug, Clone)]
pub struct Flash {
    pub msg: String,
    pub error: bool,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl AppState {
    pub fn new(root: PathBuf) -> Self {
        let db = index::db_path(&root);
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        AppState(Arc::new(Inner {
            root,
            db,
            started,
            version: AtomicU64::new(0),
            issues: Mutex::new(vec![]),
            config: Mutex::new(None),
            refresh_lock: Mutex::new(()),
            write_lock: Mutex::new(()),
            fingerprint: Mutex::new(None),
            flash: Mutex::new(None),
            active: Mutex::new(vec![]),
            runs: Mutex::new(HashMap::new()),
            run_opts: Mutex::new(runner::Options::default()),
            auto: Mutex::new(Auto::default()),
            queue: Mutex::new(vec![]),
            wake: tokio::sync::Notify::new(),
            today: Mutex::new(None),
        }))
        .load_paused()
    }

    fn paused_file(&self) -> PathBuf {
        self.0.root.join(".vo").join("dispatcher-paused")
    }

    fn adapt_file(&self) -> PathBuf {
        self.0.root.join(".vo").join("workers-auto")
    }

    fn save_adapt(&self, a: &dispatcher::Adapt) {
        let f = self.adapt_file();
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(&f, format!("{}\n{}\n", a.limit, a.note));
    }

    fn load_paused(self) -> Self {
        let mut a = self.0.auto.lock().unwrap();
        a.paused = self.paused_file().is_file();
        // `.vo/workers-auto`: dòng 1 = mức đã học, dòng 2 = lần đổi gần nhất
        if let Ok(t) = std::fs::read_to_string(self.adapt_file()) {
            let mut l = t.lines();
            a.adapt.limit = l.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
            a.adapt.note = l.next().unwrap_or("").to_string();
        }
        drop(a);
        self
    }

    /// Đọc lại toàn bộ `office/`, kiểm tra, dựng lại index. Gọi lúc khởi động và khi file đổi.
    /// Chỉ tăng số phiên bản (trang tự tải lại) khi file thật sự đổi so với lần trước.
    pub fn refresh(&self) -> Result<index::Counts> {
        let _g = self.0.refresh_lock.lock().unwrap();
        let o = Office::load(&self.0.root);
        let issues = rules::validate(&o);
        let mut c = index::open(&self.0.db)?;
        let n = index::reindex(&mut c, &o)?;
        let busy = self.busy();
        *self.0.queue.lock().unwrap() = o.config.as_ref().map(|cfg| dispatcher::queue(&o, cfg, runner::now(), &busy)).unwrap_or_default();
        *self.0.issues.lock().unwrap() = issues;
        fmt::set_display(o.config.as_ref());
        *self.0.config.lock().unwrap() = o.config;
        let fp = fingerprint(&self.0.root);
        let mut last = self.0.fingerprint.lock().unwrap();
        if *last != Some(fp) {
            *last = Some(fp);
            self.0.version.fetch_add(1, Ordering::SeqCst);
        }
        Ok(n)
    }

    /// Chạy 1 thao tác CEO: ghi file → commit git `office/` → dựng lại index → đặt thông báo.
    /// Các thao tác chạy lần lượt (khoá ghi), nên 2 tab bấm cùng lúc không ghi đè nhau.
    /// `target`: mã REQ/task bị thao tác (rỗng nếu tạo mới). Agent đang chạy trên đúng mã đó thì từ chối.
    pub fn apply(&self, target: &str, op: impl FnOnce(&Ceo) -> Result<Change>) -> Result<Change> {
        let _g = self.0.write_lock.lock().unwrap();
        let active = self.active_runs();
        if let Some(r) = active.iter().find(|r| !target.is_empty() && r.spec.target == target) {
            anyhow::bail!("Agent đang chạy trên {target} ({}). Chờ xong hoặc bấm Dừng rồi thao tác.", r.spec.run_id);
        }
        let ch = op(&Ceo::new(&self.0.root))?;
        for r in &active {
            r.external.lock().unwrap().extend(ch.files.iter().cloned());
        }
        let mut flash = ch.flash.clone();
        if git::is_repo(&self.0.root) {
            let g = self.config().map(|c| c.git).unwrap_or_default();
            match git::commit(&self.0.root, &ch.files, &ch.commit_message(), &g.name, &g.email) {
                Ok(h) => flash.push_str(&format!(" Commit {h}.")),
                Err(e) => flash.push_str(&format!(" (Chưa commit được git: {e})")),
            }
        }
        if let Err(e) = self.refresh() {
            flash.push_str(&format!(" (Dựng lại index lỗi: {e:#})"));
        }
        self.set_flash(&flash, false);
        self.0.wake.notify_one();
        Ok(Change { flash, ..ch })
    }

    /// Các lần chạy đang diễn ra, theo thứ tự bắt đầu.
    pub fn active_runs(&self) -> Vec<Arc<RunHandle>> {
        self.0.active.lock().unwrap().clone()
    }

    /// Các lần chạy đang diễn ra, nhìn từ việc sắp chạy (để kiểm tra trùng vùng ghi).
    pub fn busy(&self) -> Vec<runner::Peer> {
        self.active_runs().iter().map(|r| r.spec.peer()).collect()
    }

    /// Số việc được chạy cùng lúc lúc này: `[dispatcher] workers` trong vo.toml (ít nhất 1),
    /// hoặc mức tự điều chỉnh nếu `workers = "auto"` ([`dispatcher::Adapt`]).
    pub fn workers(&self) -> usize {
        match self.config().map(|c| (c.dispatcher.workers, c.dispatcher.max_workers)) {
            Some((Workers::Fixed(n), _)) => n.max(1) as usize,
            Some((Workers::Auto, max)) => self.0.auto.lock().unwrap().adapt.cap(max) as usize,
            None => 1,
        }
    }

    /// Dòng mô tả số việc chạy cùng lúc (thanh bên).
    pub fn workers_label(&self) -> String {
        match self.config().map(|c| (c.dispatcher.workers, c.dispatcher.max_workers)) {
            Some((Workers::Auto, max)) => {
                let a = self.0.auto.lock().unwrap().adapt.clone();
                let last = if a.note.is_empty() { String::new() } else { format!(" Lần đổi gần nhất: {}", a.note) };
                format!("Tối đa {} việc cùng lúc (tự điều chỉnh, trần {max}).{last}", a.cap(max))
            }
            Some((Workers::Fixed(n), _)) => format!("Tối đa {n} việc cùng lúc."),
            None => String::new(),
        }
    }

    fn auto_max(&self) -> Option<u32> {
        self.config().and_then(|c| (c.dispatcher.workers == Workers::Auto).then_some(c.dispatcher.max_workers))
    }

    pub fn run_handle(&self, id: &str) -> Option<Arc<RunHandle>> {
        self.0.runs.lock().unwrap().get(id).cloned()
    }

    /// Bắt đầu 1 lần chạy cho task/REQ `target` (G5). Trả mã RUN. Cần đang ở trong tokio runtime.
    /// Từ chối khi đã chạy đủ `workers` việc, hoặc vùng ghi trùng với 1 lần chạy đang diễn ra.
    pub fn start_run(&self, target: &str) -> Result<String> {
        self.start_run_as(target, None)
    }

    /// Như [`Self::start_run`], chạy bằng bộ não `brain` thay cho bộ não của vai trò (G12.4, [`runner::prepare_as`]).
    pub fn start_run_as(&self, target: &str, brain: Option<crate::brain::Brain>) -> Result<String> {
        let _g = self.0.write_lock.lock().unwrap();
        let active = self.active_runs();
        let chat = target.starts_with("CHAT-");
        // G17: lượt trò chuyện chỉ đọc, không chiếm chỗ `workers`; có giới hạn riêng `[intake] parallel`
        if chat {
            let par = self.config().map(|c| c.intake.parallel).unwrap_or(2).max(1) as usize;
            let chats: Vec<&Arc<RunHandle>> = active.iter().filter(|r| r.spec.cmd == runner::Cmd::Intake).collect();
            if chats.iter().any(|r| r.spec.target == target) {
                anyhow::bail!("PM đang trả lời {target}.");
            }
            if chats.len() >= par {
                anyhow::bail!("PM đang trả lời {} hội thoại khác (tối đa {par} cùng lúc). Thử lại sau ít giây.", chats.len());
            }
        }
        let tasks: Vec<&Arc<RunHandle>> = active.iter().filter(|r| r.spec.cmd != runner::Cmd::Intake).collect();
        let workers = self.workers();
        if !chat && tasks.len() >= workers {
            let ids: Vec<String> = tasks.iter().map(|r| format!("{} ({})", r.spec.run_id, r.spec.target)).collect();
            anyhow::bail!("Đang chạy đủ {workers} việc: {}. Chờ 1 việc xong (số việc chạy cùng lúc: `workers` trong vo.toml).", ids.join(", "));
        }
        let opts = self.0.run_opts.lock().unwrap().clone();
        let busy: Vec<runner::Peer> = active.iter().map(|r| r.spec.peer()).collect();
        let spec = runner::prepare_as(&self.0.root, &opts, target, runner::now(), &busy, brain)?;
        let before = Snapshot::take(&self.0.root);
        let (tx, rx) = tokio::sync::watch::channel(false);
        let h = Arc::new(RunHandle {
            spec,
            events: Events::default(),
            stop: tx,
            external: Mutex::new(BTreeSet::new()),
            peers: Mutex::new(busy),
            outcome: Mutex::new(None),
        });
        let id = h.spec.run_id.clone();
        let me = h.spec.peer();
        for r in &active {
            r.peers.lock().unwrap().push(me.clone());
        }
        self.0.active.lock().unwrap().push(h.clone());
        self.0.runs.lock().unwrap().insert(id.clone(), h.clone());
        drop(_g);
        let _ = self.refresh();

        let s = self.clone();
        tokio::spawn(async move {
            let ex = runner::execute(&s.0.root, &h.spec, &h.events, rx).await;
            let s2 = s.clone();
            let h2 = h.clone();
            let res = tokio::task::spawn_blocking(move || s2.finish_run(&h2, &before, &ex)).await;
            let res = match res {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(e) => Err(format!("lỗi nội bộ: {e}")),
            };
            let (kind, text) = match &res {
                Ok(o) => ("result", o.note.clone()),
                Err(e) => ("error", format!("Kiểm tra sau khi chạy lỗi: {e}")),
            };
            {
                let mut ev = h.events.lock().unwrap();
                let t = ev.last().map_or(0, |e| e.t);
                ev.push(LiveEvent { t, kind, text });
            }
            let exit = res.as_ref().ok().map(|o| o.exit);
            *h.outcome.lock().unwrap() = Some(res);
            s.0.active.lock().unwrap().retain(|r| !Arc::ptr_eq(r, &h));
            if let Some(e) = exit {
                s.after_run(e, h.spec.started, h.spec.brain);
            }
            let _ = s.refresh();
            s.0.wake.notify_one();
        });
        Ok(id)
    }

    /// Kiểm tra sau khi chạy + commit. Giữ khoá ghi để thao tác CEO không xen vào giữa.
    fn finish_run(&self, h: &RunHandle, before: &Snapshot, ex: &runner::Exec) -> Result<Outcome> {
        let _g = self.0.write_lock.lock().unwrap();
        let external = h.external.lock().unwrap().clone();
        let peers = h.peers.lock().unwrap().clone();
        let mut o = runner::finalize(&self.0.root, &h.spec, before, ex, &external, &peers, runner::now())?;
        for r in self.active_runs().iter().filter(|r| r.spec.run_id != h.spec.run_id) {
            r.external.lock().unwrap().extend(o.system_files.iter().cloned());
        }
        if git::is_repo(&self.0.root) {
            let g = self.config().map(|c| c.git).unwrap_or_default();
            let msg = format!("{}\n\n{}", o.commit_subject, o.note);
            match git::commit(&self.0.root, &o.files, &msg, &g.name, &g.email) {
                Ok(hash) => o.note.push_str(&format!(" Commit {hash}.")),
                Err(e) => o.note.push_str(&format!(" (Chưa commit được git: {e})")),
            }
        }
        Ok(o)
    }

    /// Sau mỗi lần chạy: bị giới hạn gói thì tạm dừng bộ não `brain` (30 → 60 → 120 → 240 phút), chạy ổn thì đặt lại.
    /// Nhiều việc chạy cùng lúc cùng bị giới hạn trong 1 đợt (bắt đầu trước khi đợt tạm dừng này được đặt) chỉ tính 1 lần.
    /// Việc đang chạy dở vẫn được làm nốt. G12.4: vai trò của bộ não khác, hoặc có bộ não dự phòng còn lượt, vẫn chạy
    /// ([`pick_brain`]); không còn vai trò nào chạy được thì cả Dispatcher tạm dừng như trước (`until`).
    fn after_run(&self, exit: RunExit, started: chrono::NaiveDateTime, brain: crate::brain::Brain) {
        let cfg = self.config();
        let base = cfg.as_ref().map(|c| c.dispatcher.rate_limit_pause_minutes).unwrap_or(30).max(1);
        let auto_max = self.auto_max();
        let others = self.active_runs().iter().filter(|r| !r.done()).count();
        let now = runner::now();
        let at = now.format("%H:%M").to_string();
        let mut a = self.0.auto.lock().unwrap();
        let wave = a.limits.get(&brain).is_some_and(|l| l.active(now) && l.limited_at.is_some_and(|t| started <= t));
        // `workers = "auto"`: chạy ổn thì có thể tăng, mỗi đợt giới hạn gói thì giảm một nửa
        let changed = match (auto_max, exit) {
            (Some(_), RunExit::RateLimited) if wave => false,
            (Some(max), RunExit::RateLimited) => a.adapt.on_limited(max, &at),
            (Some(max), RunExit::Ok) if a.until.is_none() => a.adapt.on_ok(max, &at),
            _ => false,
        };
        if changed {
            self.save_adapt(&a.adapt);
        }
        match exit {
            RunExit::RateLimited if wave => {}
            RunExit::RateLimited => {
                let l = a.limits.entry(brain).or_default();
                l.strikes += 1;
                let strikes = l.strikes;
                let mins = base * (1u64 << (strikes - 1).min(3));
                let until = now + chrono::Duration::minutes(mins as i64);
                l.until = Some(until);
                l.limited_at = Some(now);
                let mut rest = if others > 0 { format!(" {others} việc đang chạy được làm nốt.") } else { String::new() };
                if let Some(max) = auto_max {
                    rest.push_str(&format!(" Từ giờ chạy tối đa {} việc cùng lúc.", a.adapt.cap(max)));
                }
                let label = brain.label();
                let usable = cfg.as_ref().is_some_and(|c| c.agents.values().filter(|r| r.enabled).any(|r| pick_brain(c, &a.limits, r, runner::Cmd::Work, now).is_ok()));
                if usable {
                    a.last = format!("Bị giới hạn gói {label}: việc dùng {label} chờ {mins} phút (tới {}). Vai trò dùng bộ não khác, hoặc có bộ não dự phòng, vẫn chạy.{rest}", until.format("%H:%M"));
                } else {
                    // Không vai trò nào chạy được: cả Dispatcher tạm dừng tới khi 1 bộ não dùng lại được
                    let first = a.limits.values().filter_map(|l| l.until.filter(|u| now < *u)).min().unwrap_or(until);
                    a.until = Some(first);
                    a.limited_at = Some(now);
                    a.strikes = strikes;
                    a.last = format!("Bị giới hạn gói {label}: tạm dừng {mins} phút, tự chạy lại lúc {}.{rest}", first.format("%H:%M"));
                }
            }
            // Đang tạm dừng vì giới hạn gói thì 1 việc chạy dở xong ổn chưa phải là gói đã hồi
            RunExit::Ok => {
                if let Some(l) = a.limits.get_mut(&brain).filter(|l| !l.active(now)) {
                    l.strikes = 0;
                }
                if a.until.is_none() {
                    a.strikes = 0;
                }
            }
            _ => {}
        }
    }

    /// Khôi phục khi khởi động (G7.4): gọi trước khi bật Dispatcher, lúc chưa có lần chạy nào.
    /// Task kẹt ở `doing` → `todo`, lần chạy dở → ghi RUN json, rồi commit. Trả các dòng mô tả.
    pub fn recover(&self) -> Result<Vec<String>> {
        let _g = self.0.write_lock.lock().unwrap();
        if !self.active_runs().is_empty() {
            return Ok(vec![]);
        }
        let mut r = runner::recover(&self.0.root, runner::now())?;
        // Commit bị ngắt giữa chừng (app tắt sau `git add`): commit nốt, để lịch sử và bản sao lưu đủ
        if git::is_repo(&self.0.root) {
            let staged = git::staged(&self.0.root).unwrap_or_default();
            if !staged.is_empty() {
                r.notes.push(format!("Commit nốt {} file đã ghi nhưng chưa kịp commit", staged.len()));
                r.files.extend(staged);
                r.files.sort();
                r.files.dedup();
            }
        }
        if r.files.is_empty() {
            return Ok(vec![]);
        }
        let mut notes = r.notes.clone();
        if git::is_repo(&self.0.root) {
            let g = self.config().map(|c| c.git).unwrap_or_default();
            let msg = format!("system: khôi phục sau khi app tắt đột ngột

{}", r.notes.join("
"));
            if let Err(e) = git::commit(&self.0.root, &r.files, &msg, &g.name, &g.email) {
                notes.push(format!("(Chưa commit được git: {e})"));
            }
        }
        drop(_g);
        let _ = self.refresh();
        self.0.auto.lock().unwrap().last = format!("Khôi phục {} việc sau khi app tắt đột ngột.", r.notes.len());
        Ok(notes)
    }

    /// Việc định kỳ (G7.1, 7.2, 7.6): viết báo cáo ngày/tuần đến hạn, sau báo cáo ngày thì sao lưu (1 lần/ngày).
    /// Chạy cả khi Dispatcher tạm dừng. Không viết lúc agent đang chạy để số liệu trọn vẹn.
    pub fn chores(&self, now: chrono::NaiveDateTime) -> Vec<String> {
        if !self.active_runs().is_empty() {
            return vec![];
        }
        let _g = self.0.write_lock.lock().unwrap();
        let mut notes = vec![];
        let written = match crate::report::write_due(&self.0.root, now) {
            Ok(w) => w,
            Err(e) => {
                notes.push(format!("Viết báo cáo lỗi: {e:#}"));
                vec![]
            }
        };
        let cfg = self.config();
        let g = cfg.as_ref().map(|c| c.git.clone()).unwrap_or_default();
        for (kind, path) in &written {
            let what = if *kind == crate::report::Kind::Daily { "báo cáo ngày" } else { "báo cáo tuần" };
            let mut n = format!("{} {what}: {path}", now.format("%H:%M"));
            if git::is_repo(&self.0.root) && let Err(e) = git::commit(&self.0.root, std::slice::from_ref(path), &format!("report: {what} {path}"), &g.name, &g.email) {
                n.push_str(&format!(" (chưa commit: {e})"));
            }
            notes.push(n);
        }
        // G9.6: họp đứng trong phòng dự án
        match crate::standup::post_due(&self.0.root, now) {
            Ok((files, sent)) if !sent.is_empty() => {
                let mut n = format!("{} họp đứng: {}", now.format("%H:%M"), sent.join(", "));
                if git::is_repo(&self.0.root) && let Err(e) = git::commit(&self.0.root, &files, &format!("room: họp đứng {} ({})", now.format("%d/%m"), sent.join(", ")), &g.name, &g.email) {
                    n.push_str(&format!(" (chưa commit: {e})"));
                }
                notes.push(n);
            }
            Ok(_) => {}
            Err(e) => notes.push(format!("Họp đứng lỗi: {e:#}")),
        }
        // B2.5: giao ban tuần, lấy đề xuất từ task đã xong, tự duyệt việc nội bộ nhỏ
        match crate::proposal::chores(&self.0.root, now) {
            Ok(c) if !c.files.is_empty() => {
                let what = if c.notes.is_empty() { "ghi nhận task không có đề xuất".to_string() } else { c.notes.join("; ") };
                let mut n = format!("{} đề xuất: {what}", now.format("%H:%M"));
                if git::is_repo(&self.0.root) && let Err(e) = git::commit(&self.0.root, &c.files, &format!("system: đề xuất ({what})"), &g.name, &g.email) {
                    n.push_str(&format!(" (chưa commit: {e})"));
                }
                notes.push(n);
            }
            Ok(_) => {}
            Err(e) => notes.push(format!("Đề xuất lỗi: {e:#}")),
        }
        let daily = written.iter().any(|(k, _)| *k == crate::report::Kind::Daily);
        if let Some(cfg) = &cfg
            && daily
            && git::is_repo(&self.0.root)
            && git::has_commits(&self.0.root)
            && !crate::backup::done_today(&self.0.root, cfg, now)
        {
            notes.push(match crate::backup::run(&self.0.root, cfg, now) {
                Ok(d) => d.message(),
                Err(e) => format!("Sao lưu lỗi: {e:#}"),
            });
        }
        drop(_g);
        if !notes.is_empty() {
            let _ = self.refresh();
            self.0.auto.lock().unwrap().chores = notes.join(" · ");
        }
        notes
    }

    /// CEO bấm Viết báo cáo: viết (ghi đè) báo cáo ngày/tuần chứa hôm nay rồi commit. Trả đường dẫn.
    pub fn write_report(&self, kind: crate::report::Kind) -> Result<String> {
        let _g = self.0.write_lock.lock().unwrap();
        let now = runner::now();
        let o = Office::load(&self.0.root);
        let cfg = o.config.clone().ok_or_else(|| anyhow::anyhow!("vo.toml lỗi"))?;
        let path = crate::report::write(&o, &cfg, kind, now.date(), now)?;
        if git::is_repo(&self.0.root) {
            let g = cfg.git;
            git::commit(&self.0.root, std::slice::from_ref(&path), &format!("report: {path}"), &g.name, &g.email)?;
        }
        drop(_g);
        let _ = self.refresh();
        Ok(path)
    }

    /// CEO bấm Sao lưu ngay.
    pub fn backup_now(&self) -> Result<String> {
        let _g = self.0.write_lock.lock().unwrap();
        let cfg = self.config().ok_or_else(|| anyhow::anyhow!("vo.toml lỗi"))?;
        let m = crate::backup::run(&self.0.root, &cfg, runner::now())?.message();
        self.0.auto.lock().unwrap().chores = m.clone();
        Ok(m)
    }

    /// 1 vòng Dispatcher: còn chỗ (`workers`) thì giao lần lượt các việc sẵn sàng trong hàng đợi,
    /// bỏ qua việc trùng vùng ghi với việc đang chạy hoặc vừa giao. Trả mã RUN của việc đầu tiên được giao ([`Self::tick_all`]).
    /// Cần đang ở trong tokio runtime.
    pub fn tick(&self) -> Option<String> {
        self.tick_all().into_iter().next()
    }

    /// Như [`Self::tick`], trả mọi mã RUN đã giao trong vòng này.
    pub fn tick_all(&self) -> Vec<String> {
        let now = runner::now();
        {
            let mut a = self.0.auto.lock().unwrap();
            if a.paused {
                return vec![];
            }
            match a.until {
                Some(u) if now < u => return vec![],
                Some(_) => {
                    a.until = None;
                    a.last = "Hết thời gian chờ giới hạn gói, chạy tiếp.".into();
                }
                None => {}
            }
        }
        let running = self.active_runs().iter().filter(|r| r.spec.cmd != runner::Cmd::Intake).count();
        let mut free = self.workers().saturating_sub(running);
        if free == 0 {
            // Hết chỗ mà vẫn có việc sẵn sàng (hàng đợi đã tính cả vùng ghi và ngân sách): `auto` được phép tăng
            if self.queue().iter().any(|i| i.ready()) {
                self.0.auto.lock().unwrap().adapt.wanted = true;
            }
            return vec![];
        }
        let o = Office::load(&self.0.root);
        let Some(cfg) = o.config.as_ref() else { return vec![] };
        // Báo cáo đến hạn chỉ được viết lúc không có việc nào chạy (để số liệu trọn vẹn).
        // Chạy nhiều việc cùng lúc thì có thể không bao giờ rảnh: ngừng giao việc mới cho tới khi viết xong.
        if running > 0 && !crate::report::due(&o, cfg, now).is_empty() {
            self.0.auto.lock().unwrap().last = format!("{} Báo cáo đến hạn: chờ {running} việc đang chạy xong để viết, rồi giao tiếp.", now.format("%H:%M"));
            return vec![];
        }
        let items = dispatcher::queue(&o, cfg, now, &self.busy());
        let mut started: Vec<(String, &dispatcher::Item)> = vec![];
        let mut errs = vec![];
        let mut waits: Vec<String> = vec![];
        let limits = self.0.auto.lock().unwrap().limits.clone();
        for it in items.iter().filter(|i| i.ready()) {
            if free == 0 {
                break;
            }
            // Trùng vùng ghi với việc vừa giao trong vòng này: để vòng sau
            if started.iter().any(|(_, s)| crate::guard::scopes_overlap(&s.lock, &it.lock).is_some()) {
                continue;
            }
            // G12.4: bộ não của vai trò đang bị giới hạn gói thì chạy bằng bộ não dự phòng, không có thì để chờ
            let brain = match cfg.agents.get(&it.agent).map(|r| (r.brain, pick_brain(cfg, &limits, r, it.cmd, now))) {
                Some((own, Ok(b))) => (b != own).then_some(b),
                Some((_, Err(why))) => {
                    waits.push(format!("{} ({why})", it.target));
                    continue;
                }
                None => None,
            };
            match self.start_run_as(&it.target, brain) {
                Ok(id) => {
                    free -= 1;
                    started.push((id, it));
                }
                Err(e) => errs.push(format!("{}: {e:#}", it.target)),
            }
        }
        if started.is_empty() && errs.is_empty() && !waits.is_empty() {
            self.0.auto.lock().unwrap().last = format!("{} Chờ hết giới hạn gói: {}.", now.format("%H:%M"), waits.join(" · "));
        }
        // Giao hết chỗ mà còn việc sẵn sàng, không trùng vùng ghi với việc vừa giao: `auto` được phép tăng
        if free == 0
            && items.iter().filter(|i| i.ready()).any(|i| {
                !started.iter().any(|(_, s)| s.target == i.target || crate::guard::scopes_overlap(&s.lock, &i.lock).is_some())
            })
        {
            self.0.auto.lock().unwrap().adapt.wanted = true;
        }
        if !started.is_empty() {
            let what: Vec<String> = started.iter().map(|(id, it)| format!("{} {} ({id})", it.cmd.label(), it.target)).collect();
            self.0.auto.lock().unwrap().last = format!("{} tự giao: {}.", now.format("%H:%M"), what.join(" · "));
        } else if !errs.is_empty() {
            self.0.auto.lock().unwrap().last = format!("Không giao được: {}", errs.join(" · "));
        }
        started.into_iter().map(|(id, _)| id).collect()
    }

    /// Vòng Dispatcher chạy nền (chỉ `vo serve`): mỗi `poll_seconds` giây, hoặc ngay khi có việc đổi.
    pub fn spawn_dispatcher(&self) {
        self.0.auto.lock().unwrap().looping = true;
        let s = self.clone();
        tokio::spawn(async move {
            loop {
                let s2 = s.clone();
                let _ = tokio::task::spawn_blocking(move || s2.chores(runner::now())).await;
                s.tick();
                let secs = s.config().map(|c| c.dispatcher.poll_seconds).unwrap_or(30).max(1);
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
                    _ = s.0.wake.notified() => {}
                }
            }
        });
    }

    /// CEO bấm Tạm dừng / Tiếp tục. Tiếp tục cũng bỏ thời gian chờ giới hạn gói.
    pub fn set_paused(&self, paused: bool) -> Result<()> {
        let f = self.paused_file();
        if paused {
            std::fs::create_dir_all(f.parent().unwrap())?;
            std::fs::write(&f, runner::now().format("%Y-%m-%d %H:%M").to_string())?;
        } else if f.exists() {
            std::fs::remove_file(&f)?;
        }
        let mut a = self.0.auto.lock().unwrap();
        a.paused = paused;
        if !paused {
            a.until = None;
            a.strikes = 0;
            a.limits.clear();
        }
        a.last = if paused { "CEO tạm dừng tự chạy.".into() } else { "CEO cho chạy tiếp.".into() };
        drop(a);
        self.0.wake.notify_one();
        Ok(())
    }

    pub fn auto(&self) -> Auto {
        self.0.auto.lock().unwrap().clone()
    }

    pub fn queue(&self) -> Vec<dispatcher::Item> {
        self.0.queue.lock().unwrap().clone()
    }

    /// Giới hạn gói theo từng bộ não lúc này (G12.4)
    pub fn limits(&self) -> std::collections::BTreeMap<crate::brain::Brain, Limit> {
        self.0.auto.lock().unwrap().limits.clone()
    }

    /// G12.4, cho trang web: việc sẵn sàng `it` lúc này chạy bằng bộ não nào. `Ok(None)` = bộ não của vai trò,
    /// `Ok(Some(b))` = bộ não dự phòng `b`, `Err(lý do)` = chờ hết giới hạn gói (như `tick_all`).
    pub fn brain_for(&self, it: &dispatcher::Item) -> std::result::Result<Option<crate::brain::Brain>, String> {
        let Some(cfg) = self.config() else { return Ok(None) };
        let Some(role) = cfg.agents.get(&it.agent) else { return Ok(None) };
        pick_brain(&cfg, &self.limits(), role, it.cmd, runner::now()).map(|b| (b != role.brain).then_some(b))
    }

    /// Bấm Dừng: báo cho lần chạy kill cả cây tiến trình.
    pub fn stop_run(&self, id: &str) -> bool {
        match self.run_handle(id) {
            Some(h) if !h.done() => h.stop.send(true).is_ok(),
            _ => false,
        }
    }

    pub fn set_flash(&self, msg: &str, error: bool) {
        *self.0.flash.lock().unwrap() = Some(Flash { msg: msg.into(), error });
    }

    pub fn take_flash(&self) -> Option<Flash> {
        self.0.flash.lock().unwrap().take()
    }

    pub fn version(&self) -> String {
        format!("{}-{}", self.0.started, self.0.version.load(Ordering::SeqCst))
    }

    pub fn issues(&self) -> Vec<Issue> {
        self.0.issues.lock().unwrap().clone()
    }

    pub fn config(&self) -> Option<Config> {
        self.0.config.lock().unwrap().clone()
    }

    pub fn conn(&self) -> Result<rusqlite::Connection> {
        let c = rusqlite::Connection::open_with_flags(&self.0.db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        c.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(c)
    }

    pub fn error_count(&self) -> usize {
        self.0.issues.lock().unwrap().iter().filter(|i| i.level == Level::Error).count()
    }
}

/// B6: khung "Repo code thật" của task `id` (HTML như trên trang task; rỗng nếu không có task hoặc không có `repo`).
pub fn repo_panel(s: &AppState, id: &str) -> String {
    let o = crate::store::Office::load(&s.0.root);
    let Some(t) = o.tasks.iter().find(|t| t.id == id) else { return String::new() };
    let runs: Vec<String> = o.runs.iter().filter(|r| r.task == id).map(|r| r.id.clone()).collect();
    repo::task_panel(&s.0.root, o.config.as_ref(), &t.path, id, t.status.as_str(), &runs)
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(dashboard))
        .route("/office", get(office))
        .route("/office/live", get(office_live))
        .route("/api/office", get(office_api))
        .route("/board", get(board))
        .route("/tasks/{id}", get(task))
        .route("/projects", get(projects))
        .route("/agents", get(agents))
        .route("/runs", get(runs))
        .route("/inbox", get(inbox))
        .route("/inbox/new", get(new_request).post(new_request_post))
        .route("/chat", get(chat::list_get))
        .route("/chat/new", get(chat::new_get).post(chat::new_post))
        .route("/chat/{id}", get(chat::get))
        .route("/chat/{id}/{action}", post(chat::post))
        .route("/requests/{id}/plan", post(plan_post))
        .route("/tasks/{id}/action", post(task_post))
        .route("/tasks/{id}/run", post(run_post))
        .route("/tasks/{id}/skip", post(room::skip))
        .route("/proposals", get(proposals::list_get))
        .route("/proposals/{id}/{action}", post(proposals::post))
        .route("/room", get(room::list_get))
        .route("/room/{id}", get(room::thread_get))
        .route("/room/{id}/post", post(room::post))
        .route("/requests/{id}/run", post(run_post))
        .route("/runs/{id}", get(run_page))
        .route("/runs/{id}/stop", post(stop_post))
        .route("/api/runs/{id}", get(run_api))
        .route("/dispatcher/pause", post(pause_post))
        .route("/dispatcher/resume", post(resume_post))
        .route("/decisions", get(decisions))
        .route("/reports", get(reports))
        .route("/reports/write", post(report_post))
        .route("/backup", post(backup_post))
        .route("/settings", get(settings::get))
        .route("/settings/restore", post(settings::restore))
        .route("/settings/{tab}", post(settings::post))
        .route("/settings/{tab}/{name}", post(settings::post_entry))
        .route("/settings/{tab}/{name}/xoa", post(settings::delete))
        .route("/file", get(file))
        .route("/api/version", get(version))
        .route("/static/app.css", get(css))
        .route("/static/app.js", get(js))
        .with_state(state)
}

type Q = Query<HashMap<String, String>>;

/// Lỗi trả về trang 500 kèm nội dung lỗi.
pub struct AppError(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        AppError(e.into())
    }
}
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let body = format!(
            "<!doctype html><meta charset=utf-8><title>Lỗi</title><body style=\"font-family:system-ui;padding:32px\"><h1>Lỗi máy chủ</h1><pre>{}</pre><p><a href=\"/\">Về trang chủ</a></p>",
            fmt::esc(&format!("{:#}", self.0))
        );
        (StatusCode::INTERNAL_SERVER_ERROR, Html(body)).into_response()
    }
}

type Page = Result<Response, AppError>;

fn html(r: askama::Result<String>) -> Page {
    Ok(Html(r?).into_response())
}

fn not_found(what: &str) -> Page {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Không thấy</title><body style=\"font-family:system-ui;padding:32px\"><h1>Không tìm thấy {}</h1><p><a href=\"/\">Về trang chủ</a></p>",
        fmt::esc(what)
    );
    Ok((StatusCode::NOT_FOUND, Html(body)).into_response())
}

async fn dashboard(State(s): State<AppState>) -> Page {
    html(pages::dashboard(&s)?)
}
async fn board(State(s): State<AppState>, Query(q): Q) -> Page {
    html(pages::board(&s, q.get("project").map(String::as_str), q.get("owner").map(String::as_str), q.get("dept").map(String::as_str))?)
}
async fn task(State(s): State<AppState>, Path(id): Path<String>, Query(q): Q) -> Page {
    match pages::task(&s, &id, q.get("tab").map(String::as_str).unwrap_or("overview"))? {
        Some(r) => html(r),
        None => not_found(&format!("việc {id}")),
    }
}
async fn projects(State(s): State<AppState>, Query(q): Q) -> Page {
    html(pages::projects(&s, q.get("id").map(String::as_str))?)
}
async fn agents(State(s): State<AppState>, Query(q): Q) -> Page {
    html(pages::agents(&s, q.get("name").map(String::as_str))?)
}
async fn runs(State(s): State<AppState>, Query(q): Q) -> Page {
    let days = q.get("days").and_then(|d| d.parse().ok()).filter(|d| [7, 30, 90].contains(d)).unwrap_or(7);
    html(pages::runs(&s, days)?)
}
async fn inbox(State(s): State<AppState>) -> Page {
    html(pages::inbox(&s)?)
}
async fn decisions(State(s): State<AppState>) -> Page {
    html(pages::decisions(&s)?)
}
async fn reports(State(s): State<AppState>, Query(q): Q) -> Page {
    html(pages::reports(&s, q.get("path").map(String::as_str))?)
}
async fn file(State(s): State<AppState>, Query(q): Q) -> Page {
    let path = q.get("path").cloned().unwrap_or_default();
    match pages::file(&s, &path, q.contains_key("raw"))? {
        Some(r) => html(r),
        None => not_found(&path),
    }
}
// ---------- G4: thao tác ghi ----------

type F = Form<HashMap<String, String>>;

/// Chặn yêu cầu ghi từ trang web khác (CSRF) và tên miền lạ trỏ về máy này (DNS rebinding).
/// G11 1.4: bắt buộc có `Origin` (trình duyệt luôn gửi khi POST form/fetch), không có thì `Referer`,
/// và nguồn đó phải là `http://<Host>` (thiếu `Host` thì phải là máy này). Thiếu cả hai → từ chối.
fn same_origin(h: &HeaderMap) -> bool {
    let get = |k: header::HeaderName| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    if h.get("sec-fetch-site").and_then(|v| v.to_str().ok()).is_some_and(|v| v == "cross-site" || v == "same-site") {
        return false;
    }
    let local = |h: &str| {
        let name = h.rsplit_once(':').map(|(n, _)| n).unwrap_or(h);
        matches!(name, "127.0.0.1" | "localhost" | "[::1]")
    };
    let host = get(header::HOST);
    if host.as_deref().is_some_and(|h| !local(h)) {
        return false;
    }
    // `http://host:port[/…]` → `host:port`. `Origin: null` hay https → None (từ chối)
    let authority = |u: &str| u.strip_prefix("http://").and_then(|r| r.split(['/', '?', '#']).next()).filter(|a| !a.is_empty()).map(str::to_string);
    // Có Origin thì chỉ xét Origin (sai là sai, không xét tiếp Referer)
    let src = match get(header::ORIGIN) {
        Some(o) => authority(&o),
        None => get(header::REFERER).and_then(|r| authority(&r)),
    };
    match (src, host) {
        (Some(s), Some(h)) => s == h,
        (Some(s), None) => local(&s),
        (None, _) => false,
    }
}

fn forbidden() -> Page {
    Ok((StatusCode::FORBIDDEN, Html("<!doctype html><meta charset=utf-8><h1>Từ chối</h1><p>Chỉ nhận thao tác từ chính trang Virtual Office OS.</p>")).into_response())
}

/// Trang quay về sau khi thao tác: chỉ chấp nhận đường dẫn nội bộ.
fn back(f: &HashMap<String, String>, default: &str) -> String {
    match f.get("back") {
        Some(b) if b.starts_with('/') && !b.starts_with("//") && !b.contains('\\') => b.clone(),
        _ => default.to_string(),
    }
}

fn val<'a>(f: &'a HashMap<String, String>, k: &str) -> &'a str {
    f.get(k).map(String::as_str).unwrap_or("")
}

/// Kết quả thao tác → chuyển hướng về trang cũ; lỗi thì hiện thông báo đỏ.
fn done(s: &AppState, r: Result<Change>, to: String) -> Page {
    if let Err(e) = r {
        s.set_flash(&format!("{e:#}"), true);
    }
    Ok(Redirect::to(&to).into_response())
}

pub fn request_from(f: &HashMap<String, String>) -> NewRequest {
    NewRequest {
        title: val(f, "title").into(),
        priority: f.get("priority").cloned().unwrap_or_else(|| "medium".into()),
        needs_plan_approval: f.contains_key("needs_plan_approval"),
        deadline: val(f, "deadline").into(),
        outcome: val(f, "outcome").replace("\r\n", "\n"),
        constraints: val(f, "constraints").replace("\r\n", "\n"),
        notes: val(f, "notes").replace("\r\n", "\n"),
    }
}

async fn new_request(State(s): State<AppState>) -> Page {
    let r = NewRequest { priority: "medium".into(), needs_plan_approval: true, ..Default::default() };
    html(pages::new_request(&s, &r, vec![], false)?)
}

async fn new_request_post(State(s): State<AppState>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    let r = request_from(&f);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let errors = r.check(&today);
    if val(&f, "action") == "preview" || !errors.is_empty() {
        return html(pages::new_request(&s, &r, errors, true)?);
    }
    match s.apply("", |c| c.create_request(&r).map(|(_, ch)| ch)) {
        Ok(_) => Ok(Redirect::to("/inbox").into_response()),
        Err(e) => html(pages::new_request(&s, &r, vec![format!("{e:#}")], true)?),
    }
}

async fn plan_post(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    let to = back(&f, "/decisions");
    let r = match Plan::parse(val(&f, "decision")) {
        Some(d) => s.apply(&id, |c| c.decide_plan(&id, d, val(&f, "note"))),
        None => Err(anyhow::anyhow!("Thiếu lựa chọn duyệt / sửa / từ chối.")),
    };
    done(&s, r, to)
}

async fn task_post(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    let to = back(&f, &format!("/tasks/{id}"));
    let a = match val(&f, "action") {
        "unblock" => Some(TaskAction::Unblock { reset: val(&f, "reset") == "1" }),
        "cancel" => Some(TaskAction::Cancel),
        "accept" => Some(TaskAction::Accept),
        "approve_code" | "open_pr" => Some(TaskAction::ApproveCode),
        "keep_branch" => Some(TaskAction::KeepBranch),
        "update" => Some(TaskAction::Update { priority: val(&f, "priority").into(), deadline: val(&f, "deadline").into() }),
        _ => None,
    };
    let r = match a {
        Some(a) => s.apply(&id, |c| c.task_action(&id, &a, val(&f, "note"))),
        None => Err(anyhow::anyhow!("Thao tác không hợp lệ.")),
    };
    done(&s, r, to)
}

// ---------- G5: chạy agent ----------

async fn run_post(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    let default = if id.starts_with("REQ-") { "/inbox".to_string() } else { format!("/tasks/{id}") };
    match s.start_run(&id) {
        Ok(run) => Ok(Redirect::to(&format!("/runs/{run}")).into_response()),
        Err(e) => {
            s.set_flash(&format!("Chưa chạy được: {e:#}"), true);
            Ok(Redirect::to(&back(&f, &default)).into_response())
        }
    }
}

async fn pause_post(State(s): State<AppState>, h: HeaderMap, Form(f): F) -> Page {
    dispatcher_post(s, h, f, true)
}
async fn resume_post(State(s): State<AppState>, h: HeaderMap, Form(f): F) -> Page {
    dispatcher_post(s, h, f, false)
}
fn dispatcher_post(s: AppState, h: HeaderMap, f: HashMap<String, String>, paused: bool) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    match s.set_paused(paused) {
        Ok(()) => s.set_flash(if paused { "Đã tạm dừng Điều phối. Lượt chạy đang dở (nếu có) vẫn chạy tiếp tới xong." } else { "Điều phối chạy tiếp." }, false),
        Err(e) => s.set_flash(&format!("Không đổi được trạng thái Điều phối: {e:#}"), true),
    }
    Ok(Redirect::to(&back(&f, "/")).into_response())
}

async fn report_post(State(s): State<AppState>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    let kind = if val(&f, "kind") == "weekly" { crate::report::Kind::Weekly } else { crate::report::Kind::Daily };
    let to = match s.write_report(kind) {
        Ok(p) => {
            s.set_flash(&format!("Đã viết {p}."), false);
            format!("/reports?path={p}")
        }
        Err(e) => {
            s.set_flash(&format!("Không viết được báo cáo: {e:#}"), true);
            "/reports".into()
        }
    };
    Ok(Redirect::to(&to).into_response())
}

async fn backup_post(State(s): State<AppState>, h: HeaderMap, Form(f): F) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    match s.backup_now() {
        Ok(m) => s.set_flash(&m, false),
        Err(e) => s.set_flash(&format!("Không sao lưu được: {e:#}"), true),
    }
    Ok(Redirect::to(&back(&f, "/reports")).into_response())
}

async fn stop_post(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap) -> Page {
    if !same_origin(&h) {
        return forbidden();
    }
    if !s.stop_run(&id) {
        s.set_flash(&format!("{id} không còn chạy."), true);
    }
    Ok(Redirect::to(&format!("/runs/{id}")).into_response())
}

async fn run_page(State(s): State<AppState>, Path(id): Path<String>) -> Page {
    match pages::run(&s, &id)? {
        Some(r) => html(r),
        None => not_found(&id),
    }
}

/// Sự kiện mới của lần chạy (màn Live hỏi mỗi giây).
async fn run_api(State(s): State<AppState>, Path(id): Path<String>, Query(q): Q) -> Response {
    let after: usize = q.get("after").and_then(|v| v.parse().ok()).unwrap_or(0);
    let Some(h) = s.run_handle(&id) else {
        return (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"done": true, "events": []}))).into_response();
    };
    let ev = h.events.lock().unwrap();
    let body = serde_json::json!({
        "done": h.done(),
        "next": ev.len(),
        "events": ev.iter().skip(after).collect::<Vec<_>>(),
    });
    ([(header::CACHE_CONTROL, "no-store")], axum::Json(body)).into_response()
}

/// Dấu vân tay của các file trong office/ (đường dẫn, cỡ, giờ sửa). Bỏ `.vo`, `.git`.
fn fingerprint(root: &std::path::Path) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !matches!(e.file_name().to_str(), Some(".vo" | ".git")))
        .flatten()
    {
        e.path().hash(&mut h);
        if let Ok(m) = e.metadata() {
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
    }
    h.finish()
}

async fn version(State(s): State<AppState>) -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-store")], s.version())
}
async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../static/app.css"))
}
async fn js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("../../static/app.js"))
}

// ---------- G10: Văn phòng trực quan ----------

async fn office(State(s): State<AppState>) -> Page {
    match pages::office(&s)? {
        Some(r) => html(r),
        None => not_found("trang Văn phòng (đang tắt: [office_view] enabled = false trong vo.toml)"),
    }
}

/// Phần thân trang Văn phòng, trang hỏi lại mỗi 2 giây.
async fn office_live(State(s): State<AppState>) -> Page {
    match pages::office_live(&s)? {
        Some(r) => Ok(([(header::CACHE_CONTROL, "no-store")], Html(r?)).into_response()),
        None => not_found("trang Văn phòng"),
    }
}

/// Cùng dữ liệu dạng JSON (phòng, bàn, chỗ tắc).
async fn office_api(State(s): State<AppState>) -> Page {
    match pages::office_view_of(&s)? {
        Some(v) => Ok(([(header::CACHE_CONTROL, "no-store")], axum::Json(v)).into_response()),
        None => Ok((StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"error": "office_view đang tắt"}))).into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(header::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        h
    }

    #[test]
    fn same_origin_needs_matching_origin_or_referer() {
        let host = ("host", "127.0.0.1:7878");
        assert!(same_origin(&hm(&[host, ("origin", "http://127.0.0.1:7878")])));
        assert!(same_origin(&hm(&[host, ("referer", "http://127.0.0.1:7878/tasks/T-0002?x=1")])));
        assert!(same_origin(&hm(&[("origin", "http://localhost:7878")])), "thiếu Host: nguồn là máy này");
        // Thiếu nguồn, sai nguồn, Origin null, Origin sai dù Referer đúng
        assert!(!same_origin(&hm(&[host])));
        assert!(!same_origin(&hm(&[])));
        assert!(!same_origin(&hm(&[host, ("origin", "http://evil.example")])));
        assert!(!same_origin(&hm(&[host, ("origin", "http://127.0.0.1:9999")])));
        assert!(!same_origin(&hm(&[host, ("origin", "null")])));
        assert!(!same_origin(&hm(&[host, ("origin", "http://evil.example"), ("referer", "http://127.0.0.1:7878/")])));
        assert!(!same_origin(&hm(&[host, ("referer", "http://127.0.0.1:7878.evil.example/")])));
        assert!(!same_origin(&hm(&[("origin", "http://evil.example")])));
        // Giữ kiểm tra cũ: Host lạ (DNS rebinding), Sec-Fetch-Site khác trang
        assert!(!same_origin(&hm(&[("host", "evil.example:7878"), ("origin", "http://evil.example:7878")])));
        assert!(!same_origin(&hm(&[host, ("origin", "http://127.0.0.1:7878"), ("sec-fetch-site", "cross-site")])));
    }
}
