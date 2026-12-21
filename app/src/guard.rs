//! Kiểm tra sau mỗi lần chạy agent (G5.5): agent đã đổi file nào, có nằm trong phạm vi được ghi không.
//! Chụp nội dung mọi file trước khi chạy, so sánh sau khi chạy, hoàn tác file ngoài phạm vi.
//! Không dựa vào git, nên vẫn đúng khi `office/` còn thay đổi chưa commit.

use crate::store::write_atomic;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Nội dung các file trong office/ tại 1 thời điểm (đường dẫn tương đối, dùng `/`).
#[derive(Debug, Clone, Default)]
pub struct Snapshot(pub BTreeMap<String, Vec<u8>>);

/// Thư mục/file không theo dõi: index, git, log của Claude Code, file tạm.
fn ignored(rel: &str) -> bool {
    rel.starts_with(".vo/")
        || rel.starts_with(".git/")
        || rel == ".git"
        || rel.starts_with(".claude/logs/")
        || rel.contains(".tmp-")
        || rel.ends_with('~')
}

impl Snapshot {
    pub fn take(root: &Path) -> Snapshot {
        let mut m = BTreeMap::new();
        for e in walkdir::WalkDir::new(root).into_iter().filter_entry(|e| !matches!(e.file_name().to_str(), Some(".git" | ".vo"))).flatten() {
            if !e.file_type().is_file() {
                continue;
            }
            let rel = e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
            if ignored(&rel) {
                continue;
            }
            if let Ok(b) = fs::read(e.path()) {
                m.insert(rel, b);
            }
        }
        Snapshot(m)
    }

    /// File đã thêm, sửa, xoá so với `before`.
    pub fn diff(before: &Snapshot, after: &Snapshot) -> Vec<Changed> {
        let keys: BTreeSet<&String> = before.0.keys().chain(after.0.keys()).collect();
        keys.into_iter()
            .filter_map(|k| {
                let kind = match (before.0.get(k), after.0.get(k)) {
                    (None, Some(_)) => Kind::Added,
                    (Some(_), None) => Kind::Deleted,
                    (Some(a), Some(b)) if a != b => Kind::Modified,
                    _ => return None,
                };
                Some(Changed { path: k.clone(), kind })
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    pub path: String,
    pub kind: Kind,
}

impl Changed {
    pub fn label(&self) -> String {
        let k = match self.kind {
            Kind::Added => "tạo",
            Kind::Modified => "sửa",
            Kind::Deleted => "xoá",
        };
        format!("{k} {}", self.path)
    }
}

/// So khớp glob đơn giản: `**` = mọi thư mục (kể cả không có), `*` = mọi ký tự trong 1 phần đường dẫn.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    fn seg(p: &str, s: &str) -> bool {
        // `*` trong 1 phần đường dẫn
        let (pb, sb) = (p.as_bytes(), s.as_bytes());
        let (mut i, mut j, mut star, mut mark) = (0, 0, usize::MAX, 0);
        while j < sb.len() {
            if i < pb.len() && (pb[i] == sb[j] || pb[i] == b'?') {
                i += 1;
                j += 1;
            } else if i < pb.len() && pb[i] == b'*' {
                star = i;
                mark = j;
                i += 1;
            } else if star != usize::MAX {
                i = star + 1;
                mark += 1;
                j = mark;
            } else {
                return false;
            }
        }
        while i < pb.len() && pb[i] == b'*' {
            i += 1;
        }
        i == pb.len()
    }
    fn parts(p: &[&str], s: &[&str]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(&"**") => (0..=s.len()).any(|k| parts(&p[1..], &s[k..])),
            Some(first) => !s.is_empty() && seg(first, s[0]) && parts(&p[1..], &s[1..]),
        }
    }
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    parts(&p, &s)
}

/// Phạm vi ghi của agent trong 1 lần chạy: các glob trong vo.toml, `<task>` thay bằng file task đang giao.
pub fn allowed(patterns: &[String], task_path: &str, path: &str) -> bool {
    patterns.iter().any(|p| if p == "<task>" { !task_path.is_empty() && path == task_path } else { glob_match(p, path) })
}

/// Đưa file về như trong `before` (xoá file mới tạo). Lưu bản của agent vào `keep_dir` để CEO xem lại.
pub fn revert(root: &Path, before: &Snapshot, changes: &[Changed], keep_dir: &str) -> std::io::Result<()> {
    for c in changes {
        let full = root.join(&c.path);
        if c.kind != Kind::Deleted
            && let Ok(b) = fs::read(&full)
        {
            write_atomic(&root.join(keep_dir).join(&c.path), &b)?;
        }
        match before.0.get(&c.path) {
            Some(old) => write_atomic(&full, old)?,
            None => {
                let _ = fs::remove_file(&full);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("projects/**/outputs/**", "projects/P-001-x/outputs/a.md"));
        assert!(glob_match("projects/**/outputs/**", "projects/P-001-x/outputs/site/css/a.css"));
        assert!(!glob_match("projects/**/outputs/**", "projects/P-001-x/tasks/T-0001.md"));
        assert!(glob_match("projects/**/tasks/T-*.md", "projects/P-002-y/tasks/T-0004.md"));
        assert!(glob_match("projects/**/project.md", "projects/P-002-y/project.md"));
        assert!(glob_match("inbox/REQ-*.md", "inbox/REQ-0002.md"));
        assert!(!glob_match("inbox/REQ-*.md", "inbox/sub/REQ-0002.md"));
        assert!(!glob_match("memory/lessons.md", "memory/decisions.md"));
        let w = vec!["projects/**/outputs/**".to_string(), "<task>".into()];
        assert!(allowed(&w, "projects/P/tasks/T-0001.md", "projects/P/tasks/T-0001.md"));
        assert!(!allowed(&w, "projects/P/tasks/T-0001.md", "projects/P/tasks/T-0002.md"));
    }

    #[test]
    fn snapshot_diff_and_revert() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("a")).unwrap();
        fs::write(r.join("a/x.md"), "cũ").unwrap();
        fs::write(r.join("a/del.md"), "sẽ xoá").unwrap();
        let before = Snapshot::take(r);
        fs::write(r.join("a/x.md"), "mới").unwrap();
        fs::remove_file(r.join("a/del.md")).unwrap();
        fs::write(r.join("a/new.md"), "thêm").unwrap();
        fs::create_dir_all(r.join(".vo")).unwrap();
        fs::write(r.join(".vo/index.db"), "bỏ qua").unwrap();
        let ch = Snapshot::diff(&before, &Snapshot::take(r));
        assert_eq!(ch.iter().map(Changed::label).collect::<Vec<_>>(), ["xoá a/del.md", "tạo a/new.md", "sửa a/x.md"]);
        revert(r, &before, &ch, "runs/keep").unwrap();
        assert_eq!(fs::read_to_string(r.join("a/x.md")).unwrap(), "cũ");
        assert_eq!(fs::read_to_string(r.join("a/del.md")).unwrap(), "sẽ xoá");
        assert!(!r.join("a/new.md").exists());
        assert_eq!(fs::read_to_string(r.join("runs/keep/a/x.md")).unwrap(), "mới", "giữ bản của agent");
    }
}
