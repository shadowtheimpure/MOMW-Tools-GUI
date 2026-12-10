//! Mods of a list that the user turned off.
//!
//! umo's `--skip` matches parts of names, so it is only told names that can't
//! match another mod. MOMW Configurator's own customizations also match parts
//! of lines, so the app takes the mods out of `openmw.cfg` itself, using the
//! folders and plugins the site lists for each mod.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::domain::openmw_cfg::{comment_out, entries, AbsPath, PathStyle};
use crate::instance::{write_atomic, Instance};
use crate::lists::ListMod;
use crate::own::{At, OwnMod};

const FILE: &str = "skip.json";
/// There while the choice isn't in the settings yet.
const PENDING: &str = "skip-changed.json";

pub fn is_pending(inst: &Instance) -> bool {
    inst.paths().state.join(PENDING).is_file()
}

/// Configure has to run again.
pub fn mark_pending(inst: &Instance) -> Result<(), String> {
    write_atomic(&inst.paths().state.join(PENDING), b"{}")
}

/// Configure put the choice in the settings.
pub fn applied(inst: &Instance) {
    let _ = fs::remove_file(inst.paths().state.join(PENDING));
}

/// Mods by their key, and single plugins as `key:plugin` (keys never hold a
/// `:`). A plugin can be off in a mod that is on, such as one patch among many.
pub type Off = BTreeSet<String>;

/// The name for one plugin of a list mod that is turned off.
pub fn plugin_key(m: &ListMod, plugin: &str) -> String {
    format!("{}:{plugin}", m.key())
}

/// A mod key, or the mod key and plugin of a single plugin.
fn split(entry: &str) -> (&str, Option<&str>) {
    match entry.split_once(':') {
        Some((key, plugin)) => (key, Some(plugin)),
        None => (entry, None),
    }
}

pub fn load(inst: &Instance) -> Off {
    let file = inst.paths().state.join(FILE);
    fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Remember the choice. Configure has to run again, and Install too if a mod
/// was turned on.
pub fn save(inst: &Instance, off: &Off) -> Result<(), String> {
    let before = load(inst);
    if before == *off {
        return Ok(());
    }
    let state = inst.paths().state;
    // A plugin turned on again is still there; a mod may have to be downloaded.
    if before.difference(off).any(|e| split(e).1.is_none()) {
        crate::instance::update::begin_changes(inst)?;
    }
    mark_pending(inst)?;
    write_atomic(&state.join(FILE), &serde_json::to_vec_pretty(off).map_err(|e| e.to_string())?)
}

/// Drop choices about mods that are no longer on the list. The other choices
/// stay as they are, so nothing has to run again.
pub fn forget_gone(inst: &Instance, mods: &[ListMod]) -> Result<(), String> {
    let mut off = load(inst);
    let before = off.len();
    off.retain(|e| {
        let (key, plugin) = split(e);
        mods.iter().any(|m| m.key() == key && plugin.is_none_or(|p| m.plugins.iter().any(|x| x == p)))
    });
    if mods.is_empty() || off.len() == before {
        return Ok(());
    }
    let json = serde_json::to_vec_pretty(&off).map_err(|e| e.to_string())?;
    write_atomic(&inst.paths().state.join(FILE), &json)
}

/// What is turned off, and everything on the list to tell it apart from.
#[derive(Debug, Clone)]
pub struct Plan {
    pub mods: Vec<ListMod>,
    pub off: Off,
    /// The user's own mods.
    pub own: Vec<OwnMod>,
}

/// The same as umo's `sanitize`.
pub fn sanitize(s: &str) -> String {
    s.chars().filter(|c| !" -_()'.:".contains(*c)).collect()
}

impl Plan {
    fn is_off(&self, m: &ListMod) -> bool {
        self.off.contains(&m.key())
    }

    /// The list has a mod of this name, and the user turned it off.
    pub fn turned_off(&self, name: &str) -> bool {
        self.mods.iter().any(|m| m.name == name && self.is_off(m))
    }

    /// Plugins turned off on their own, in mods that are on.
    fn plugins_off(&self) -> HashSet<String> {
        self.mods
            .iter()
            .filter(|m| !self.is_off(m))
            .flat_map(|m| m.plugins.iter().filter(|p| self.off.contains(&plugin_key(m, p))))
            .map(|p| p.to_lowercase())
            .collect()
    }

    /// umo can skip this mod without also skipping one that is on.
    pub fn umo_can_skip(&self, m: &ListMod) -> bool {
        let part = sanitize(&m.dir).to_lowercase();
        let hits = |x: &ListMod| format!("{}-{}", x.category, x.dir).to_lowercase().contains(&part);
        !part.is_empty()
            && !part.contains(',')
            && hits(m)
            && self.mods.iter().all(|x| !hits(x) || self.is_off(x))
    }

    /// The user's choices that no longer fit, after an update took mods off
    /// the list or renamed them.
    pub fn outdated(&self) -> Vec<String> {
        let gone = |key: &str| !self.mods.iter().any(|m| m.key() == key);
        let plugin_gone = |key: &str, p: &str| {
            !self.mods.iter().any(|m| m.key() == key && m.plugins.iter().any(|x| x == p))
        };
        let off = self.off.iter().filter_map(move |e| match split(e) {
            (k, None) if gone(k) => Some(format!("You turned off {k}, but the list no longer has a mod with that name. If it was renamed, turn it off again in Choose mods.")),
            (k, Some(p)) if plugin_gone(k, p) => Some(format!("You turned off the plugin {p} of {k}, but that mod no longer has it. If it was renamed, turn it off again in Choose mods.")),
            _ => None,
        });
        let own = self.own.iter().filter(|o| o.on && o.place.at != At::End && gone(&o.place.key)).map(|o| {
            format!("Your mod {} was placed next to {}, which is no longer on the list. It now loads after the whole list.", o.name, o.place.key)
        });
        off.chain(own).collect()
    }

    /// For umo's `--skip`.
    pub fn umo_skip(&self) -> Option<String> {
        let names: Vec<&str> = self
            .mods
            .iter()
            .filter(|m| self.is_off(m) && self.umo_can_skip(m))
            .map(|m| m.dir.as_str())
            .collect();
        (!names.is_empty()).then(|| names.join(","))
    }

    /// Names umo uses in its records, of the mods it skips.
    pub fn umo_names(&self) -> HashSet<String> {
        let off = self.mods.iter().filter(|m| self.is_off(m) && self.umo_can_skip(m));
        off.map(|m| sanitize(&m.name)).collect()
    }

    /// Take the mods out of `openmw.cfg`. The lines are removed, as they hold
    /// full paths; Configure writes them anew if a mod is turned on.
    pub fn apply(&self, text: &str, cfg_dir: &Path, list_dir: &Path) -> Result<String, String> {
        let abs = |p: &Path| {
            AbsPath::parse(&p.to_string_lossy(), PathStyle::current())
                .ok_or_else(|| format!("{} isn't a full path.", p.display()))
        };
        let (cfg, list) = (abs(cfg_dir)?, abs(list_dir)?);
        // The folder a mod has to itself, and each folder it loads from.
        let own = |m: &ListMod| list.join(&m.category).join(&m.dir);
        let loads = |m: &ListMod| -> Vec<AbsPath> {
            m.folders.iter().map(|f| list.join(&m.category).join(f)).collect()
        };
        let (off, on): (Vec<&ListMod>, Vec<&ListMod>) = self.mods.iter().partition(|m| self.is_off(m));
        let on_exact: Vec<AbsPath> = on.iter().flat_map(|m| loads(m)).collect();
        let on_own: Vec<AbsPath> = on.iter().map(|m| own(m)).collect();
        let same = |a: &AbsPath, b: &AbsPath| a.is_inside(b) && b.is_inside(a);
        let removed = |p: &AbsPath| {
            let wanted = on_exact.iter().any(|x| same(x, p)) || on_own.iter().any(|x| p.is_inside(x));
            let exact = off.iter().any(|m| loads(m).iter().any(|x| same(x, p)));
            let inside = off.iter().any(|m| p.is_inside(&own(m)));
            (exact && !on_exact.iter().any(|x| same(x, p))) || (inside && !wanted)
        };
        let names = |mods: &[&ListMod]| -> HashSet<String> {
            mods.iter().flat_map(|m| m.plugins.iter().map(|p| p.to_lowercase())).collect()
        };
        let (off_files, on_files) = (names(&off), names(&on));
        let plugins_off = self.plugins_off();

        let all = entries(text);
        let mut lines = vec![];
        let (mut gone, mut kept) = (HashSet::new(), HashSet::new());
        for (k, v) in all.iter().filter(|(k, _)| k == "data") {
            let full = AbsPath::parse(v, PathStyle::current()).unwrap_or_else(|| cfg.join(v));
            let go = removed(&full);
            if go {
                lines.push(format!("{k}={v}"));
            }
            let seen = if go { &mut gone } else { &mut kept };
            for e in fs::read_dir(cfg_dir.join(v)).into_iter().flatten().flatten() {
                seen.insert(e.file_name().to_string_lossy().to_lowercase());
            }
        }
        for (k, v) in &all {
            if !["content", "groundcover", "fallback-archive"].contains(&k.as_str()) {
                continue;
            }
            let name = v.to_lowercase();
            let listed = off_files.contains(&name) && !on_files.contains(&name) && !kept.contains(&name);
            // Files the site doesn't list, but that only these mods have.
            if listed || plugins_off.contains(&name) || (gone.contains(&name) && !kept.contains(&name)) {
                lines.push(format!("{k}={v}"));
            }
        }
        let commented = comment_out(text, &lines).0;
        let both = text.split_inclusive('\n').zip(commented.split_inclusive('\n'));
        Ok(both.filter(|(old, new)| old == new).map(|(old, _)| old).collect())
    }
}

/// The other plugins a plugin needs, from the start of the file.
pub fn masters(file: &Path) -> Vec<String> {
    let read = || -> Option<Vec<String>> {
        let mut f = File::open(file).ok()?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head).ok()?;
        let size = u32::from_le_bytes(head[4..8].try_into().ok()?);
        if &head[..4] != b"TES3" || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut body = vec![0u8; size as usize];
        f.read_exact(&mut body).ok()?;
        let mut out = vec![];
        let mut rest = &body[..];
        while rest.len() >= 8 {
            let len = u32::from_le_bytes(rest[4..8].try_into().ok()?) as usize;
            let data = rest.get(8..8usize.checked_add(len)?)?;
            if &rest[..4] == b"MAST" {
                let text = data.split(|b| *b == 0).next().unwrap_or_default();
                out.push(String::from_utf8_lossy(text).into_owned());
            }
            rest = &rest[8 + len..];
        }
        Some(out)
    };
    read().unwrap_or_default()
}

/// Plugins that are on but need one that isn't, or that loads later. Only
/// looked for if the user changed the list. `tools`: also look at files the tools made, which may be from
/// before the mods were turned off.
pub fn needs(inst: &Instance, tools: bool) -> Vec<String> {
    if load(inst).is_empty() && crate::own::load(inst).is_ok_and(|o| o.is_empty()) {
        return vec![];
    }
    let p = inst.paths();
    let mut dirs: Vec<PathBuf> = vec![];
    let mut content: Vec<String> = vec![];
    let mut grass: Vec<String> = vec![];
    for dir in [&p.openmw, &p.config] {
        let text = fs::read_to_string(dir.join("openmw.cfg")).unwrap_or_default();
        for (k, v) in entries(&text) {
            match k.as_str() {
                "data" => dirs.push(dir.join(v)),
                "content" => content.push(v),
                "groundcover" => grass.push(v),
                _ => {}
            }
        }
    }
    // Grass loads after everything else.
    content.append(&mut grass);
    let on: HashSet<String> = content.iter().map(|c| c.to_lowercase()).collect();
    let mut before = HashSet::new();
    let mut out = vec![];
    for name in &content {
        let earlier = before.clone();
        before.insert(name.to_lowercase());
        // The last folder wins.
        let Some(file) = dirs.iter().rev().map(|d| d.join(name)).find(|f| f.is_file()) else { continue };
        // Before Delta Plugin runs, its file is still the one made from the
        // earlier mods. It is made again from these.
        if !tools
            && (crate::own::made_by_tools(name) || file.parent().is_some_and(crate::own::is_tools_folder))
        {
            continue;
        }
        for m in masters(&file) {
            let low = m.to_lowercase();
            if !on.contains(&low) {
                out.push(format!("{name} needs {m}"));
            } else if !earlier.contains(&low) {
                out.push(format!("{name} needs {m}, which loads after it"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{new_id, InstanceStore, Next};

    fn m(category: &str, dir: &str, folders: &[&str], plugins: &[&str]) -> ListMod {
        ListMod {
            category: category.into(),
            dir: dir.into(),
            name: format!("{dir} - name"),
            slug: "x".into(),
            folders: folders.iter().map(|s| s.to_string()).collect(),
            plugins: plugins.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn plan(off: &[&str]) -> Plan {
        Plan {
            mods: vec![
                m("Weapons", "Sheath", &["Sheath/Data Files"], &["Sheath.esp"]),
                m("Weapons", "SheathExtra", &["SheathExtra"], &["extra.omwscripts"]),
                m("Weapons", "Sword-Mod", &["Sword-Mod"], &[]),
                m("Land", "Big", &["Big/00 Core", "Big/01 Patch"], &["big.esm"]),
            ],
            off: off.iter().map(|s| s.to_string()).collect(),
            own: vec![],
        }
    }

    #[test]
    fn umo_is_only_told_names_that_cant_match_others() {
        assert_eq!(plan(&["Land/Big"]).umo_skip().as_deref(), Some("Big"));
        // "Sheath" would also skip "SheathExtra".
        assert_eq!(plan(&["Weapons/Sheath"]).umo_skip(), None);
        let both = plan(&["Weapons/Sheath", "Weapons/SheathExtra"]);
        assert_eq!(both.umo_skip().as_deref(), Some("Sheath,SheathExtra"));
        assert!(both.umo_names().contains("Sheathname"));
        // umo takes the "-" out of what it is told, so this never matches.
        assert_eq!(plan(&["Weapons/Sword-Mod"]).umo_skip(), None);
        assert_eq!(plan(&["Gone/Mod"]).umo_skip(), None);
    }

    /// One patch among many can be left out, keeping its mod's folders and
    /// other plugins. Like MOMW Patches, which has a patch for a mod that may be off.
    #[test]
    fn takes_single_plugins_out() {
        let t = std::env::temp_dir();
        let list = t.join("mods/starter");
        let mut p = plan(&["Land/Big:big.esm", "Weapons/Sheath:Gone.esp"]);
        p.mods.push(m("ModPatches", "Patches", &["Patches"], &["One.esp", "Backpack Patch.esp"]));
        p.off.insert("ModPatches/Patches:Backpack Patch.esp".into());
        let l = list.to_string_lossy().replace('\\', "/");
        let text = format!(
            "data=\"{l}/Land/Big/00 Core\"\ndata=\"{l}/ModPatches/Patches\"\n\
             content=One.esp\ncontent=backpack patch.esp\ncontent=Sheath.esp\ngroundcover=big.esm\n"
        );
        let new = p.apply(&text, &t, &list).unwrap();
        let left: Vec<String> = entries(&new).into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(
            left,
            [
                format!("data={l}/Land/Big/00 Core").as_str(),
                &format!("data={l}/ModPatches/Patches"),
                "content=One.esp",
                "content=Sheath.esp",
            ]
        );
        // Single plugins aren't skipped by umo: their mod is still needed.
        assert_eq!(p.umo_skip(), None);
        // A plugin the list no longer has is said once, then forgotten.
        assert_eq!(
            p.outdated(),
            ["You turned off the plugin Gone.esp of Weapons/Sheath, but that mod no longer has it. If it was renamed, turn it off again in Choose mods."]
        );
    }

    #[test]
    fn turning_a_plugin_on_again_needs_no_install() {
        let t = std::env::temp_dir().join(format!("momw-skip-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        let changing = || crate::instance::update::is_changing(&i);
        save(&i, &["Land/Big:big.esm".to_string()].into()).unwrap();
        save(&i, &Off::new()).unwrap();
        assert!(is_pending(&i) && !changing());
        save(&i, &["Land/Big".to_string()].into()).unwrap();
        save(&i, &Off::new()).unwrap();
        assert!(changing(), "a mod turned on again may have to be downloaded");

        let mods = plan(&[]).mods;
        let off: Off = ["Land/Big:big.esm", "Land/Big:gone.esm", "Gone/Mod:x.esp", "Land/Big"]
            .into_iter()
            .map(String::from)
            .collect();
        save(&i, &off).unwrap();
        forget_gone(&i, &mods).unwrap();
        assert_eq!(load(&i), ["Land/Big".to_string(), "Land/Big:big.esm".to_string()].into());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn takes_only_these_mods_out() {
        let t = std::env::temp_dir().join(format!("momw-skip-{}", new_id()));
        let list = t.join("mods/starter");
        for f in [
            "Weapons/Sheath/Data Files/Sheath.esp",
            "Weapons/Sheath/Data Files/hidden.esp",
            "Weapons/Sheath/Data Files/shared.esp",
            "Weapons/SheathExtra/shared.esp",
        ] {
            let p = list.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        let l = list.to_string_lossy().replace('\\', "/");
        let text = format!(
            "data=\"{l}/Weapons/Sheath/Data Files\"\ndata=\"{l}/Weapons/SheathExtra\"\ndata=\"{l}/Weapons/Sheath/Other\"\n\
             content=sheath.ESP\ncontent=hidden.esp\ncontent=shared.esp\ncontent=extra.omwscripts\ngroundcover=big.esm\n"
        );
        let new = plan(&["Weapons/Sheath"]).apply(&text, &t, &list).unwrap();
        let left: Vec<String> = entries(&new).into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(
            left,
            [
                format!("data={l}/Weapons/SheathExtra").as_str(),
                "content=shared.esp",
                "content=extra.omwscripts",
                "groundcover=big.esm"
            ]
        );
        // Never installed: only the site's own lists are left to go by.
        let new = plan(&["Land/Big"]).apply(&text, &t, &list).unwrap();
        assert!(!new.contains("big.esm") && new.contains("\ncontent=hidden.esp"));
        assert_eq!(plan(&[]).apply(&text, &t, &list).unwrap(), text);
        fs::remove_dir_all(t).unwrap();
    }

    fn esp(masters: &[&str]) -> Vec<u8> {
        let mut body = b"HEDR\x04\0\0\0abcd".to_vec();
        for m in masters {
            body.extend(b"MAST");
            body.extend((m.len() as u32 + 1).to_le_bytes());
            body.extend(m.as_bytes());
            body.push(0);
            body.extend(b"DATA\x08\0\0\0\0\0\0\0\0\0\0\0");
        }
        let mut out = b"TES3".to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend([0; 8]);
        out.extend(body);
        out
    }

    /// Before Delta Plugin runs again, its old file still needs the mods it was
    /// made from. With Wraithguard's customizations it is in another folder.
    #[test]
    fn the_tools_old_files_dont_stop_configure() {
        let t = std::env::temp_dir().join(format!("momw-skip-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        let put = |f: &str, b: &[u8]| {
            let p = t.join("pb").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b).unwrap();
        };
        put("mods/a/Morrowind.esm", &esp(&[]));
        put("mods/a/A.esp", &esp(&["Morrowind.esm"]));
        for folder in ["MOMWToolsPack", "MOMWToolsPackCustom"] {
            put(&format!("Tools/{folder}/delta-merged.omwaddon"), &esp(&["Morrowind.esm", "Removed.esp"]));
        }
        put("mods/a/mine.omwaddon", &esp(&["Removed.esp"]));
        save(&i, &["Land/Big".to_string()].into()).unwrap();
        for folder in ["MOMWToolsPack", "MOMWToolsPackCustom"] {
            let cfg = format!(
                "data=../mods/a\ndata=../Tools/{folder}\ncontent=Morrowind.esm\ncontent=A.esp\ncontent=delta-merged.omwaddon\n"
            );
            put("config/openmw.cfg", cfg.as_bytes());
            assert!(needs(&i, false).is_empty(), "{folder}");
            // After Configure it is new, and a problem if it still needs one.
            assert_eq!(needs(&i, true), ["delta-merged.omwaddon needs Removed.esp"], "{folder}");
        }
        // Only the tools' files are left out.
        put("config/openmw.cfg", b"data=../mods/a\ncontent=Morrowind.esm\ncontent=mine.omwaddon\n");
        assert_eq!(needs(&i, false), ["mine.omwaddon needs Removed.esp"]);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn finds_what_others_need_and_asks_to_run_again() {
        let t = std::env::temp_dir().join(format!("momw-skip-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        let put = |f: &str, b: &[u8]| {
            let p = t.join("pb").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b).unwrap();
        };
        put("mods/a/A.esp", &esp(&["Morrowind.esm", "Gone.esm"]));
        put("mods/a/G.esp", &esp(&["Land.esm"]));
        put("mods/a/broken.esp", b"TES3\xff\xff\xff\xff");
        put("mods/a/Morrowind.esm", &esp(&[]));
        put(
            "config/openmw.cfg",
            b"data=../mods/a\ncontent=morrowind.esm\ncontent=A.esp\ncontent=broken.esp\ncontent=z.omwscripts\ngroundcover=G.esp\n",
        );
        put("mods/starter/version.txt", b"1");
        put("state/configured.json", b"{}");
        let next = || store.list()[0].next;
        assert!(needs(&i, true).is_empty());
        let off: Off = ["Land/Big".to_string()].into();
        save(&i, &off).unwrap();
        assert_eq!((load(&i), next()), (off.clone(), Next::Configure));
        assert_eq!(needs(&i, true), ["A.esp needs Gone.esm", "G.esp needs Land.esm"]);
        applied(&i);
        save(&i, &off).unwrap();
        assert_eq!(next(), Next::Play, "nothing changed");
        // Turned on again: it may not be there.
        save(&i, &Off::new()).unwrap();
        assert_eq!(next(), Next::Install);
        fs::remove_dir_all(t).unwrap();
    }
}
