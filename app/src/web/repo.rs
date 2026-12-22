//! B6: khung "Repo code thật" trên trang task: repo, nhánh, worktree, kết quả test gần nhất, PR draft.

use super::fmt::esc;
use std::path::Path;

/// HTML dựng sẵn cho trang task (rỗng nếu task không có `repo`). `runs`: mã các lần chạy của task.
pub fn task_panel(root: &Path, cfg: Option<&crate::config::Config>, task_path: &str, id: &str, status: &str, runs: &[String]) -> String {
    let Some((repo, pr)) = fields(root, task_path) else { return String::new() };
    if repo.is_empty() {
        return String::new();
    }
    let rc = cfg.and_then(|c| c.repos.get(&repo));
    let br = crate::repo::branch(id);
    let wt_rel = crate::repo::worktree_rel(id);
    let wt = root.join(&wt_rel);
    let mut s = String::from("<section class=\"card pad\"><h2>Repo code thật</h2><ul class=\"kv\">");
    s += &format!("<li>Repo: <code>{}</code>", esc(&repo));
    match rc {
        Some(rc) => s += &format!(" · <span class=\"muted\">{}</span>", esc(&rc.path)),
        None => s += " <span class=\"tag st-blocked\">không có trong vo.toml</span>",
    }
    s += "</li>";
    s += &format!("<li>Nhánh: <code>{}</code>{}</li>", esc(&br), rc.map(|r| format!(" tách từ <code>{}</code>", esc(&r.base))).unwrap_or_default());
    s += &format!(
        "<li>Worktree: <code>{}</code> {}</li>",
        esc(&wt_rel),
        if wt.join(".git").exists() { "" } else { "<span class=\"muted small\">(chưa có: tạo ở lần làm đầu tiên, gỡ sau khi tạo PR)</span>" }
    );
    if let Some(rc) = rc {
        s += &format!("<li>Lệnh test: {}</li>", if rc.test.trim().is_empty() { "<span class=\"muted\">chưa cấu hình</span>".to_string() } else { format!("<code>{}</code>", esc(&rc.test)) });
    }
    if let Some((run, t)) = last_test(root, runs) {
        let (l, cl) = if t.passed { ("Xanh", "st-done") } else { ("Đỏ", "st-blocked") };
        s += &format!(
            "<li>Test gần nhất: <span class=\"tag {cl}\">{l}</span> <a href=\"/runs/{0}\"><code>{0}</code></a> · <a href=\"/file?path={1}\">kết quả</a> <span class=\"muted small\">{2} giây</span></li>",
            esc(&run),
            esc(&t.log),
            t.duration_ms.div_ceil(1000)
        );
    }
    s += "</ul>";
    if !pr.is_empty() {
        s += &format!("<p>PR draft: <a href=\"{0}\" target=\"_blank\" rel=\"noopener\">{0}</a></p>", esc(&pr));
    } else if status == "done" {
        s += &format!(
            "<form method=\"post\" action=\"/tasks/{0}/action\" class=\"act-form\"><input type=\"hidden\" name=\"action\" value=\"open_pr\">\
             <input type=\"hidden\" name=\"back\" value=\"/tasks/{0}\"><input name=\"note\" placeholder=\"Ghi chú (không bắt buộc)\" maxlength=\"300\"> \
             <button class=\"btn primary\">Duyệt code: đẩy nhánh, tạo PR draft</button></form>\
             <p class=\"small muted\">Đẩy <code>{1}</code> lên <code>{2}</code> rồi <code>gh pr create --draft</code>. Không merge: người review trên GitHub tự merge.</p>",
            esc(id),
            esc(&br),
            esc(&rc.map(|r| r.remote.clone()).unwrap_or_else(|| "origin".into()))
        );
    } else {
        s += "<p class=\"small muted\">Reviewer duyệt xong (task Xong) thì CEO bấm tạo PR draft ở đây.</p>";
    }
    s + "</section>"
}

/// `repo`, `pr` trong frontmatter của task.
fn fields(root: &Path, rel: &str) -> Option<(String, String)> {
    let text = crate::frontmatter::normalize(&std::fs::read_to_string(root.join(rel)).ok()?);
    let d = crate::frontmatter::parse(&text).ok()?;
    let get = |k: &str| d.fields.get(k).map(crate::model::value_str).unwrap_or_default().trim().to_string();
    Some((get("repo"), get("pr")))
}

/// Lần test gần nhất trong số `runs` (đọc `test` của RUN json).
fn last_test(root: &Path, runs: &[String]) -> Option<(String, crate::model::TestRecord)> {
    let mut ids: Vec<&String> = runs.iter().collect();
    ids.sort();
    ids.into_iter().rev().find_map(|id| {
        let d = id.trim_start_matches("RUN-");
        let p = root.join(format!("runs/{}-{}/{id}.json", d.get(..4)?, d.get(4..6)?));
        let r: crate::model::Run = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
        r.test.map(|t| (id.clone(), t))
    })
}
