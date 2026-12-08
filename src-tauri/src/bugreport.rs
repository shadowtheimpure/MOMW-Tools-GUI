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
    let tail = |lines: Vec<&str>| lines[lines.len().saturating_sub(40)..].join("\n");
    if !f.details.trim().is_empty() {
        out.push(format!("\nDetails:\n{}", tail(f.details.lines().collect())));
    }
    if !f.log.is_empty() {
        out.push(format!("\nMessages:\n{}", tail(f.log.iter().map(String::as_str).collect())));
    }
    hide(&out.join("\n"), home, user)
}

/// Take out the home folder, the user name and anything like a key.
pub fn hide(text: &str, home: Option<&str>, user: Option<&str>) -> String {
    let mut t = text.to_string();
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
    }
}
