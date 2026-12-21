//! Việc hệ thống làm thay Reviewer sau khi duyệt: chép bài học vào `memory/lessons.md`, đóng dự án và REQ.
//!
//! Nhờ vậy Reviewer chỉ ghi file task được giao (`write = ["<task>"]`), không còn file chung nào,
//! nên nhiều Reviewer chạy cùng lúc được, kể cả trong cùng 1 dự án. Hệ thống ghi các file chung
//! khi kết thúc lần chạy (đã giữ khoá ghi), lần lượt từng lần chạy, nên không ghi đè nhau và số LES không trùng.

use crate::edit::{append_log, set_field};
use crate::frontmatter::normalize;
use crate::model::{ProjectStatus, RequestStatus, TaskStatus};
use crate::store::{Office, write_atomic};
use anyhow::{Context, Result};
use std::path::Path;

pub const LESSONS: &str = "memory/lessons.md";
/// Mục trong file task nơi Reviewer viết bài học.
pub const LESSON_SECTION: &str = "## Bài học";

/// Khối bài học chưa chép trong mục `## Bài học` của file task: `### [vai trò] [phòng ban]` + các dòng `- ...`.
/// Khối đã chép có tiêu đề `### LES-0007 · ...` và bị bỏ qua. Trả (số dòng tiêu đề, nhãn, nội dung).
fn pending_lessons(text: &str) -> Vec<(usize, String, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(h) = lines.iter().position(|l| l.trim_end() == LESSON_SECTION) else {
        return vec![];
    };
    let end = lines.iter().skip(h + 1).position(|l| l.starts_with("## ")).map_or(lines.len(), |i| i + h + 1);
    let mut out = vec![];
    let mut i = h + 1;
    while i < end {
        let Some(tags) = lines[i].strip_prefix("### ") else {
            i += 1;
            continue;
        };
        let head = i;
        i += 1;
        while i < end && !lines[i].starts_with("### ") {
            i += 1;
        }
        let tags = tags.trim();
        if tags.starts_with("LES-") {
            continue;
        }
        let body = lines[head + 1..i].join("\n").trim().to_string();
        if !body.is_empty() {
            out.push((head, if tags.is_empty() { "[tất cả]".into() } else { tags.to_string() }, body));
        }
    }
    out
}

/// Số LES lớn nhất đang có trong `memory/lessons.md`.
fn last_les(lessons: &str) -> u32 {
    lessons
        .lines()
        .filter_map(|l| l.strip_prefix("## LES-"))
        .filter_map(|r| r.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
        .max()
        .unwrap_or(0)
}

/// Chép các bài học mới trong file task `task_rel` vào cuối `memory/lessons.md` (đánh số LES tiếp theo, ngày `date`),
/// rồi đổi tiêu đề khối trong file task thành `### LES-xxxx · <nhãn>` để không chép lại. Trả các mã LES đã thêm.
pub fn harvest_lessons(root: &Path, task_rel: &str, date: &str) -> Result<Vec<String>> {
    let task_path = root.join(task_rel);
    let Ok(raw) = std::fs::read_to_string(&task_path) else { return Ok(vec![]) };
    let task = normalize(&raw);
    let found = pending_lessons(&task);
    if found.is_empty() {
        return Ok(vec![]);
    }
    let path = root.join(LESSONS);
    let mut lessons = std::fs::read_to_string(&path).map(|t| normalize(&t)).unwrap_or_else(|_| "# Bài học\n".into());
    let mut n = last_les(&lessons);
    let mut lines: Vec<String> = task.split('\n').map(str::to_string).collect();
    let mut ids = vec![];
    for (head, tags, body) in found {
        n += 1;
        let id = format!("LES-{n:04}");
        lessons = format!("{}\n\n## {id} · {date} · {tags}\n{body}\n", lessons.trim_end());
        lines[head] = format!("### {id} · {tags}");
        ids.push(id);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(&path, lessons.as_bytes()).with_context(|| format!("không ghi được {LESSONS}"))?;
    write_atomic(&task_path, lines.join("\n").as_bytes()).with_context(|| format!("không ghi được {task_rel}"))?;
    Ok(ids)
}

/// 1 file cần sửa khi đóng dự án: (đường dẫn, các trường, câu Log).
pub type Edit = (String, Vec<(&'static str, String)>, String);

/// Dự án `project` xong chưa: đang `active`, có task, và mọi task đã `done`/`cancelled`
/// (`closing` = task vừa được đóng và trạng thái mới, mà `o` chưa thấy: CEO nghiệm thu / huỷ trước khi ghi file).
/// Xong thì trả các sửa đổi: `project.md` → done, REQ tương ứng → done (nếu chưa).
pub fn close_project(o: &Office, project: &str, closing: Option<(&str, TaskStatus)>) -> Vec<Edit> {
    let Some(p) = o.projects.iter().find(|p| p.id == project) else { return vec![] };
    if p.status != ProjectStatus::Active {
        return vec![];
    }
    let tasks: Vec<_> = o.tasks.iter().filter(|t| t.project == project).collect();
    let status = |t: &crate::model::Task| closing.filter(|c| c.0 == t.id).map_or(t.status, |c| c.1);
    let closed = |t: &&crate::model::Task| matches!(status(t), TaskStatus::Done | TaskStatus::Cancelled);
    if tasks.is_empty() || !tasks.iter().all(closed) {
        return vec![];
    }
    let done = tasks.iter().filter(|t| status(t) == TaskStatus::Done).count();
    let mut out = vec![(p.path.clone(), vec![("status", "done".to_string())], format!("Dự án xong: {done}/{} task done, còn lại đã huỷ", tasks.len()))];
    if done == tasks.len() {
        out[0].2 = format!("Dự án xong: cả {done} task đã done");
    }
    if let Some(r) = o.requests.iter().find(|r| r.id == p.request && !matches!(r.status, RequestStatus::Done | RequestStatus::Rejected)) {
        out.push((r.path.clone(), vec![("status", "done".to_string())], format!("Xong: dự án {project} đã xong")));
    }
    out
}

/// Ghi các sửa đổi của [`close_project`] (dòng Log `line(câu)` do người gọi định dạng). Trả các file đã ghi.
pub fn apply(root: &Path, edits: &[Edit], line: impl Fn(&str) -> String) -> Result<Vec<String>> {
    let mut files = vec![];
    for (rel, fields, msg) in edits {
        let full = root.join(rel);
        let mut t = normalize(&std::fs::read_to_string(&full).with_context(|| rel.clone())?);
        for (k, v) in fields {
            t = set_field(&t, k, v).with_context(|| rel.clone())?;
        }
        t = append_log(&t, &line(msg));
        write_atomic(&full, t.as_bytes()).with_context(|| format!("không ghi được {rel}"))?;
        files.push(rel.clone());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASK: &str = "---\nid: T-1\n---\n## Review\n### Lần 1 · x\n- [Đạt] a\n\n## Bài học\n### LES-0002 · [writer]\n- Bài học: cũ\n\n### [writer] [marketing]\n- Bối cảnh: T-1\n- Bài học: mới\n\n### [coder]\n\n## Log\n- 2026-12-21 10:00 [pm] Tạo task\n";

    #[test]
    fn pending_skips_copied_and_empty() {
        let p = pending_lessons(TASK);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].1, "[writer] [marketing]");
        assert_eq!(p[0].2, "- Bối cảnh: T-1\n- Bài học: mới");
        assert!(pending_lessons("---\n---\n## Log\n").is_empty());
    }

    #[test]
    fn numbers_follow_the_largest() {
        assert_eq!(last_les("# Bài học\n## LES-0003 · a\n## LES-0010 · b\n> ## LES-0099 mẫu\n"), 10);
        assert_eq!(last_les(""), 0);
    }

    #[test]
    fn harvest_appends_and_marks() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("memory")).unwrap();
        std::fs::create_dir_all(d.path().join("t")).unwrap();
        std::fs::write(d.path().join(LESSONS), "# Bài học\n\n## LES-0004 · 2026-12-20 · [coder]\n- Bài học: x\n").unwrap();
        std::fs::write(d.path().join("t/T-1.md"), TASK).unwrap();
        assert_eq!(harvest_lessons(d.path(), "t/T-1.md", "2026-12-21").unwrap(), ["LES-0005"]);
        let l = std::fs::read_to_string(d.path().join(LESSONS)).unwrap();
        assert!(l.ends_with("\n\n## LES-0005 · 2026-12-21 · [writer] [marketing]\n- Bối cảnh: T-1\n- Bài học: mới\n"), "{l}");
        let t = std::fs::read_to_string(d.path().join("t/T-1.md")).unwrap();
        assert!(t.contains("### LES-0005 · [writer] [marketing]\n- Bối cảnh"));
        // Lần sau không chép lại
        assert!(harvest_lessons(d.path(), "t/T-1.md", "2026-12-22").unwrap().is_empty());
    }
}
