//! Rules for the folder paths inside `openmw.cfg`, used by portable instances
//! (docs/PLAN.md §4.6). Text only: nothing here touches the disk.
//!
//! OpenMW resolves a relative path against the folder of the `openmw.cfg` that
//! contains it.

/// Options whose value is a folder.
const PATH_KEYS: [&str; 5] = ["data", "data-local", "user-data", "config", "resources"];
/// Options whose value is a file that must be in one of the data folders.
const FILE_KEYS: [&str; 3] = ["content", "groundcover", "fallback-archive"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    Windows,
    Unix,
}

impl PathStyle {
    pub fn current() -> PathStyle {
        if cfg!(windows) {
            PathStyle::Windows
        } else {
            PathStyle::Unix
        }
    }
}

/// A full path split into parts, with `.` and `..` worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsPath {
    style: PathStyle,
    prefix: String,
    parts: Vec<String>,
}

impl AbsPath {
    pub fn parse(s: &str, style: PathStyle) -> Option<AbsPath> {
        let (prefix, rest) = match style {
            PathStyle::Unix => (String::new(), s.strip_prefix('/')?.to_string()),
            PathStyle::Windows => {
                let s = s.replace('/', "\\");
                let s = match s.strip_prefix(r"\\?\") {
                    Some(r) => match r.strip_prefix(r"UNC\") {
                        Some(unc) => format!(r"\\{unc}"),
                        None => r.to_string(),
                    },
                    None => s,
                };
                if let Some(unc) = s.strip_prefix(r"\\") {
                    (r"\\".to_string(), unc.to_string())
                } else {
                    let b = s.as_bytes();
                    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
                        return None;
                    }
                    (s[..2].to_ascii_uppercase(), s[3..].to_string())
                }
            }
        };
        let mut p = AbsPath { style, prefix, parts: vec![] };
        p.push(&rest);
        Some(p)
    }

    fn push(&mut self, rel: &str) {
        let windows = self.style == PathStyle::Windows;
        for part in rel.split(|c| c == '/' || (windows && c == '\\')) {
            match part {
                "" | "." => {}
                ".." => {
                    self.parts.pop();
                }
                p => self.parts.push(p.to_string()),
            }
        }
    }

    pub fn join(&self, rel: &str) -> AbsPath {
        let mut p = self.clone();
        p.push(rel);
        p
    }

    fn same(&self, a: &str, b: &str) -> bool {
        match self.style {
            PathStyle::Windows => a.to_lowercase() == b.to_lowercase(),
            PathStyle::Unix => a == b,
        }
    }

    fn shared_parts(&self, other: &AbsPath) -> usize {
        self.parts.iter().zip(&other.parts).take_while(|(a, b)| self.same(a, b)).count()
    }

    /// True if this is `root` or a folder inside it.
    pub fn is_inside(&self, root: &AbsPath) -> bool {
        self.same(&self.prefix, &root.prefix) && self.shared_parts(root) == root.parts.len()
    }

    /// Path from the folder `from` to this one, using `/`.
    fn relative_to(&self, from: &AbsPath) -> String {
        let shared = self.shared_parts(from);
        let mut out: Vec<&str> = vec![".."; from.parts.len() - shared];
        out.extend(self.parts[shared..].iter().map(String::as_str));
        if out.is_empty() {
            ".".into()
        } else {
            out.join("/")
        }
    }
}

/// One `key=value` line.
struct Entry<'a> {
    key: &'a str,
    value: String,
    quoted: bool,
}

fn parse_line(line: &str) -> Option<Entry<'_>> {
    let t = line.trim();
    if t.starts_with('#') {
        return None;
    }
    let (key, raw) = t.split_once('=')?;
    let (key, raw) = (key.trim(), raw.trim());
    let Some(inner) = raw.strip_prefix('"') else {
        return Some(Entry { key, value: raw.to_string(), quoted: false });
    };
    // Inside quotes, `&` escapes the next character.
    let mut value = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '&' => value.extend(chars.next()),
            c => value.push(c),
        }
    }
    Some(Entry { key, value, quoted: true })
}

fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('&', "&&").replace('"', "&\""))
}

/// Turn full paths inside `root` into relative ones. Everything else,
/// including comments and line endings, is kept. Returns the new text and how
/// many lines changed.
pub fn make_relative(text: &str, cfg_dir: &AbsPath, root: &AbsPath) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut changed = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let new = parse_line(body).filter(|e| PATH_KEYS.contains(&e.key)).and_then(|e| {
            let target = AbsPath::parse(&e.value, root.style)?;
            if !target.is_inside(root) || !cfg_dir.is_inside(root) {
                return None;
            }
            let rel = target.relative_to(cfg_dir);
            Some(format!("{}={}", e.key, if e.quoted { quote(&rel) } else { rel }))
        });
        match new {
            Some(n) => {
                out.push_str(&n);
                out.push_str(&line[body.len()..]);
                changed += 1;
            }
            None => out.push_str(line),
        }
    }
    (out, changed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeakKind {
    /// A full path: breaks when the folder moves.
    Absolute,
    /// A relative path that leads out of the instance.
    Outside,
    /// `?userconfig?` and similar: depends on the computer.
    Token,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    /// Line number, starting at 1.
    pub line: usize,
    pub key: String,
    pub value: String,
    pub kind: LeakKind,
}

/// What one `openmw.cfg` refers to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CfgScan {
    pub leaks: Vec<Leak>,
    /// (key, value) of each folder that stays inside the instance.
    pub folders: Vec<(String, String)>,
    /// (key, file name) of each content file, groundcover file and archive.
    pub files: Vec<(String, String)>,
}

pub fn scan(text: &str, cfg_dir: &AbsPath, root: &AbsPath) -> CfgScan {
    let mut out = CfgScan::default();
    for (i, line) in text.lines().enumerate() {
        let Some(e) = parse_line(line) else { continue };
        if FILE_KEYS.contains(&e.key) {
            out.files.push((e.key.to_string(), e.value));
        } else if PATH_KEYS.contains(&e.key) {
            let v = e.value.as_str();
            let windows = root.style == PathStyle::Windows;
            let rooted = v.starts_with('/')
                || (windows && (v.starts_with('\\') || v.as_bytes().get(1) == Some(&b':')));
            let kind = if v.starts_with('?') {
                Some(LeakKind::Token)
            } else if rooted {
                Some(LeakKind::Absolute)
            } else if !cfg_dir.join(v).is_inside(root) {
                Some(LeakKind::Outside)
            } else {
                None
            };
            match kind {
                Some(kind) => {
                    out.leaks.push(Leak { line: i + 1, key: e.key.to_string(), value: e.value, kind })
                }
                None => out.folders.push((e.key.to_string(), e.value)),
            }
        }
    }
    out
}

/// Every (key, value) line, with quotes removed.
pub fn entries(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(parse_line).map(|e| (e.key.to_string(), e.value)).collect()
}

/// Turn these `key=value` lines into comments. Returns the new text and how
/// many lines changed.
pub fn comment_out(text: &str, lines: &[String]) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut changed = 0;
    for line in text.split_inclusive('\n') {
        if parse_line(line).is_some_and(|e| lines.contains(&format!("{}={}", e.key, e.value))) {
            out.push('#');
            changed += 1;
        }
        out.push_str(line);
    }
    (out, changed)
}

/// Longest path Windows programs can usually open.
pub const WINDOWS_MAX_PATH: usize = 259;

/// Would a file `longest_rel` characters below `root` be too long for Windows?
pub fn path_too_long(root: &str, longest_rel: usize) -> bool {
    root.trim_end_matches(['/', '\\']).encode_utf16().count() + 1 + longest_rel > WINDOWS_MAX_PATH
}
