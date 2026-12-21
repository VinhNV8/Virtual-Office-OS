//! Tách YAML frontmatter khỏi thân Markdown.
//! Chịu được BOM, CRLF của Windows và tiếng Việt UTF-8.

use serde_json::{Map, Value};

/// Một file Markdown đã tách frontmatter.
#[derive(Debug, Clone)]
pub struct Doc {
    /// Các trường trong frontmatter.
    pub fields: Map<String, Value>,
    /// Dòng (đánh số từ 1) của từng khoá trong frontmatter, để báo lỗi đúng dòng.
    pub key_lines: Vec<(String, usize)>,
    /// Thân bài (sau dòng `---` thứ hai), đã chuẩn hoá xuống dòng về `\n`.
    pub body: String,
    /// Dòng đầu tiên của thân bài trong file gốc.
    pub body_line: usize,
}

impl Doc {
    /// Dòng của khoá `key`, hoặc 1 nếu không có.
    pub fn line_of(&self, key: &str) -> usize {
        self.key_lines
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, l)| *l)
            .unwrap_or(1)
    }
}

/// Lỗi kèm số dòng.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

/// Bỏ BOM, đổi CRLF/CR về LF.
pub fn normalize(text: &str) -> String {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    t.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn parse(text: &str) -> Result<Doc, ParseError> {
    let text = normalize(text);
    let lines: Vec<&str> = text.split('\n').collect();

    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return Err(ParseError {
            line: 1,
            message: "thiếu frontmatter: dòng đầu tiên phải là `---`".into(),
        });
    }
    let close = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim_end() == "---")
        .map(|(i, _)| i)
        .ok_or(ParseError {
            line: 1,
            message: "frontmatter không có dòng `---` đóng".into(),
        })?;

    let yaml = lines[1..close].join("\n");
    let key_lines = lines[1..close]
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.starts_with([' ', '\t', '#', '-']))
        .filter_map(|(i, l)| l.split_once(':').map(|(k, _)| (k.trim().to_string(), i + 2)))
        .collect();

    let fields: Map<String, Value> = if yaml.trim().is_empty() {
        Map::new()
    } else {
        serde_saphyr::from_str(&yaml).map_err(|e| ParseError {
            line: 2,
            message: format!("YAML lỗi: {}", first_line(&e.to_string())),
        })?
    };

    let body = if close + 1 < lines.len() {
        lines[close + 1..].join("\n")
    } else {
        String::new()
    };

    Ok(Doc {
        fields,
        key_lines,
        body,
        body_line: close + 2,
    })
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_bom_vietnamese() {
        let text = "\u{feff}---\r\nid: T-0001\r\ntitle: Viết trang giới thiệu\r\ndepends_on: []\r\n---\r\n## Mô tả\r\nNội dung\r\n";
        let d = parse(text).unwrap();
        assert_eq!(d.fields["id"], "T-0001");
        assert_eq!(d.fields["title"], "Viết trang giới thiệu");
        assert_eq!(d.line_of("title"), 3);
        assert_eq!(d.body_line, 6);
        assert!(d.body.starts_with("## Mô tả\nNội dung"));
        assert!(!d.body.contains('\r'));
    }

    #[test]
    fn missing_frontmatter() {
        assert_eq!(parse("# Tiêu đề\n").unwrap_err().line, 1);
        assert!(parse("---\nid: x\n").unwrap_err().message.contains("đóng"));
    }

    #[test]
    fn bad_yaml() {
        let e = parse("---\nid: [T-0001\n---\n").unwrap_err();
        assert!(e.message.starts_with("YAML lỗi"));
    }

    #[test]
    fn quoted_and_dates() {
        let d = parse("---\ngoal: \"Có 1 file: tiếng Việt\"\ncreated: 2026-12-03\ndeadline: \"\"\n---\n").unwrap();
        assert_eq!(d.fields["goal"], "Có 1 file: tiếng Việt");
        assert_eq!(d.fields["created"], "2026-12-03");
        assert_eq!(d.fields["deadline"], "");
    }
}
