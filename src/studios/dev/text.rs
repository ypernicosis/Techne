//! The text side of the dev studio: buffers, the file tree, a small real
//! tokenizer for `rs`, `gd`, `json`, `toml` and `md`, the modification gutter
//! and the search index. Nothing here draws; the studio does.

use crate::theme::Palette;
use eframe::egui::{self, Color32, FontId};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    Plain,
    Rust,
    Gd,
    Json,
    Toml,
    Markdown,
}

impl Lang {
    pub fn from_path(path: &str) -> Lang {
        match path
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default()
            .as_str()
        {
            "rs" => Lang::Rust,
            "gd" => Lang::Gd,
            "json" => Lang::Json,
            "toml" => Lang::Toml,
            "md" | "markdown" => Lang::Markdown,
            _ => Lang::Plain,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::Plain => "texto",
            Lang::Rust => "rust",
            Lang::Gd => "gdscript",
            Lang::Json => "json",
            Lang::Toml => "toml",
            Lang::Markdown => "markdown",
        }
    }
}

/// One open file in the code workspace.
#[derive(Clone, Debug)]
pub struct Buffer {
    pub rel: String,
    pub text: String,
    pub saved: String,
}

impl Buffer {
    pub fn new(rel: &str, text: String) -> Buffer {
        Buffer {
            rel: rel.into(),
            saved: text.clone(),
            text,
        }
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.text.clone();
    }
}

/// A row of the file tree, already ordered and indented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub dir: bool,
    pub open: bool,
}

/// The visible rows of a flat list of relative paths, respecting the folders
/// the user opened. Directories come before files, both alphabetical.
pub fn tree_rows(files: &[String], expanded: &BTreeSet<String>) -> Vec<TreeRow> {
    fn join(prefix: &str, name: &str) -> String {
        if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        }
    }
    fn children(prefix: &str, files: &[String]) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = Vec::new();
        for f in files {
            let rest = if prefix.is_empty() {
                Some(f.as_str())
            } else {
                f.strip_prefix(prefix).and_then(|r| r.strip_prefix('/'))
            };
            let Some(rest) = rest else { continue };
            if rest.is_empty() {
                continue;
            }
            let (name, dir) = match rest.split_once('/') {
                Some((name, _)) => (name, true),
                None => (rest, false),
            };
            let entry = (name.to_string(), dir);
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }
    fn walk(
        prefix: &str,
        depth: usize,
        files: &[String],
        expanded: &BTreeSet<String>,
        out: &mut Vec<TreeRow>,
    ) {
        for (name, dir) in children(prefix, files) {
            let path = join(prefix, &name);
            let open = dir && expanded.contains(&path);
            out.push(TreeRow {
                path: path.clone(),
                name,
                depth,
                dir,
                open,
            });
            if open {
                walk(&path, depth + 1, files, expanded, out);
            }
        }
    }
    let mut out = Vec::new();
    walk("", 0, files, expanded, &mut out);
    out
}

/// Which lines differ from the saved copy: the modification gutter.
pub fn changed_lines(text: &str, saved: &str) -> Vec<bool> {
    let now: Vec<&str> = text.split('\n').collect();
    let was: Vec<&str> = saved.split('\n').collect();
    (0..now.len()).map(|i| now.get(i) != was.get(i)).collect()
}

/// Case-insensitive matches as char offsets (`start..end`).
pub fn find_all(text: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = query.to_lowercase().chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: Vec<char> = text.chars().collect();
    let lower: Vec<char> = hay
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + needle.len() <= lower.len() {
        if lower[i..i + needle.len()] == needle[..] {
            out.push((i, i + needle.len()));
            i += needle.len().max(1);
        } else {
            i += 1;
        }
    }
    out
}

const RUST: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];
const GD: &[&str] = &[
    "and",
    "as",
    "await",
    "break",
    "class_name",
    "const",
    "continue",
    "elif",
    "else",
    "extends",
    "false",
    "for",
    "func",
    "if",
    "in",
    "is",
    "match",
    "not",
    "null",
    "or",
    "pass",
    "preload",
    "return",
    "self",
    "signal",
    "static",
    "true",
    "var",
    "while",
];

fn keyword(lang: Lang, word: &str) -> bool {
    match lang {
        Lang::Rust => RUST.contains(&word),
        Lang::Gd => GD.contains(&word),
        Lang::Json => matches!(word, "true" | "false" | "null"),
        Lang::Toml => matches!(word, "true" | "false"),
        _ => false,
    }
}

struct Tones {
    keyword: Color32,
    string: Color32,
    comment: Color32,
    number: Color32,
    ty: Color32,
    text: Color32,
    accent: Color32,
}

fn tones(p: Palette) -> Tones {
    if p.dark {
        Tones {
            keyword: p.accent_strong,
            string: Color32::from_rgb(0x9d, 0xc4, 0xae),
            comment: p.faint,
            number: Color32::from_rgb(0xd6, 0xb2, 0x55),
            ty: Color32::from_rgb(0xa9, 0xb8, 0xd0),
            text: p.text,
            accent: p.accent,
        }
    } else {
        Tones {
            keyword: p.accent_strong,
            string: Color32::from_rgb(0x3f, 0x6b, 0x55),
            comment: p.faint,
            number: Color32::from_rgb(0x8a, 0x6a, 0x12),
            ty: Color32::from_rgb(0x52, 0x64, 0x80),
            text: p.text,
            accent: p.accent_strong,
        }
    }
}

/// A layout job with real colours: comments, strings, keywords, numbers and
/// type-like names are told apart. It is deliberately small — one pass, no
/// grammar, no tree-sitter — but it never paints the whole file one colour.
pub fn highlight(text: &str, lang: Lang, p: Palette) -> egui::text::LayoutJob {
    let t = tones(p);
    let font = FontId::monospace(12.0);
    let mut job = egui::text::LayoutJob::default();
    let push = |job: &mut egui::text::LayoutJob, s: &str, color: Color32| {
        if s.is_empty() {
            return;
        }
        job.append(
            s,
            0.0,
            egui::text::TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    };
    let mut block_comment = false;
    let mut fence = false;
    for (li, line) in text.split('\n').enumerate() {
        if li > 0 {
            push(&mut job, "\n", t.text);
        }
        if lang == Lang::Markdown {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                fence = !fence;
                push(&mut job, line, t.accent);
                continue;
            }
            if fence {
                push(&mut job, line, t.string);
                continue;
            }
            if trimmed.starts_with('#') {
                push(&mut job, line, t.keyword);
                continue;
            }
            let mut i = 0;
            let bytes = line.as_bytes();
            while i < line.len() {
                if bytes[i] == b'`' {
                    if let Some(end) = line[i + 1..].find('`') {
                        let stop = i + 1 + end + 1;
                        push(&mut job, &line[i..stop], t.accent);
                        i = stop;
                        continue;
                    }
                }
                let next = line[i..]
                    .char_indices()
                    .nth(1)
                    .map(|(j, _)| i + j)
                    .unwrap_or(line.len());
                push(&mut job, &line[i..next], t.text);
                i = next;
            }
            continue;
        }
        let mut i = 0;
        let bytes = line.as_bytes();
        while i < line.len() {
            if block_comment {
                let end = line[i..].find("*/").map(|e| i + e + 2);
                let stop = end.unwrap_or(line.len());
                push(&mut job, &line[i..stop], t.comment);
                i = stop;
                if end.is_some() {
                    block_comment = false;
                }
                continue;
            }
            let b = bytes[i];
            if b == b'/' && bytes.get(i + 1) == Some(&b'/')
                || (b == b'#' && matches!(lang, Lang::Gd | Lang::Toml))
            {
                push(&mut job, &line[i..], t.comment);
                break;
            }
            if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
                if let Some(end) = line[i + 2..].find("*/") {
                    let stop = i + 2 + end + 2;
                    push(&mut job, &line[i..stop], t.comment);
                    i = stop;
                } else {
                    push(&mut job, &line[i..], t.comment);
                    block_comment = true;
                    break;
                }
                continue;
            }
            if b == b'"' || b == b'\'' || b == b'`' {
                let quote = b;
                let mut j = i + 1;
                let mut escaped = false;
                while j < line.len() {
                    let c = bytes[j];
                    if escaped {
                        escaped = false;
                    } else if c == b'\\' {
                        escaped = true;
                    } else if c == quote {
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                push(&mut job, &line[i..j], t.string);
                i = j;
                continue;
            }
            if b.is_ascii_digit() {
                let mut j = i + 1;
                while j < line.len()
                    && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_')
                {
                    j += 1;
                }
                push(&mut job, &line[i..j], t.number);
                i = j;
                continue;
            }
            if b.is_ascii_alphabetic() || b == b'_' {
                let mut j = i + 1;
                while j < line.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                let word = &line[i..j];
                let color = if keyword(lang, word) {
                    t.keyword
                } else if matches!(lang, Lang::Toml) && line[j..].trim_start().starts_with('=') {
                    t.ty
                } else if word.chars().next().is_some_and(|c| c.is_uppercase()) {
                    t.ty
                } else {
                    t.text
                };
                push(&mut job, word, color);
                i = j;
                continue;
            }
            let start = i;
            i += line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            while i < line.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric()
                    || c == b'_'
                    || c == b'"'
                    || c == b'\''
                    || c == b'`'
                    || c == b'/'
                    || c == b'#'
                {
                    break;
                }
                i += line[i..]
                    .chars()
                    .next()
                    .map(|ch| ch.len_utf8())
                    .unwrap_or(1);
            }
            push(&mut job, &line[start..i], t.text);
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    fn palette() -> Palette {
        Palette {
            bg: Color32::WHITE,
            bg_secondary: Color32::from_gray(245),
            bg_hover: Color32::from_gray(235),
            bg_active: Color32::from_gray(225),
            border: Color32::from_gray(220),
            border_strong: Color32::from_gray(200),
            text: Color32::from_rgb(30, 30, 30),
            muted: Color32::from_gray(100),
            faint: Color32::from_gray(150),
            accent: Color32::from_rgb(0x40, 0x80, 0xc0),
            accent_strong: Color32::from_rgb(0x20, 0x50, 0x90),
            accent_soft: Color32::from_rgb(0xe0, 0xec, 0xf8),
            on_accent: Color32::WHITE,
            code_bg: Color32::from_gray(250),
            highlight: Color32::from_rgb(0xff, 0xf0, 0x90),
            error: Color32::RED,
            dark: false,
            wallpaper: false,
            paper: 1.0,
            paper_tint: Color32::WHITE,
            islands: false,
            column: false,
        }
    }

    #[test]
    fn a_arvore_mostra_e_esconde_pastas() {
        let files = vec![
            "src/main.rs".to_string(),
            "src/studios/dev.rs".to_string(),
            "README.md".to_string(),
        ];
        let mut open = BTreeSet::new();
        let rows = tree_rows(&files, &open);
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec!["src", "README.md"]
        );
        open.insert("src".into());
        let rows = tree_rows(&files, &open);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["src", "studios", "main.rs", "README.md"]);
        open.insert("src/studios".into());
        let rows = tree_rows(&files, &open);
        assert!(rows.iter().any(|r| r.path == "src/studios/dev.rs"));
        assert!(rows.iter().find(|r| r.name == "src").unwrap().open);
    }

    #[test]
    fn a_busca_devolve_offsets_em_chars() {
        let text = "fn main() {\n  let nome = \"main\";\n}\n";
        let m = find_all(text, "main");
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], (3, 7));
        assert_eq!(find_all(text, "MAIN").len(), 2);
        assert!(find_all(text, "").is_empty());
    }

    #[test]
    fn o_gutter_marca_as_linhas_que_mudaram() {
        let saved = "a\nb\nc";
        let now = "a\nB\nc\nd";
        assert_eq!(changed_lines(now, saved), vec![false, true, false, true]);
        assert!(changed_lines(saved, saved).iter().all(|c| !c));
    }

    #[test]
    fn o_highlight_separa_comentario_string_e_palavra() {
        let src = "// nota\nfn main() {\n    let nome = \"techne\";\n}\n";
        let job = highlight(src, Lang::Rust, palette());
        let colors: Vec<Color32> = job.sections.iter().map(|s| s.format.color).collect();
        let distinct = colors.iter().fold(Vec::new(), |mut acc: Vec<Color32>, c| {
            if !acc.contains(c) {
                acc.push(*c);
            }
            acc
        });
        assert!(
            distinct.len() >= 3,
            "comentário, palavra-chave e string: {distinct:?}"
        );
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == palette().faint));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == palette().accent_strong));
    }

    #[test]
    fn o_lang_vem_da_extensao() {
        assert_eq!(Lang::from_path("src/main.rs"), Lang::Rust);
        assert_eq!(Lang::from_path("player.gd"), Lang::Gd);
        assert_eq!(Lang::from_path("dados.JSON"), Lang::Json);
        assert_eq!(Lang::from_path("Cargo.toml"), Lang::Toml);
        assert_eq!(Lang::from_path("nota.md"), Lang::Markdown);
        assert_eq!(Lang::from_path("sem_extensao"), Lang::Plain);
    }
}
