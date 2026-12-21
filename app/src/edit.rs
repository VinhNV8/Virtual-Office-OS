//! Sửa file Markdown có frontmatter mà giữ nguyên phần còn lại: đổi 1 trường, thêm 1 dòng Log.
//! Mọi hàm nhận và trả văn bản đã chuẩn hoá (LF, không BOM).

use anyhow::{Result, bail};

/// Đặt giá trị cho `key` trong frontmatter. `value` là YAML đã định dạng sẵn (xem [`yaml_str`]).
/// Thiếu trường thì thêm vào cuối frontmatter. Giá trị nhiều dòng cũ (danh sách dạng khối) bị thay hết.
pub fn set_field(text: &str, key: &str, value: &str) -> Result<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        bail!("file không có frontmatter");
    }
    let Some(end) = lines.iter().skip(1).position(|l| l.trim_end() == "---").map(|i| i + 1) else {
        bail!("frontmatter không có dòng `---` đóng");
    };
    let new_line = format!("{key}: {value}");
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 1);
    let mut found = false;
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if i > 0 && i < end && !found && l.strip_prefix(key).is_some_and(|r| r.starts_with(':')) {
            out.push(new_line.clone());
            found = true;
            i += 1;
            // Bỏ các dòng tiếp nối của giá trị cũ (thụt lề hoặc `- `)
            while i < end && (lines[i].starts_with(' ') || lines[i].starts_with('\t') || lines[i].starts_with("- ")) {
                i += 1;
            }
            continue;
        }
        if i == end && !found {
            out.push(new_line.clone());
        }
        out.push(l.to_string());
        i += 1;
    }
    Ok(out.join("\n"))
}

/// Thêm 1 dòng vào cuối mục `## Log` (sau dòng có nội dung cuối cùng). Chưa có mục Log thì tạo ở cuối file.
pub fn append_log(text: &str, line: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(h) = lines.iter().position(|l| l.trim_end() == "## Log") else {
        return format!("{}\n\n## Log\n{line}\n", text.trim_end());
    };
    let end = lines.iter().skip(h + 1).position(|l| l.starts_with("## ")).map(|i| i + h + 1).unwrap_or(lines.len());
    let last = (h + 1..end).rev().find(|&i| !lines[i].trim().is_empty()).unwrap_or(h);
    let mut out: Vec<&str> = lines[..=last].to_vec();
    out.push(line);
    out.extend_from_slice(&lines[last + 1..]);
    let mut s = out.join("\n");
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// Chuỗi YAML 1 dòng: để trơn khi an toàn, ngược lại đặt trong ngoặc kép (dạng JSON, cũng là YAML hợp lệ).
pub fn yaml_str(s: &str) -> String {
    let plain = !s.is_empty()
        && s == s.trim()
        && !s.contains(|c: char| ":#'\"[]{},&*!|>%@`\\\n\r\t".contains(c))
        && !s.starts_with(['-', '?', '.'])
        && !matches!(s.to_lowercase().as_str(), "true" | "false" | "yes" | "no" | "on" | "off" | "null" | "~")
        && s.parse::<f64>().is_err();
    if plain { s.to_string() } else { serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()) }
}

/// Gộp ghi chú nhiều dòng thành 1 dòng (cho mục Log).
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontmatter;

    const DOC: &str = "---\nid: T-0001\ntitle: Cũ\ndepends_on:\n  - T-0002\n  - T-0003\nstatus: todo\n---\n## Mô tả\nabc\n\n## Log\n- 2026-12-01 09:00 [pm] Tạo task\n\n## Ghi chú\nx\n";

    #[test]
    fn set_existing_and_block_list() {
        let t = set_field(DOC, "status", "blocked").unwrap();
        assert!(t.contains("\nstatus: blocked\n---\n"));
        let t = set_field(&t, "depends_on", "[]").unwrap();
        assert!(t.contains("title: Cũ\ndepends_on: []\nstatus: blocked\n"), "{t}");
        assert!(t.ends_with("## Ghi chú\nx\n"), "thân file giữ nguyên");
    }

    #[test]
    fn set_missing_adds_before_close() {
        let t = set_field(DOC, "deadline", "2026-12-31").unwrap();
        assert!(t.contains("status: todo\ndeadline: 2026-12-31\n---\n"));
        assert!(set_field("không có frontmatter", "a", "b").is_err());
    }

    #[test]
    fn prefix_key_not_confused() {
        let t = set_field("---\nstatus_note: a\nstatus: todo\n---\n", "status", "done").unwrap();
        assert_eq!(t, "---\nstatus_note: a\nstatus: done\n---\n");
    }

    #[test]
    fn log_goes_after_last_entry() {
        let t = append_log(DOC, "- 2026-12-03 10:00 [ceo] Đổi ưu tiên");
        assert!(t.contains("[pm] Tạo task\n- 2026-12-03 10:00 [ceo] Đổi ưu tiên\n\n## Ghi chú"), "{t}");
        let t = append_log("---\nid: X\n---\n## Mô tả\nabc\n", "- l");
        assert_eq!(t, "---\nid: X\n---\n## Mô tả\nabc\n\n## Log\n- l\n");
    }

    #[test]
    fn yaml_quoting_roundtrips() {
        for s in ["Viết trang giới thiệu", "Hạn: thứ 6", "#1 ưu tiên", "\"trích\"", "yes", "123", "- gạch", "", " cách "] {
            let doc = format!("---\nt: {}\n---\n", yaml_str(s));
            let d = frontmatter::parse(&doc).unwrap();
            assert_eq!(d.fields["t"].as_str(), Some(s), "{doc}");
        }
        assert_eq!(yaml_str("Viết trang"), "Viết trang");
    }
}
