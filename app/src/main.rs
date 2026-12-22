use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;
use vo::model::Level;
use vo::{find_office, index, rules, store::Office};

#[derive(Parser)]
#[command(name = "vo", version, about = "Virtual Office OS: quản lý công ty 1 người với nhân viên AI")]
struct Cli {
    /// Thư mục office (mặc định: biến VO_OFFICE, hoặc tự tìm ./office, ../office)
    #[arg(long, global = true)]
    office: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Kiểm tra toàn bộ file. Có lỗi thì trả mã thoát 1
    Validate {
        /// Ẩn cảnh báo, chỉ hiện lỗi
        #[arg(short, long)]
        quiet: bool,
    },
    /// Xoá sạch và dựng lại index SQLite (.vo/index.db)
    Reindex,
    /// Mở giao diện web (chỉ nghe trên máy này: 127.0.0.1)
    Serve {
        #[arg(long, default_value_t = 7878)]
        port: u16,
    },
    /// Viết báo cáo ngày hoặc tuần (ghi đè), không dùng AI
    Report {
        #[arg(value_enum, default_value_t = Kind::Daily)]
        kind: Kind,
        /// Ngày báo cáo YYYY-MM-DD (mặc định hôm nay). Báo cáo tuần: tuần chứa ngày này
        #[arg(long)]
        date: Option<String>,
    },
    /// Xem trước tin họp đứng hôm nay của các dự án đang chạy (G9.6). Không ghi gì: `vo serve` tự gửi sau `standup_at`
    Standup,
    /// Sao lưu toàn bộ lịch sử office/ thành 1 file git bundle (xem [backup] trong vo.toml)
    Backup,
    /// Kiểm tra môi trường (claude, git, tin cậy thư mục, sao lưu, bản đóng gói), không dùng AI. Có LỖI thì trả mã thoát 1
    Doctor,
    /// MCP server phòng dự án cho 1 lần chạy agent (claude tự chạy theo `--mcp-config` của Runner, G9.2)
    #[command(hide = true)]
    Mcp {
        #[arg(long)]
        run: String,
        #[arg(long)]
        agent: String,
        #[arg(long)]
        task: String,
        #[arg(long)]
        cmd: String,
        /// Lượt `/reply` (G9.3): chỉ nhắn trong chủ đề này
        #[arg(long, default_value = "")]
        thread: String,
    },
    /// Liệt kê từ index (tự dựng lại index trước)
    List {
        what: What,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        project: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Kind {
    Daily,
    Weekly,
}

#[derive(Clone, Copy, ValueEnum)]
enum What {
    Tasks,
    Projects,
    Requests,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("lỗi: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let root = find_office(cli.office.as_deref())
        .context("không tìm thấy thư mục office (cần có vo.toml). Dùng --office <đường dẫn>")?;
    if !root.is_dir() {
        bail!("không có thư mục {}", root.display());
    }

    match cli.cmd {
        Cmd::Validate { quiet } => {
            let o = Office::load(&root);
            let issues = rules::validate(&o);
            let errors = issues.iter().filter(|i| i.level == Level::Error).count();
            let warnings = issues.len() - errors;
            for i in issues.iter().filter(|i| !quiet || i.level == Level::Error) {
                println!("{i}");
            }
            println!(
                "Đã kiểm tra {} yêu cầu, {} dự án, {} task, {} lần chạy: {errors} lỗi, {warnings} cảnh báo.",
                o.requests.len(),
                o.projects.len(),
                o.tasks.len(),
                o.runs.len()
            );
            Ok(if errors > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        Cmd::Serve { port } => serve(root, port),
        Cmd::Mcp { run, agent, task, cmd, thread } => {
            vo::mcp::serve(&root, &vo::mcp::Ident { run, agent, task, cmd, thread })?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Report { kind, date } => {
            let o = Office::load(&root);
            let cfg = o.config.clone().context("vo.toml lỗi")?;
            let now = vo::runner::now();
            let d = match date {
                Some(d) => chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").context("--date cần dạng YYYY-MM-DD")?,
                None => now.date(),
            };
            let k = match kind {
                Kind::Daily => vo::report::Kind::Daily,
                Kind::Weekly => vo::report::Kind::Weekly,
            };
            let p = vo::report::write(&o, &cfg, k, d, now)?;
            println!("Đã viết {p}");
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Standup => {
            let o = Office::load(&root);
            let now = vo::runner::now();
            let mut any = false;
            for p in o.projects.iter().filter(|p| p.status == vo::model::ProjectStatus::Active) {
                let sent = if vo::standup::due(&o, now).contains(&p.id) { "" } else { " (hôm nay đã gửi, hoặc chưa tới giờ / phòng tắt)" };
                match vo::standup::text(&o, &p.id, now) {
                    Some(t) => println!("{t}{sent}\n"),
                    None => println!("{}: không có gì để báo\n", p.id),
                }
                any = true;
            }
            if !any {
                println!("Không có dự án nào đang chạy");
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Backup => {
            let o = Office::load(&root);
            let cfg = o.config.clone().context("vo.toml lỗi")?;
            println!("{}", vo::backup::run(&root, &cfg, vo::runner::now())?.message());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Doctor => {
            use vo::doctor::Status;
            let checks = vo::doctor::run(&root);
            let width = 9; // "CẢNH BÁO" + 1
            for c in &checks {
                let l = c.status.label();
                println!("{l}{} {}", " ".repeat(width - l.chars().count()), c.text);
                if !c.fix.is_empty() {
                    println!("{}  → Cách sửa: {}", " ".repeat(width), c.fix);
                }
            }
            let n = |s: Status| checks.iter().filter(|c| c.status == s).count();
            let errors = n(Status::Err);
            println!("\nTổng: {} OK, {} cảnh báo, {errors} lỗi.", n(Status::Ok), n(Status::Warn));
            Ok(if errors > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        Cmd::Reindex => {
            let t = Instant::now();
            let n = reindex(&root)?;
            println!(
                "Đã dựng lại index: {} yêu cầu, {} dự án, {} task, {} lần chạy, {} sự kiện, {} tin nhắn ({} ms).",
                n.requests,
                n.projects,
                n.tasks,
                n.runs,
                n.events,
                n.messages,
                t.elapsed().as_millis()
            );
            Ok(ExitCode::SUCCESS)
        }
        Cmd::List { what, status, owner, project } => {
            reindex(&root)?;
            let c = index::open(&index::db_path(&root))?;
            let (sql, headers): (&str, &[&str]) = match what {
                What::Tasks => (
                    "SELECT id, project_id, status, owner, priority, attempts, criteria_done || '/' || criteria_total, title FROM tasks
                     WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR owner = ?2) AND (?3 IS NULL OR project_id = ?3) ORDER BY id",
                    &["ID", "DỰ ÁN", "TRẠNG THÁI", "NGƯỜI LÀM", "ƯU TIÊN", "LẦN TRẢ", "TIÊU CHÍ", "TÊN"],
                ),
                What::Projects => (
                    "SELECT p.id, p.status, p.request_id,
                       (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id AND t.status = 'done') || '/' ||
                       (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id AND t.status <> 'cancelled'),
                       p.budget_tokens, p.title FROM projects p
                     WHERE (?1 IS NULL OR p.status = ?1) AND ?2 IS NULL AND (?3 IS NULL OR p.id = ?3) ORDER BY p.id",
                    &["ID", "TRẠNG THÁI", "YÊU CẦU", "TASK XONG", "NGÂN SÁCH", "TÊN"],
                ),
                What::Requests => (
                    "SELECT id, status, priority, project_id, created, title FROM requests
                     WHERE (?1 IS NULL OR status = ?1) AND ?2 IS NULL AND (?3 IS NULL OR project_id = ?3) ORDER BY id",
                    &["ID", "TRẠNG THÁI", "ƯU TIÊN", "DỰ ÁN", "NGÀY TẠO", "TÊN"],
                ),
            };
            if owner.is_some() && !matches!(what, What::Tasks) {
                bail!("--owner chỉ dùng với `list tasks`");
            }
            let mut st = c.prepare(sql)?;
            let rows: Vec<Vec<String>> = st
                .query_map(rusqlite::params![status, owner, project], |r| {
                    (0..headers.len())
                        .map(|i| r.get::<_, rusqlite::types::Value>(i).map(show))
                        .collect()
                })?
                .collect::<Result<_, _>>()?;
            print_table(headers, &rows);
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn serve(root: PathBuf, port: u16) -> Result<ExitCode> {
    // G11 1.1: giữ khoá trước khi đụng tới dữ liệu (recover() sẽ trả task `doing` của bản kia về `todo`)
    let started = vo::runner::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let _lock = match vo::lock::acquire(&root, port, &started).context("không tạo được khoá .vo/server.lock")? {
        Ok(l) => l,
        Err(h) => {
            eprintln!("lỗi: {}", vo::lock::busy_message(&root, &h));
            return Ok(ExitCode::from(3));
        }
    };
    let state = vo::web::AppState::new(std::path::absolute(&root).unwrap_or(root));
    state.refresh()?;
    ignore_raw_logs(&state);
    let recovered = state.recover()?;
    let n = state.refresh()?;
    let errors = state.error_count();
    let _watcher = vo::watch::start(state.clone())?;
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("không mở được cổng {port} (có chương trình khác đang dùng?). Thử --port khác"))?;
        println!("Virtual Office OS đang chạy: http://{addr}");
        println!("Office: {}", state.0.root.display());
        println!("Đã đọc {} dự án, {} task, {} lần chạy. {errors} lỗi dữ liệu.", n.projects, n.tasks, n.runs);
        println!("Sửa file trong office/ thì trang web tự cập nhật. Ctrl+C để dừng.");
        if !recovered.is_empty() {
            println!("Lần trước app tắt đột ngột giữa lần chạy. Đã khôi phục:");
            for r in &recovered {
                println!("  - {r}");
            }
        }
        state.spawn_dispatcher();
        if state.auto().paused {
            println!("Dispatcher đang TẠM DỪNG (CEO đã bấm). Bấm Tiếp tục trên sidebar để công ty tự chạy.");
        } else {
            println!("Dispatcher tự động đang BẬT: tự giao việc trong hàng đợi.");
        }
        axum::serve(listener, vo::web::router(state))
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        anyhow::Ok(())
    })?;
    Ok(ExitCode::SUCCESS)
}

/// G11 1.7: `office/.gitignore` chưa có mẫu bỏ log thô (và `[backup] include_raw_logs` không bật) thì thêm vào rồi commit.
fn ignore_raw_logs(state: &vo::web::AppState) {
    let root = &state.0.root;
    match vo::backup::ignore_raw_logs(root) {
        Ok(false) => {}
        Ok(true) => {
            println!("Đã thêm vào office/.gitignore: log thô của lần chạy (RUN-*.log, .stderr, .profile.md, .reverted/) giữ trên đĩa, không commit nữa.");
            if vo::git::is_repo(root) {
                let g = state.config().map(|c| c.git).unwrap_or_default();
                if let Err(e) = vo::git::commit(root, &[".gitignore".into()], "system: không commit log thô của lần chạy (G11 1.7)", &g.name, &g.email) {
                    println!("(Chưa commit được .gitignore: {e})");
                }
            }
        }
        Err(e) => println!("(Không sửa được office/.gitignore: {e:#})"),
    }
}

fn reindex(root: &std::path::Path) -> Result<index::Counts> {
    let o = Office::load(root);
    let mut c = index::open(&index::db_path(root))?;
    index::reindex(&mut c, &o)
}

fn show(v: rusqlite::types::Value) -> String {
    use rusqlite::types::Value::*;
    match v {
        Null => String::new(),
        Integer(i) => i.to_string(),
        Real(f) => f.to_string(),
        Text(s) => s,
        Blob(_) => "<blob>".into(),
    }
}

fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        println!("(không có)");
        return;
    }
    let w = |s: &str| s.chars().count();
    let widths: Vec<usize> = (0..headers.len())
        .map(|i| rows.iter().map(|r| w(&r[i])).chain([w(headers[i])]).max().unwrap_or(0))
        .collect();
    let line = |cells: Vec<&str>| {
        let s: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| if i + 1 == cells.len() { c.to_string() } else { format!("{c}{}", " ".repeat(widths[i] - w(c))) })
            .collect();
        println!("{}", s.join("  "));
    };
    line(headers.to_vec());
    for r in rows {
        line(r.iter().map(String::as_str).collect());
    }
    println!("{} dòng", rows.len());
}
