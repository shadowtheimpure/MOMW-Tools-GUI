//! Text for a bug report: versions, the system, and how the last task went.
//! Personal details are taken out: the home folder, the user name, and
//! anything that looks like a key. Nothing is sent anywhere; the user copies
//! it and decides what to share.

pub struct Facts {
    pub app: String,
    pub os: String,
    pub pack: Option<String>,
    pub openmw: Option<String>,
    pub lists: Vec<String>,
    pub job: Option<String>,
    pub outcome: Option<String>,
    pub details: String,
    pub log: Vec<String>,
}

pub fn text(f: &Facts, home: Option<&str>, user: Option<&str>) -> String {
    let mut out = vec![
        format!("MOMW Tools GUI {}", f.app),
        format!("System: {}", f.os),
        format!("Tools Pack: {}", f.pack.as_deref().unwrap_or("not added")),
        format!("OpenMW: {}", f.openmw.as_deref().unwrap_or("not chosen")),
        format!("Mod lists: {}", if f.lists.is_empty() { "none".into() } else { f.lists.join("; ") }),
    ];
    if let Some(job) = &f.job {
        out.push(format!("Last task: {job}"));
    }
    if let Some(o) = &f.outcome {
        out.push(format!("Result: {o}"));
    }
    // The tools run with --verbose; the cause is usually near the end.
    let tail = |lines: Vec<&str>| lines[lines.len().saturating_sub(REPORT_LINES)..].join("\n");
    if !f.details.trim().is_empty() {
        out.push(format!("\nDetails:\n{}", tail(f.details.lines().collect())));
    }
    if !f.log.is_empty() {
        out.push(format!("\nMessages:\n{}", tail(f.log.iter().map(String::as_str).collect())));
    }
    hide(&out.join("\n"), home, user)
}

const REPORT_LINES: usize = 200;

/// Parts of a download link that belong to the user's account.
const LINK_SECRETS: [&str; 6] = ["user_id", "key", "md5", "expires", "token", "apikey"];

/// Take out the home folder, the user name and anything like a key.
pub fn hide(text: &str, home: Option<&str>, user: Option<&str>) -> String {
    let mut t = hide_link_parts(text);
    if let Some(h) = home.filter(|h| h.len() > 3) {
        t = t.replace(h, "~");
        // Windows paths are also written with forward slashes.
        t = t.replace(&h.replace('\\', "/"), "~");
    }
    if let Some(u) = user.filter(|u| u.len() > 2) {
        t = t.replace(u, "<user>");
    }
    let keyish = |w: &str| {
        w.len() >= 32
            && w.chars().all(|c| c.is_ascii_alphanumeric() || "+=_-/".contains(c))
            && w.chars().any(|c| c.is_ascii_digit())
            && w.chars().any(|c| c.is_ascii_alphabetic())
            && !w.contains("//")
    };
    t.split_inclusive(|c: char| c.is_whitespace() || "\"'(),;:".contains(c))
        .map(|piece| {
            let word = piece.trim_end_matches(|c: char| c.is_whitespace() || "\"'(),;:".contains(c));
            if keyish(word) {
                piece.replacen(word, "[hidden]", 1)
            } else {
                piece.to_string()
            }
        })
        .collect()
}

/// `?user_id=123&key=abc` becomes `?user_id=[hidden]&key=[hidden]`.
fn hide_link_parts(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['?', '&']) {
        out.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
        let name_end =
            rest.find('=').filter(|&e| rest[..e].chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        if let Some(e) = name_end.filter(|&e| LINK_SECRETS.iter().any(|s| s.eq_ignore_ascii_case(&rest[..e])))
        {
            let value_end = rest[e + 1..]
                .find(|c: char| c == '&' || c.is_whitespace() || "\"'<>)".contains(c))
                .map_or(rest.len(), |v| e + 1 + v);
            out.push_str(&rest[..=e]);
            out.push_str("[hidden]");
            rest = &rest[value_end..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_personal_details() {
        let f = Facts {
            app: "0.10.7".into(),
            os: "windows x86_64".into(),
            pack: Some("1.60".into()),
            openmw: None,
            lists: vec!["Starter (Portable, ready to play)".into()],
            job: Some("Install".into()),
            outcome: Some("1 mod failed.".into()),
            details: r"Couldn't write C:\Users\Jo Bloggs\Games\x.esp
key=abcDEF123ghiJKL456mnoPQR789stuVWX0yzABC12--abcdef1234567890ABCDEF=="
                .into(),
            log: vec![],
        };
        let t = text(&f, Some(r"C:\Users\Jo Bloggs"), Some("Jo Bloggs"));
        assert!(t.contains(r"~\Games\x.esp"), "{t}");
        assert!(!t.contains("Jo Bloggs") && !t.contains("abcDEF123"), "{t}");
        assert!(
            t.contains("[hidden]") && t.contains("MOMW Tools GUI 0.10.7") && t.contains("Tools Pack: 1.60")
        );
        // Ordinary words and versions stay.
        assert_eq!(
            hide("OpenMW 0.51.0 https://example.com/a/b", None, None),
            "OpenMW 0.51.0 https://example.com/a/b"
        );
        // Download links carry the account.
        assert_eq!(
            hide(
                "GET https://cf-files.nexusmods.com/f/a.7z?md5=Ab1&expires=1765&user_id=4242 done",
                None,
                None
            ),
            "GET https://cf-files.nexusmods.com/f/a.7z?md5=[hidden]&expires=[hidden]&user_id=[hidden] done"
        );
        assert_eq!(hide("x?file_id=12&key=zz9\"", None, None), "x?file_id=12&key=[hidden]\"");
        assert_eq!(hide("a & b ? c=1", None, None), "a & b ? c=1");
        let long: Vec<String> = (0..300).map(|n| format!("line {n}")).collect();
        let f = Facts { log: long, ..f };
        let t = text(&f, None, None);
        assert!(t.contains("line 299") && t.contains("line 100") && !t.contains("line 99\n"), "{t}");
    }
}
