//! What `openmw.log` says. Text only: nothing here touches the disk.
//!
//! Lines look like `[07:13:34.862 E] message`.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFacts {
    /// Files and folders the game said it uses for settings and saves.
    pub folders: Vec<String>,
    /// Errors that end the game.
    pub fatal: Vec<String>,
    /// The last few other errors.
    pub errors: Vec<String>,
}

const FOLDERS: [&str; 5] = [
    "Loading config file: ",
    "Logs dir: ",
    "User data dir: ",
    "Screenshots dir: ",
    "Loading settings file: ",
];
const KEEP: usize = 8;

/// (level, message)
fn split(line: &str) -> Option<(char, &str)> {
    let (head, msg) = line.strip_prefix('[')?.split_once("] ")?;
    let level = head.rsplit(' ').next()?;
    let mut c = level.chars();
    match (c.next(), c.next()) {
        (Some(l), None) => Some((l, msg)),
        _ => None,
    }
}

pub fn read(text: &str) -> LogFacts {
    let mut out = LogFacts::default();
    for line in text.lines() {
        let (level, msg) = split(line).unwrap_or((' ', line));
        if let Some(f) = FOLDERS.iter().find_map(|p| msg.strip_prefix(p)) {
            out.folders.push(f.trim().to_string());
        } else if let Some(m) = msg.split_once("Fatal error: ").map(|(_, m)| m) {
            out.fatal.push(m.trim().to_string());
        } else if level == 'E' {
            out.errors.push(msg.trim().to_string());
            if out.errors.len() > KEEP {
                out.errors.remove(0);
            }
        }
    }
    out.fatal.truncate(KEEP);
    out
}

/// Advice for an error that ends the game.
pub fn help(error: &str) -> Option<&'static str> {
    let e = error.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| e.contains(w));
    if has(&["failed loading", "not found", "no such file"]) {
        Some("The game couldn't find a file it needs. Run Install, then Configure, and look for missing files there.")
    } else if has(&["depends on", "asks for a", "requires master", "missing master", "dependency"]) {
        Some("A mod needs another mod that isn't loaded. Run Configure again.")
    } else if has(&["opengl", "graphics context", "sdl window"]) {
        Some("The game couldn't use your graphics card. Update its driver and try again.")
    } else if has(&["out of memory", "bad allocation", "bad_alloc"]) {
        Some("The game ran out of memory. Close other programs and try again.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_folders_and_errors() {
        let f = read(
            "[07:13:31.620 *] Loading config file: Q:\\pb\\OpenMW\\openmw.cfg\r\n\
             [07:13:31.625 *] User data dir: Q:\\pb\\OpenMW\\../userdata\r\n\
             [07:13:31.625 I] OpenMW version 0.51.0\r\n\
             [07:13:34.862 E] ImageButton: can't find image\r\n\
             [07:13:35.000 E] Fatal error: Failed loading plaguebearers.omwscripts: the content file does not exist\r\n",
        );
        assert_eq!(f.folders, [r"Q:\pb\OpenMW\openmw.cfg", r"Q:\pb\OpenMW\../userdata"]);
        assert_eq!(f.errors, ["ImageButton: can't find image"]);
        assert!(f.fatal.len() == 1 && f.fatal[0].starts_with("Failed loading plague"));
        assert!(help(&f.fatal[0]).unwrap().contains("find a file"));
        assert!(help("something else").is_none());
    }
}
