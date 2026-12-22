//! Bài học `memory/lessons.md` (G15 bước C, spec mục 5.5, DEC-0054).
//!
//! - Bài học đã chuyển thành luật máy hoặc vào prompt có dòng `- Đã chuyển: K-001` / `- Đã chuyển: DX-0007`.
//! - [`active`]: bài học còn hiệu lực cho 1 lần chạy (nhãn khớp vai trò, phòng, hoặc `[tất cả]`; chưa chuyển), mới nhất
//!   trước. Runner nạp vào hồ sơ `/work` thay cho việc agent tự đọc cả file.
//! - [`mark_moved`]: ghi `- Đã chuyển: …` vào cuối đúng mục bài học (Rust ghi khi CEO duyệt sửa prompt dẫn mã LES).

use std::path::Path;

pub const FILE: &str = "memory/lessons.md";
pub const MOVED: &str = "- Đã chuyển:";
/// Số bài học tối đa nạp vào hồ sơ.
pub const MAX_ACTIVE: usize = 10;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lesson {
    pub id: String,
    pub date: String,
    /// Nhãn trong `[…]` của dòng tiêu đề, vd `["analyst", "software"]`
    pub tags: Vec<String>,
    /// Toàn bộ nội dung dưới tiêu đề (không có dòng trống ở 2 đầu)
    pub body: String,
    /// Giá trị dòng `- Đã chuyển:` (rỗng = còn hiệu lực)
    pub moved: String,
}

/// Đọc các mục `## LES-…` (bỏ phần mẫu trong khối trích dẫn `>` ở đầu file).
pub fn parse(text: &str) -> Vec<Lesson> {
    let mut out: Vec<Lesson> = vec![];
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("## LES-") {
            let parts: Vec<&str> = h.split('·').map(str::trim).collect();
            let tags = parts.get(2).map(|t| t.split(['[', ']']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default();
            out.push(Lesson { id: format!("LES-{}", parts[0]), date: parts.get(1).unwrap_or(&"").to_string(), tags, ..Default::default() });
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        if l.starts_with("## ") || l.starts_with("# ") {
            continue;
        }
        if let Some(v) = l.trim_start().strip_prefix(MOVED) {
            cur.moved = v.trim().to_string();
        }
        cur.body.push_str(l);
        cur.body.push('\n');
    }
    for x in &mut out {
        x.body = x.body.trim().to_string();
    }
    out
}

pub fn load(root: &Path) -> Vec<Lesson> {
    parse(&std::fs::read_to_string(root.join(FILE)).unwrap_or_default())
}

/// Bài học còn hiệu lực cho vai trò `role`, phòng `dept`: tối đa [`MAX_ACTIVE`], mới nhất trước.
pub fn active(root: &Path, role: &str, dept: &str) -> Vec<Lesson> {
    let mut v: Vec<Lesson> = load(root)
        .into_iter()
        .filter(|l| l.moved.is_empty())
        .filter(|l| l.tags.iter().any(|t| t == role || (!dept.is_empty() && t == dept) || t == "tất cả"))
        .collect();
    v.reverse();
    v.truncate(MAX_ACTIVE);
    v
}

/// Phần hồ sơ `/work`. `None` khi không có bài học nào áp.
pub fn profile_part(root: &Path, role: &str, dept: &str) -> Option<String> {
    let v = active(root, role, dept);
    if v.is_empty() {
        return None;
    }
    let mut s = format!(
        "## Bài học còn hiệu lực (nguồn: `{FILE}`)\n\nHệ thống chọn sẵn {} bài học gắn vai trò `{role}`{} hoặc `[tất cả]`, mới nhất trước. Bài học đã thành luật máy hoặc đã vào hồ sơ vai trò (dòng `Đã chuyển`) không nhắc lại ở đây.\n",
        v.len(),
        if dept.is_empty() { String::new() } else { format!(", phòng `{dept}`") }
    );
    for l in &v {
        s += &format!("\n### {} · {} · [{}]\n{}\n", l.id, l.date, l.tags.join("] ["), l.body);
    }
    Some(s)
}

/// Ghi `- Đã chuyển: <to>` vào cuối từng mục `ids` chưa có dòng này. Trả (văn bản mới, các mã đã ghi).
pub fn mark_moved(text: &str, ids: &[String], to: &str) -> (String, Vec<String>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + ids.len());
    let mut done = vec![];
    let mut cur: Option<String> = None;
    let mut has_moved = false;
    let flush = |out: &mut Vec<String>, cur: &Option<String>, has: bool, done: &mut Vec<String>| {
        if let Some(id) = cur.as_ref().filter(|id| ids.contains(id) && !has) {
            // chèn trước các dòng trống ở cuối mục
            let mut k = out.len();
            while k > 0 && out[k - 1].trim().is_empty() {
                k -= 1;
            }
            out.insert(k, format!("{MOVED} {to}"));
            done.push(id.clone());
        }
    };
    for l in lines {
        if l.starts_with("## ") {
            flush(&mut out, &cur, has_moved, &mut done);
            cur = l.strip_prefix("## ").and_then(|h| h.split('·').next()).map(|x| x.trim().to_string()).filter(|x| x.starts_with("LES-"));
            has_moved = false;
        } else if l.trim_start().starts_with(MOVED) {
            has_moved = true;
        }
        out.push(l.to_string());
    }
    flush(&mut out, &cur, has_moved, &mut done);
    (out.join("\n"), done)
}

/// Mã `LES-NNNN` nhắc trong văn bản (không trùng, theo thứ tự gặp).
pub fn cited(text: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for w in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        if w.len() == 8 && w.starts_with("LES-") && w[4..].chars().all(|c| c.is_ascii_digit()) && !v.iter().any(|x| x == w) {
            v.push(w.to_string());
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "# Bài học\n\n> Mẫu:\n> ## LES-0001 · x\n\n## LES-0001 · 2026-12-03 · [marketing] [tất cả]\n- Bối cảnh: a\n- Bài học: b\n\n## LES-0002 · 2026-12-03 · [coder] [software]\n- Bài học: c\n- Đã chuyển: K-002\n\n## LES-0003 · 2026-12-21 · [coder]\n- Bài học: d\n";

    #[test]
    fn parse_and_active() {
        let v = parse(T);
        assert_eq!(v.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["LES-0001", "LES-0002", "LES-0003"], "dòng mẫu `> ## LES` không tính");
        assert_eq!(v[1].tags, ["coder", "software"]);
        assert_eq!(v[1].moved, "K-002");
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("memory")).unwrap();
        std::fs::write(tmp.path().join(FILE), T).unwrap();
        let a: Vec<String> = active(tmp.path(), "coder", "software").into_iter().map(|l| l.id).collect();
        assert_eq!(a, ["LES-0003", "LES-0001"], "đã chuyển thì bỏ; [tất cả] áp cho mọi người; mới nhất trước");
        assert!(profile_part(tmp.path(), "coder", "").unwrap().contains("### LES-0003 · 2026-12-21 · [coder]\n- Bài học: d"));
    }

    #[test]
    fn mark() {
        let (t, done) = mark_moved(T, &["LES-0001".into(), "LES-0002".into(), "LES-0009".into()], "DX-0007");
        assert_eq!(done, ["LES-0001"], "LES-0002 đã chuyển rồi, LES-0009 không có");
        assert!(t.contains("- Bài học: b\n- Đã chuyển: DX-0007\n\n## LES-0002"), "{t}");
        assert_eq!(t.matches("Đã chuyển").count(), 2);
        let (t2, d2) = mark_moved(T, &["LES-0003".into()], "K-004");
        assert!(t2.ends_with("- Bài học: d\n- Đã chuyển: K-004\n"), "{t2:?}");
        assert_eq!(d2, ["LES-0003"]);
        assert_eq!(cited("Lý do: LES-0004 và T-0011 (LES-0004), LES-12"), ["LES-0004"]);
    }
}
