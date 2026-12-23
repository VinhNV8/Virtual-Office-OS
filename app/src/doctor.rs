//! `vo doctor` (G11 1.8): kiểm tra môi trường 1 lần, 0 token. Mỗi dòng `OK` / `CẢNH BÁO` / `LỖI` kèm cách sửa.
//!
//! Không bao giờ dừng giữa chừng: thiếu file nào thì báo dòng đó.

use crate::config::Config;
use crate::model::Level;
use crate::store::Office;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Err,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::Warn => "CẢNH BÁO",
            Status::Err => "LỖI",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Check {
    pub status: Status,
    pub text: String,
    /// Cách sửa (rỗng = không cần).
    pub fix: String,
}

fn ok(text: impl Into<String>) -> Check {
    Check { status: Status::Ok, text: text.into(), fix: String::new() }
}
fn warn(text: impl Into<String>, fix: impl Into<String>) -> Check {
    Check { status: Status::Warn, text: text.into(), fix: fix.into() }
}
fn err(text: impl Into<String>, fix: impl Into<String>) -> Check {
    Check { status: Status::Err, text: text.into(), fix: fix.into() }
}

/// Chạy mọi mục kiểm tra trên `office/` tại `root`.
pub fn run(root: &Path) -> Vec<Check> {
    let root = abs(root);
    let o = Office::load(&root);
    let mut v = vec![validate(&o)];
    v.extend(claude(o.config.as_ref()));
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let cj = home.as_ref().map(|h| h.join(".claude.json"));
    v.push(trust(cj.as_deref().and_then(|p| std::fs::read_to_string(p).ok()).as_deref(), &root));
    v.extend(git(&root));
    v.extend(repos(&root, o.config.as_ref()));
    v.extend(sizes(&root, o.config.as_ref()));
    v.push(lock(&root));
    v.extend(root.parent().and_then(|p| source_newer(&p.join("app").join("src"), &p.join("bin").join(if cfg!(windows) { "vo.exe" } else { "vo" }))));
    v
}

/// Đường dẫn tuyệt đối, gọn (không `\\?\`).
fn abs(p: &Path) -> PathBuf {
    let a = p.canonicalize().or_else(|_| std::path::absolute(p)).unwrap_or_else(|_| p.to_path_buf());
    PathBuf::from(a.to_string_lossy().trim_start_matches(r"\\?\").to_string())
}

// ---------- 1. Dữ liệu ----------

fn validate(o: &Office) -> Check {
    let issues = crate::rules::validate(o);
    let errors = issues.iter().filter(|i| i.level == Level::Error).count();
    let warnings = issues.len() - errors;
    let what = format!("{} yêu cầu, {} dự án, {} task, {} lần chạy", o.requests.len(), o.projects.len(), o.tasks.len(), o.runs.len());
    if o.config.is_none() {
        return err("vo.toml lỗi hoặc thiếu mục bắt buộc", "chạy `vo validate` để xem dòng lỗi trong vo.toml");
    }
    if errors > 0 {
        return err(format!("Dữ liệu office/: {errors} lỗi, {warnings} cảnh báo ({what})"), "chạy `vo validate` xem chi tiết rồi sửa file");
    }
    ok(format!("Dữ liệu office/ hợp lệ: {what} ({warnings} cảnh báo)"))
}

// ---------- 2. Claude CLI ----------

/// Loại file chạy: `Some(true)` = bản native, `Some(false)` = bản npm (.cmd/.ps1/.bat).
pub fn native(bin: &Path) -> bool {
    let ext = bin.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    !matches!(ext.as_str(), "cmd" | "ps1" | "bat")
}

fn claude(cfg: Option<&Config>) -> Vec<Check> {
    let name = std::env::var("VO_CLAUDE_BIN").ok().filter(|s| !s.trim().is_empty()).or_else(|| cfg.map(|c| c.claude.bin.clone())).unwrap_or_else(|| "claude".into());
    let Some(bin) = crate::runner::find_bin(&name) else {
        return vec![err(
            format!("Không tìm thấy `{name}` (Claude Code CLI) trong PATH và ~/.local/bin"),
            "cài bản native: PowerShell `irm https://claude.ai/install.ps1 | iex`, hoặc sửa `[claude] bin` trong vo.toml",
        )];
    };
    let ver = version(&bin);
    let shown = format!("{}, phiên bản {}", bin.display(), ver.as_deref().unwrap_or("?"));
    let mut v = vec![];
    if native(&bin) {
        v.push(ok(format!("Claude CLI: {shown}")));
    } else {
        v.push(warn(
            format!("Claude CLI là bản npm ({shown}): chạy qua cmd.exe/PowerShell thay vì file .exe native"),
            "cài bản native: PowerShell `irm https://claude.ai/install.ps1 | iex` (đặt claude.exe ở ~/.local/bin), rồi gỡ bản npm",
        ));
    }
    if ver.is_none() {
        v.push(warn(format!("`{} --version` không chạy được", bin.display()), "mở terminal chạy `claude --version` xem lỗi; cần đăng nhập `claude` 1 lần"));
    }
    v
}

/// Chạy `<bin> --version`, chờ tối đa 15 giây.
fn version(bin: &Path) -> Option<String> {
    let mut ch = Command::new(bin).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let t = Instant::now();
    loop {
        match ch.try_wait().ok()? {
            Some(s) if s.success() => break,
            Some(_) => return None,
            None if t.elapsed() > Duration::from_secs(15) => {
                let _ = ch.kill();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let mut s = String::new();
    std::io::Read::read_to_string(&mut ch.stdout.take()?, &mut s).ok()?;
    let s = s.trim().lines().next().unwrap_or("").to_string();
    (!s.is_empty()).then_some(s)
}

// ---------- 3. Workspace trust ----------

/// So khớp đường dẫn như Claude Code ghi trong `.claude.json` (`D:/a/b`, không phân biệt hoa thường trên Windows).
fn same_path(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        let s = s.replace('\\', "/").trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    n(a) == n(b)
}

/// `projects["<office>"].hasTrustDialogAccepted` trong `~/.claude.json` (`json` = nội dung file, `None` = không có file).
pub fn trust(json: Option<&str>, office: &Path) -> Check {
    let key = office.to_string_lossy().replace('\\', "/");
    let fix = format!(
        "mở terminal trong `{}`, chạy `claude` 1 lần và chọn tin cậy (Yes, proceed), rồi thoát. Hoặc đặt projects[\"{key}\"].hasTrustDialogAccepted = true trong ~/.claude.json",
        office.display()
    );
    let why = "nên mọi lần chạy ghi cảnh báo `this workspace has not been trusted` vào RUN-*.stderr và bỏ qua permissions.allow trong .claude/settings.json";
    let Some(json) = json else { return warn(format!("Không đọc được ~/.claude.json: office/ chưa được tin cậy, {why}"), fix) };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return warn("~/.claude.json không phải JSON hợp lệ", "mở `claude` 1 lần để nó ghi lại file") };
    let trusted = v["projects"].as_object().is_some_and(|m| m.iter().any(|(k, p)| same_path(k, &key) && p["hasTrustDialogAccepted"].as_bool() == Some(true)));
    if trusted {
        ok(format!("Claude Code đã tin cậy thư mục {key}"))
    } else {
        warn(format!("Claude Code chưa tin cậy thư mục {key}, {why}"), fix)
    }
}

// ---------- 4. Git ----------

fn git(root: &Path) -> Vec<Check> {
    let conf = crate::git::configured(root);
    let Some(bin) = crate::git::find_bin(&conf) else {
        return vec![if conf.trim().is_empty() {
            err("Không tìm thấy git (PATH, C:\\Program Files\\Git\\cmd, %LOCALAPPDATA%\\Programs\\Git): không commit, không sao lưu được", "cài Git for Windows, hoặc đặt `[git] bin = \"…\\git.exe\"` trong vo.toml")
        } else {
            err(format!("`[git] bin = \"{conf}\"` trong vo.toml không tồn tại"), "sửa lại đường dẫn, hoặc để trống để app tự tìm")
        }];
    };
    let on_path = crate::runner::find_bin("git").is_some();
    let mut v = vec![ok(format!("git: {}{}", bin.display(), if on_path || !conf.trim().is_empty() { "" } else { " (không có trong PATH, app tự tìm được)" }))];
    if !crate::git::is_repo(root) {
        v.push(warn("office/ chưa là git repo: thao tác không được commit, không sao lưu được", "trong office/ chạy `git init`, `git add -A`, `git commit -m \"khởi tạo\"`"));
        return v;
    }
    if !crate::git::has_commits(root) {
        v.push(warn("office/ chưa có commit nào: chưa sao lưu được", "trong office/ chạy `git add -A` rồi `git commit -m \"khởi tạo\"`"));
    }
    match crate::git::dirty(root) {
        Ok(d) if d.is_empty() => v.push(ok("Mọi file trong office/ đã commit")),
        Ok(d) => {
            let first: Vec<&str> = d.iter().take(3).map(String::as_str).collect();
            v.push(warn(
                format!("{} file chưa commit (không có trong bản sao lưu): {}{}", d.len(), first.join(", "), if d.len() > 3 { ", …" } else { "" }),
                "xem `git -C office status`; file của bạn thì commit tay (`git -C office add -A` rồi `git -C office commit -m \"...\"`)",
            ));
        }
        Err(e) => v.push(warn(format!("`git status` lỗi: {e:#}"), "chạy `git -C office status` xem lỗi")),
    }
    if !crate::backup::include_raw_logs(root) {
        let miss = crate::backup::missing_ignores(root);
        if !miss.is_empty() {
            v.push(warn(
                format!("office/.gitignore thiếu {} mẫu bỏ log thô ({}): RUN-*.log mới sẽ thành file chưa commit", miss.len(), miss.join(", ")),
                "mở `vo serve` (app tự thêm và commit .gitignore), hoặc thêm tay các dòng trên vào office/.gitignore",
            ));
        }
    }
    v
}

// ---------- 5. Dung lượng và sao lưu ----------

/// B6: mỗi `[repos.<tên>]` là git repo có nhánh `base`, có lệnh test; có `gh` để tạo PR draft.
fn repos(root: &Path, cfg: Option<&Config>) -> Vec<Check> {
    let Some(c) = cfg.filter(|c| !c.repos.is_empty()) else { return vec![] };
    let mut v: Vec<Check> = c.repos.iter().map(|(name, rc)| repo_check(root, name, rc)).collect();
    // `gh` chỉ cần khi có repo duyệt code bằng PR draft
    if c.repos.values().any(|r| wants_pr(root, r)) {
        v.push(gh_check());
    }
    v
}

/// 1 repo dùng được không: git repo, có nhánh `base`, có lệnh test, Duyệt code sẽ làm gì.
fn repo_check(root: &Path, name: &str, rc: &crate::config::RepoCfg) -> Check {
    match crate::repo::check_repo(root, name, rc) {
        Ok(d) if rc.test.trim().is_empty() => warn(
            format!("Repo `{name}`: {} (nhánh {}), chưa có lệnh test", d.display(), rc.base),
            format!("Thêm `test = \"…\"` vào [repos.{name}] để test đỏ tự trả lại coder"),
        ),
        Ok(d) => {
            let how = match crate::repo::approve_mode(root, rc) {
                crate::repo::Approve::Merge => "merge trên máy",
                crate::repo::Approve::Pr => "PR draft trên GitHub",
                crate::repo::Approve::Branch => "giữ nhánh, CEO tự merge",
            };
            ok(format!("Repo `{name}`: {} (nhánh {}), test `{}`, duyệt code: {how}", d.display(), rc.base, rc.test))
        }
        Err(e) => err(format!("Repo `{name}`: {e:#}"), "Sửa `path` / `base` trong vo.toml, hoặc `git init` + commit đầu tiên trong repo"),
    }
}

fn wants_pr(root: &Path, r: &crate::config::RepoCfg) -> bool {
    r.approve.trim() == "pr" || (r.approve.trim().is_empty() && crate::repo::has_remote(root, r))
}

fn gh_check() -> Check {
    match crate::repo::gh_bin() {
        Some(p) => ok(format!("GitHub CLI: {}", p.display())),
        None => warn("Không tìm thấy `gh` (GitHub CLI): nút Tạo PR draft sẽ báo lỗi", "Cài từ https://cli.github.com rồi chạy `gh auth login` 1 lần"),
    }
}

/// G16 Đợt 3: nút Kiểm tra ở tab Repo của trang Cài đặt. Các bước repo của `vo doctor` cho 1 repo; không chạy lệnh test.
pub fn check_one_repo(root: &Path, name: &str, rc: &crate::config::RepoCfg) -> Vec<Check> {
    let mut v = vec![repo_check(root, name, rc)];
    if wants_pr(root, rc) {
        v.push(gh_check());
    }
    v
}

fn dir_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p).into_iter().flatten().filter(|e| e.file_type().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn mb(n: u64) -> String {
    format!("{:.1} MB", n as f64 / 1_048_576.0).replace('.', ",")
}

/// Bản sao lưu mới nhất theo tên `office-YYYYMMDD-HHMM[-n].bundle`.
pub fn newest_backup(names: &[String]) -> Option<chrono::NaiveDateTime> {
    names
        .iter()
        .filter_map(|n| n.strip_prefix("office-")?.strip_suffix(".bundle")?.get(..13).map(str::to_string))
        .filter_map(|s| chrono::NaiveDateTime::parse_from_str(&s, "%Y%m%d-%H%M").ok())
        .max()
}

fn sizes(root: &Path, cfg: Option<&Config>) -> Vec<Check> {
    // vo.toml lỗi thì dùng thư mục sao lưu mặc định
    let dir = cfg.map(|c| c.backup.dir.clone()).unwrap_or_else(|| crate::config::BackupCfg::default().dir);
    let bdir = if Path::new(&dir).is_absolute() { PathBuf::from(&dir) } else { root.join(&dir) };
    let names: Vec<String> = std::fs::read_dir(&bdir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".bundle")).collect();
    let mut v = vec![ok(format!(
        "Dung lượng: runs/ {}, office/.git {}, {} {} ({} bản)",
        mb(dir_size(&root.join("runs"))),
        mb(dir_size(&root.join(".git"))),
        abs(&bdir).display(),
        mb(dir_size(&bdir)),
        names.len()
    ))];
    let now = crate::runner::now();
    match newest_backup(&names) {
        None => v.push(warn("Chưa có bản sao lưu nào", "chạy `vo backup` (khi mở `vo serve`, app tự sao lưu mỗi ngày sau báo cáo ngày)")),
        Some(t) if now - t > chrono::Duration::days(3) => {
            v.push(warn(format!("Bản sao lưu mới nhất đã cũ: {}", t.format("%d/%m/%Y %H:%M")), "chạy `vo backup`, hoặc mở `vo serve` để app tự sao lưu mỗi ngày"))
        }
        Some(t) => v.push(ok(format!("Bản sao lưu mới nhất: {}", t.format("%d/%m/%Y %H:%M")))),
    }
    v
}

// ---------- 6. Khoá server ----------

fn lock(root: &Path) -> Check {
    match crate::lock::held(root) {
        Some(Some(h)) => ok(format!("`vo serve` đang chạy: PID {}, http://127.0.0.1:{} (mở lúc {})", h.pid, h.port, h.started_at)),
        Some(None) => ok(format!("`vo serve` đang chạy (không đọc được PID trong {})", crate::lock::path(root).display())),
        None => ok("Không có `vo serve` nào đang chạy trên office/ này"),
    }
}

// ---------- 7. Bản đóng gói ----------

fn newest_mtime(dir: &Path) -> Option<(SystemTime, PathBuf)> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path().to_path_buf())))
        .max_by_key(|(t, _)| *t)
}

/// `app/src` mới hơn `bin/vo.exe` (quên chạy `dong-goi.cmd`). `None` = không có mã nguồn cạnh office/ (máy chỉ dùng bản đóng gói).
pub fn source_newer(src: &Path, exe: &Path) -> Option<Check> {
    let (t, f) = newest_mtime(src)?;
    let Some(et) = std::fs::metadata(exe).ok().and_then(|m| m.modified().ok()) else {
        return Some(warn(format!("Chưa có {}", exe.display()), "chạy `dong-goi.cmd` để build và đóng gói vo.exe"));
    };
    let fmt = |t: SystemTime| chrono::DateTime::<chrono::Local>::from(t).format("%d/%m/%Y %H:%M").to_string();
    Some(if t > et {
        warn(
            format!("Mã nguồn mới hơn bản đóng gói: {} sửa lúc {}, {} build lúc {}", f.file_name().unwrap_or_default().to_string_lossy(), fmt(t), exe.display(), fmt(et)),
            "tắt `vo serve` rồi chạy `dong-goi.cmd` để build lại bin/vo.exe",
        )
    } else {
        ok(format!("{} mới hơn mã nguồn app/src", exe.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_from_claude_json() {
        let office = Path::new(r"D:\Projects\VO\office");
        let j = |k: &str, b: bool| format!(r#"{{"projects":{{"{k}":{{"hasTrustDialogAccepted":{b}}}}}}}"#);
        assert_eq!(trust(Some(&j("D:/Projects/VO/office", true)), office).status, Status::Ok);
        let parent = trust(Some(&j("D:/Projects/VO", true)), office);
        assert_eq!(parent.status, Status::Warn, "thư mục cha được tin cậy không tính (đúng như cảnh báo .stderr thật)");
        assert!(parent.text.contains("has not been trusted") && parent.fix.contains("D:/Projects/VO/office"), "{parent:?}");
        assert_eq!(trust(Some(&j("D:/Projects/VO/office", false)), office).status, Status::Warn);
        assert_eq!(trust(None, office).status, Status::Warn);
        assert_eq!(trust(Some("{hỏng"), office).status, Status::Warn);
        if cfg!(windows) {
            assert_eq!(trust(Some(&j("d:/projects/vo/office/", true)), office).status, Status::Ok, "Windows không phân biệt hoa thường");
        }
    }

    #[test]
    fn claude_kind_and_backups() {
        assert!(native(Path::new(r"C:\Users\a\.local\bin\claude.exe")));
        assert!(!native(Path::new(r"C:\Users\a\AppData\Roaming\npm\claude.cmd")));
        assert!(!native(Path::new("claude.PS1")));
        let names = ["office-20261220-0900.bundle", "office-20261221-2024.bundle", "office-20261221-2024-2.bundle", "ghi-chu.txt"].map(String::from);
        assert_eq!(newest_backup(&names).unwrap().format("%Y-%m-%d %H:%M").to_string(), "2026-12-21 20:24");
        assert_eq!(newest_backup(&[]), None);
    }

    #[test]
    fn source_vs_exe() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("app/src");
        std::fs::create_dir_all(&src).unwrap();
        assert!(source_newer(&d.path().join("khong-co"), &d.path().join("bin/vo.exe")).is_none(), "không có mã nguồn: bỏ qua");
        std::fs::write(src.join("main.rs"), "").unwrap();
        let exe = d.path().join("bin/vo.exe");
        assert_eq!(source_newer(&src, &exe).unwrap().status, Status::Warn, "chưa đóng gói");
        std::thread::sleep(Duration::from_millis(50));
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        assert_eq!(source_newer(&src, &exe).unwrap().status, Status::Ok);
        std::thread::sleep(Duration::from_millis(50));
        std::fs::write(src.join("lib.rs"), "").unwrap();
        let c = source_newer(&src, &exe).unwrap();
        assert!(c.status == Status::Warn && c.text.contains("lib.rs") && c.fix.contains("dong-goi.cmd"), "{c:?}");
    }

    #[test]
    fn missing_everything_does_not_crash() {
        let d = tempfile::tempdir().unwrap();
        let checks = run(d.path());
        assert!(checks.iter().any(|c| c.status == Status::Err && c.text.contains("vo.toml")), "{checks:?}");
        std::fs::write(d.path().join("vo.toml"), "[office\nhỏng").unwrap();
        assert!(run(d.path()).iter().any(|c| c.status == Status::Err));
    }
}
