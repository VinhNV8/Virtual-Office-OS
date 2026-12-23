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

/// Phạm vi ghi cụ thể của 1 lần chạy, từ các mục `write` trong vo.toml:
/// `<task>` → file task đang giao, `<outputs>` → vùng output của task ([`output_scope`]).
/// Không có task (PM lập kế hoạch) thì bỏ 2 ký hiệu này.
pub fn expand(patterns: &[String], task_path: &str, outputs: &[String]) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for p in patterns {
        let add: Vec<String> = match p.as_str() {
            "<task>" if task_path.is_empty() => vec![],
            "<task>" => vec![task_path.to_string()],
            "<outputs>" if task_path.is_empty() => vec![],
            "<outputs>" => outputs.to_vec(),
            _ => vec![p.clone()],
        };
        for a in add {
            if !v.contains(&a) {
                v.push(a);
            }
        }
    }
    v
}

/// Vùng output của task `task_id` (file task ở `projects/<P>/tasks/`): thư mục riêng `projects/<P>/outputs/<task_id>/**`
/// cộng các đường dẫn khai báo ở mục `## Output`. Đường dẫn khai báo phải nằm trong `projects/<P>/outputs/`
/// (viết tắt `outputs/...` tính từ thư mục dự án; kết thúc bằng `/` = cả thư mục). Đường dẫn khác bị bỏ qua.
pub fn output_scope(task_path: &str, task_id: &str, declared: &[String]) -> Vec<String> {
    let Some((pdir, _)) = task_path.rsplit_once("/tasks/") else {
        return vec![];
    };
    let base = format!("{pdir}/outputs/");
    let mut v = vec![format!("{base}{task_id}/**")];
    for d in declared {
        let d = d.replace('\\', "/");
        let d = d.trim_start_matches("./");
        let mut full = if d.starts_with("projects/") {
            d.to_string()
        } else if d.starts_with("outputs/") {
            format!("{pdir}/{d}")
        } else {
            continue;
        };
        if full.ends_with('/') {
            full.push_str("**");
        }
        if full.len() > base.len() && full.starts_with(&base) && !full.split('/').any(|s| s.is_empty() || s == "." || s == "..") && !v.contains(&full) {
            v.push(full);
        }
    }
    v
}

/// File agent không bao giờ được ghi, kể cả khi `write` trong vo.toml khớp: luật chơi và thước đo (G15, DEC-0052).
pub const NEVER: [&str; 1] = [crate::checks::FILE];

/// `path` nằm trong phạm vi ghi (các glob đã [`expand`]), không thuộc [`NEVER`] và không nằm trong `chat/`
/// (G17: hội thoại với CEO chỉ server ghi).
pub fn allowed(scope: &[String], path: &str) -> bool {
    !NEVER.contains(&path) && !path.starts_with(&format!("{}/", crate::chat::DIR)) && scope.iter().any(|p| glob_match(p, path))
}

/// 2 glob có thể cùng khớp 1 đường dẫn nào đó không. Không chắc thì trả `true` (an toàn: 2 lần chạy chờ nhau).
pub fn globs_overlap(a: &str, b: &str) -> bool {
    fn wild(s: &str) -> bool {
        s.contains(['*', '?'])
    }
    fn seg(x: &str, y: &str) -> bool {
        match (wild(x), wild(y)) {
            (false, false) => x == y,
            (true, false) => glob_match(x, y),
            (false, true) => glob_match(y, x),
            (true, true) => true,
        }
    }
    fn go(p: &[&str], q: &[&str]) -> bool {
        match (p.first(), q.first()) {
            (None, None) => true,
            (Some(&"**"), _) => go(&p[1..], q) || (!q.is_empty() && go(p, &q[1..])),
            (_, Some(&"**")) => go(p, &q[1..]) || (!p.is_empty() && go(&p[1..], q)),
            (Some(x), Some(y)) => seg(x, y) && go(&p[1..], &q[1..]),
            _ => false,
        }
    }
    let p: Vec<&str> = a.split('/').collect();
    let q: Vec<&str> = b.split('/').collect();
    go(&p, &q)
}

/// Cặp glob đầu tiên của 2 phạm vi có thể trùng nhau (`None` = 2 lần chạy ghi ở 2 vùng tách biệt).
pub fn scopes_overlap<'a>(a: &'a [String], b: &'a [String]) -> Option<(&'a str, &'a str)> {
    a.iter().find_map(|x| b.iter().find(|y| globs_overlap(x, y)).map(|y| (x.as_str(), y.as_str())))
}

/// File agent đã ghi theo stream-json của claude (tool Write, Edit, MultiEdit, NotebookEdit), tương đối từ office/.
/// Dùng để biết file nằm ngoài mọi phạm vi là do lần chạy nào ghi, khi nhiều lần chạy diễn ra cùng lúc.
pub fn written(stream: &str, root: &Path) -> BTreeSet<String> {
    // Bỏ tiền tố không phân biệt hoa thường (ổ đĩa Windows `D:` / `d:`), so từng ký tự để không lệch byte với chữ có dấu
    fn strip_ci<'a>(p: &'a str, prefix: &str) -> Option<&'a str> {
        let mut pc = p.chars();
        let mut n = 0;
        for c in prefix.chars() {
            let x = pc.next()?;
            if !x.to_lowercase().eq(c.to_lowercase()) {
                return None;
            }
            n += x.len_utf8();
        }
        Some(&p[n..])
    }
    let r = format!("{}/", root.to_string_lossy().replace('\\', "/").trim_end_matches('/'));
    let mut out = BTreeSet::new();
    for l in stream.lines() {
        if !l.contains("\"tool_use\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l.trim()) else { continue };
        for c in v["message"]["content"].as_array().into_iter().flatten() {
            if c["type"] != "tool_use" || !matches!(c["name"].as_str(), Some("Write" | "Edit" | "MultiEdit" | "NotebookEdit")) {
                continue;
            }
            let Some(p) = c["input"]["file_path"].as_str().or_else(|| c["input"]["notebook_path"].as_str()) else { continue };
            let p = p.replace('\\', "/");
            let rel = strip_ci(&p, &r).unwrap_or(&p);
            out.insert(rel.trim_start_matches("./").to_string());
        }
    }
    out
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
        let w = expand(&["projects/**/outputs/**".to_string(), "<task>".into()], "projects/P/tasks/T-0001.md", &[]);
        assert!(allowed(&w, "projects/P/tasks/T-0001.md"));
        assert!(!allowed(&w, "projects/P/tasks/T-0002.md"));
        assert_eq!(expand(&["<task>".to_string(), "<outputs>".into(), "inbox/REQ-*.md".into()], "", &["x".into()]), ["inbox/REQ-*.md"]);
    }

    #[test]
    fn output_scopes() {
        let t = "projects/P-002-blog/tasks/T-0003.md";
        let decl: Vec<String> = ["outputs/landing/index.html", "projects/P-002-blog/outputs/a.md", "outputs/site/", "projects/P-009-khac/outputs/x.md", "company/charter.md", "outputs/../tasks/T-0004.md", "./outputs/b.md"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            output_scope(t, "T-0003", &decl),
            [
                "projects/P-002-blog/outputs/T-0003/**",
                "projects/P-002-blog/outputs/landing/index.html",
                "projects/P-002-blog/outputs/a.md",
                "projects/P-002-blog/outputs/site/**",
                "projects/P-002-blog/outputs/b.md",
            ]
        );
        let w = expand(&["<outputs>".to_string(), "<task>".into()], t, &output_scope(t, "T-0003", &decl));
        assert!(allowed(&w, "projects/P-002-blog/outputs/T-0003/css/a.css"));
        assert!(allowed(&w, "projects/P-002-blog/outputs/site/index.html"));
        assert!(!allowed(&w, "projects/P-002-blog/outputs/T-0004/a.md"), "thư mục của task khác");
        assert!(!allowed(&w, "projects/P-002-blog/outputs/c.md"), "file không khai báo");
        assert!(allowed(&w, t));
    }

    #[test]
    fn overlaps() {
        let o = globs_overlap;
        assert!(o("projects/P-2/outputs/T-1/**", "projects/P-2/outputs/T-1/a.md"));
        assert!(!o("projects/P-2/outputs/T-1/**", "projects/P-2/outputs/T-2/**"));
        assert!(!o("projects/P-2/outputs/T-1/**", "projects/P-2/outputs/a.md"));
        assert!(o("projects/P-2/outputs/**", "projects/P-2/outputs/T-2/**"), "glob cũ chồng mọi thư mục output");
        assert!(o("projects/**/tasks/T-*.md", "projects/P-2/tasks/T-0001.md"));
        assert!(!o("projects/*/project.md", "projects/P-2/outputs/T-1/**"));
        assert!(o("projects/**/project.md", "projects/P-2/outputs/T-1/**"), "outputs/T-1/project.md cũng khớp");
        assert!(!o("projects/*/project.md", "projects/P-2/tasks/T-0001.md"));
        assert!(o("memory/lessons.md", "memory/lessons.md"));
        assert!(!o("memory/lessons.md", "memory/decisions.md"));
        assert!(o("inbox/REQ-*.md", "inbox/REQ-0003.md"));
        assert!(o("**", "a/b/c"));
        assert!(!o("a/b", "a/b/c"));
        let a = ["projects/P-2/outputs/T-1/**".to_string(), "projects/P-2/tasks/T-1.md".into()];
        let b = ["memory/lessons.md".to_string(), "projects/*/project.md".into(), "projects/P-2/tasks/T-9.md".into()];
        assert_eq!(scopes_overlap(&a, &b), None);
        let c = ["projects/*/tasks/T-*.md".to_string()];
        assert_eq!(scopes_overlap(&a, &c), Some(("projects/P-2/tasks/T-1.md", "projects/*/tasks/T-*.md")));
    }

    #[test]
    fn written_paths() {
        let root = Path::new(r"D:\Văn phòng\office");
        let s = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"d:\\Văn phòng\\office\\projects\\P\\outputs\\a.md"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"projects/P/tasks/T-1.md"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"company/charter.md"}}]}}"#,
            "không phải json",
        ]
        .join("\n");
        assert_eq!(written(&s, root).into_iter().collect::<Vec<_>>(), ["projects/P/outputs/a.md", "projects/P/tasks/T-1.md"]);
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
