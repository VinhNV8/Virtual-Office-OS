//! G15 bước B: luật máy chạy trước Reviewer (spec `specs/G15-tu-cai-thien.md` mục 4, DEC-0053).
//!
//! Luật nằm ở [`FILE`] (CEO sửa, agent không ghi được: [`crate::guard::NEVER`]). Khi lần `/work` kết thúc ổn và task đã
//! sang `review`, Runner chạy các luật khớp vai trò và phòng của task. Trượt thì trả lại thẳng người làm như test đỏ B6
//! (không tốn lượt Reviewer). Rust làm hết, 0 token.
//!
//! 3 loại luật:
//! - `co_file`: file `duong_dan` (tính từ thư mục dự án, `{task}` / `{project}` thay bằng mã thật) có và khác rỗng.
//! - `co_tieu_de`: file khai `- <file>: ## A, ## B` trong `## Output` của task có đủ các dòng tiêu đề đó.
//! - `so_tu`: file khai `- <file>: 300–600 từ` có số từ trong khoảng (tách theo khoảng trắng, như `wc -w`).
//!
//! Một dòng Output khai được cả 2, cách nhau bằng `;`: `- outputs/T-0001/bai.md: 300–600 từ; ## Mở đầu, ## Kết`.
//! Task không khai thì `co_tieu_de` và `so_tu` bỏ qua, không tính là trượt.

use crate::model::Task;
use serde::Deserialize;
use std::path::Path;

/// File luật, tính từ office/.
pub const FILE: &str = "agents/kiem-tra.toml";

/// Đầu mọi dòng Log của bước này (`[system] Kiểm tra máy: …`).
pub const LOG: &str = "Kiểm tra máy";
/// Dòng Log khi trượt và trả lại người làm.
pub const RETURN_LOG: &str = "Kiểm tra máy: trả lại";
/// Dòng Log khi trượt lần cuối và chặn task.
pub const BLOCK_LOG: &str = "Kiểm tra máy: chặn task";

pub const KINDS: [&str; 3] = ["co_file", "co_tieu_de", "so_tu"];

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub ma: String,
    /// Bài học sinh ra luật (vd `LES-0007`)
    #[serde(default)]
    pub tu: String,
    /// Rỗng = mọi vai trò
    #[serde(default)]
    pub vai_tro: Vec<String>,
    /// Rỗng = mọi phòng
    #[serde(default)]
    pub phong: Vec<String>,
    #[serde(default)]
    pub loai: String,
    #[serde(default)]
    pub duong_dan: String,
    #[serde(default)]
    pub thong_bao: String,
}

#[derive(Debug, Default, Deserialize)]
struct RulesFile {
    #[serde(default)]
    luat: Vec<Rule>,
}

/// Luật đọc được và các lỗi (luật lỗi bị bỏ, không chặn task; `vo validate` báo lỗi).
#[derive(Debug, Default)]
pub struct Loaded {
    pub rules: Vec<Rule>,
    pub problems: Vec<String>,
}

/// Đọc [`FILE`]. Không có file = không có luật, không lỗi.
pub fn load(root: &Path) -> Loaded {
    let Ok(text) = std::fs::read_to_string(root.join(FILE)) else { return Loaded::default() };
    parse_text(&text)
}

/// G16 Đợt 3: lỗi của nội dung mới cho [`FILE`] trước khi CEO lưu trên web. Ngoài lỗi của [`load`] (luật lỗi bị bỏ qua
/// lặng lẽ), báo cả `vai_tro` / `phong` không có trong vo.toml (luật sẽ không bao giờ áp). Rỗng = ghi được.
pub fn check_text(text: &str, cfg: &crate::config::Config) -> Vec<String> {
    let l = parse_text(text);
    let mut v = l.problems;
    for r in &l.rules {
        let roles: Vec<&str> = r.vai_tro.iter().filter(|x| !cfg.agents.contains_key(*x)).map(String::as_str).collect();
        if !roles.is_empty() {
            v.push(format!("{}: `vai_tro` có {} không có trong vo.toml", r.ma, roles.join(", ")));
        }
        let depts: Vec<&str> = r.phong.iter().filter(|x| !cfg.depts.contains_key(*x)).map(String::as_str).collect();
        if !depts.is_empty() {
            v.push(format!("{}: `phong` có {} không có trong vo.toml", r.ma, depts.join(", ")));
        }
    }
    v
}

fn parse_text(text: &str) -> Loaded {
    let parsed: RulesFile = match toml::from_str(text) {
        Ok(p) => p,
        Err(e) => return Loaded { rules: vec![], problems: vec![format!("không đọc được TOML: {}", e.to_string().trim())] },
    };
    let mut out = Loaded::default();
    let mut seen: Vec<String> = vec![];
    for (i, r) in parsed.luat.into_iter().enumerate() {
        let name = if r.ma.is_empty() { format!("luật thứ {}", i + 1) } else { r.ma.clone() };
        let bad = if r.ma.is_empty() {
            Some("thiếu `ma`".to_string())
        } else if !valid_code(&r.ma) {
            Some(format!("`ma = \"{}\"` sai dạng, cần `K-001`", r.ma))
        } else if seen.contains(&r.ma) {
            Some(format!("trùng mã `{}`", r.ma))
        } else if !KINDS.contains(&r.loai.as_str()) {
            Some(format!("`loai = \"{}\"` lạ, chỉ nhận {}", r.loai, KINDS.join(", ")))
        } else if r.loai == "co_file" && r.duong_dan.trim().is_empty() {
            Some("`co_file` cần `duong_dan`".to_string())
        } else {
            None
        };
        seen.push(r.ma.clone());
        match bad {
            Some(b) => out.problems.push(format!("{name}: {b}, bỏ qua luật này")),
            None => out.rules.push(r),
        }
    }
    out
}

fn valid_code(s: &str) -> bool {
    s.strip_prefix("K-").is_some_and(|n| n.len() == 3 && n.chars().all(|c| c.is_ascii_digit()))
}

/// Luật áp cho task này (theo `vai_tro`, `phong`).
pub fn applies(r: &Rule, t: &Task) -> bool {
    (r.vai_tro.is_empty() || r.vai_tro.contains(&t.owner)) && (r.phong.is_empty() || r.phong.contains(&t.dept))
}

/// Khai báo của 1 dòng `## Output`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decl {
    pub path: String,
    pub headings: Vec<String>,
    pub words: Option<(usize, usize)>,
}

/// Đọc khai báo trong mục `## Output` của file task (văn bản đầy đủ).
pub fn decls(task_text: &str) -> Vec<Decl> {
    let mut v = vec![];
    let mut on = false;
    for l in task_text.lines() {
        let l = l.trim_end();
        if let Some(h) = l.strip_prefix("## ") {
            on = h.trim() == "Output";
            continue;
        }
        let Some(item) = l.trim_start().strip_prefix("- ").filter(|_| on) else { continue };
        let item = item.replace('`', "");
        let Some((left, right)) = item.split_once(": ") else { continue };
        let Some(path) = left.split_whitespace().next() else { continue };
        let mut d = Decl { path: path.to_string(), ..Default::default() };
        for part in right.split(';').map(str::trim) {
            if part.starts_with("## ") {
                d.headings.extend(part.split(',').map(str::trim).filter(|h| h.starts_with("## ")).map(String::from));
            } else if let Some(w) = word_range(part) {
                d.words = Some(w);
            }
        }
        if !d.headings.is_empty() || d.words.is_some() {
            v.push(d);
        }
    }
    v
}

/// `300–600 từ` (gạch ngang `–` hoặc `-`) → (300, 600).
fn word_range(s: &str) -> Option<(usize, usize)> {
    let s = s.strip_suffix("từ")?.trim();
    let (a, b) = s.split_once(['–', '-'])?;
    let (a, b) = (a.trim().replace('.', "").parse().ok()?, b.trim().replace('.', "").parse().ok()?);
    (a <= b).then_some((a, b))
}

/// Đường dẫn khai trong task (`projects/...` hoặc `outputs/...` tính từ thư mục dự án) → đường dẫn từ office/.
fn resolve(task_path: &str, p: &str) -> String {
    let p = p.replace('\\', "/");
    let p = p.trim_start_matches("./");
    if p.starts_with("projects/") {
        return p.to_string();
    }
    match task_path.rsplit_once("/tasks/") {
        Some((pdir, _)) => format!("{pdir}/{p}"),
        None => p.to_string(),
    }
}

/// 1 luật trượt.
#[derive(Debug, Clone, PartialEq)]
pub struct Fail {
    pub ma: String,
    pub msg: String,
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.ma, self.msg)
    }
}

/// Chạy các luật áp cho task. Trả (số luật đã áp, các luật trượt).
pub fn check(root: &Path, t: &Task, rules: &[Rule]) -> (usize, Vec<Fail>) {
    let text = std::fs::read_to_string(root.join(&t.path)).unwrap_or_default();
    let ds = decls(&text);
    let mut n = 0;
    let mut fails = vec![];
    for r in rules.iter().filter(|r| applies(r, t)) {
        let note = if r.thong_bao.trim().is_empty() { String::new() } else { format!("{}: ", r.thong_bao.trim()) };
        let fail = |msg: String| Fail { ma: r.ma.clone(), msg: format!("{note}{msg}") };
        match r.loai.as_str() {
            "co_file" => {
                n += 1;
                let rel = resolve(&t.path, &r.duong_dan.replace("{task}", &t.id).replace("{project}", &t.project));
                let ok = std::fs::metadata(root.join(&rel)).is_ok_and(|m| m.is_file() && m.len() > 0);
                if !ok {
                    fails.push(fail(format!("không có `{rel}` (hoặc file rỗng)")));
                }
            }
            "co_tieu_de" => {
                for d in ds.iter().filter(|d| !d.headings.is_empty()) {
                    n += 1;
                    let rel = resolve(&t.path, &d.path);
                    let Ok(body) = std::fs::read_to_string(root.join(&rel)) else {
                        fails.push(fail(format!("không có `{rel}`")));
                        continue;
                    };
                    let have: Vec<&str> = body.lines().map(str::trim).collect();
                    let miss: Vec<&str> = d.headings.iter().map(String::as_str).filter(|h| !have.contains(h)).collect();
                    if !miss.is_empty() {
                        fails.push(fail(format!("`{rel}` thiếu {}", miss.iter().map(|h| format!("\"{h}\"")).collect::<Vec<_>>().join(", "))));
                    }
                }
            }
            "so_tu" => {
                for d in ds.iter() {
                    let Some((lo, hi)) = d.words else { continue };
                    n += 1;
                    let rel = resolve(&t.path, &d.path);
                    let Ok(body) = std::fs::read_to_string(root.join(&rel)) else {
                        fails.push(fail(format!("không có `{rel}`")));
                        continue;
                    };
                    let w = body.split_whitespace().count();
                    if w < lo || w > hi {
                        fails.push(fail(format!("`{rel}` có {w} từ (đếm như `wc -w`), cần {lo}–{hi}")));
                    }
                }
            }
            _ => {}
        }
    }
    (n, fails)
}

/// Phần hồ sơ cho lần `/work`: các luật áp cho task (để làm đúng từ đầu) và lần trượt trước nếu có.
pub fn profile_part(root: &Path, t: &Task) -> Option<String> {
    let rules: Vec<Rule> = load(root).rules.into_iter().filter(|r| applies(r, t)).collect();
    let last = t.log.iter().rev().find(|e| e.actor == "system" && e.message.starts_with(LOG));
    let red = last.filter(|e| e.message.starts_with(RETURN_LOG) || e.message.starts_with(BLOCK_LOG));
    if rules.is_empty() && red.is_none() {
        return None;
    }
    let mut s = String::from("## Kiểm tra máy\n\nKhi bạn chuyển task sang `review`, hệ thống tự kiểm các luật dưới đây trước Reviewer. Trượt thì task bị trả lại cho bạn ngay, tính 1 lần trả lại.\n");
    for r in &rules {
        let what = match r.loai.as_str() {
            "co_file" => format!("có file `{}` (tính từ thư mục dự án), khác rỗng", r.duong_dan.replace("{task}", &t.id).replace("{project}", &t.project)),
            "co_tieu_de" => "mỗi file khai `- <file>: ## A, ## B` ở mục Output có đủ các dòng tiêu đề đó".into(),
            "so_tu" => "mỗi file khai `- <file>: 300–600 từ` ở mục Output có số từ trong khoảng (đếm như `wc -w`, cả file)".into(),
            _ => continue,
        };
        let note = if r.thong_bao.is_empty() { String::new() } else { format!(" ({})", r.thong_bao) };
        s += &format!("\n- {}: {what}{note}", r.ma);
    }
    if let Some(e) = red {
        s += &format!("\n\n### Kiểm tra máy trượt ở lần trước\n\n{}\n\nSửa đúng các điểm này trước khi chuyển `review`.", e.message);
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_decls() {
        let t = "## Mô tả\n- a: ## X\n\n## Output\n- `projects/P-1-x/outputs/T-1/bai.md`: 300–600 từ; ## Mở đầu, ## Kết\n- outputs/T-1/b.md: 1.000-2.000 từ\n- outputs/T-1/c.md\n- outputs/T-1/d.md: tóm tắt lấy từ charter\n\n## Log\n- x: ## Y\n";
        let d = decls(t);
        assert_eq!(d.len(), 2, "{d:?}");
        assert_eq!(d[0], Decl { path: "projects/P-1-x/outputs/T-1/bai.md".into(), headings: vec!["## Mở đầu".into(), "## Kết".into()], words: Some((300, 600)) });
        assert_eq!(d[1].words, Some((1000, 2000)));
    }

    #[test]
    fn codes_and_ranges() {
        assert!(valid_code("K-001") && !valid_code("K-1") && !valid_code("L-001"));
        assert_eq!(word_range("300 – 600 từ"), Some((300, 600)));
        assert_eq!(word_range("600–300 từ"), None);
        assert_eq!(word_range("tóm tắt lấy từ"), None);
    }

    #[test]
    fn resolve_paths() {
        let tp = "projects/P-012-x/tasks/T-0028.md";
        assert_eq!(resolve(tp, "outputs/T-0028/README.md"), "projects/P-012-x/outputs/T-0028/README.md");
        assert_eq!(resolve(tp, "projects/P-012-x/outputs/a.md"), "projects/P-012-x/outputs/a.md");
    }
}
