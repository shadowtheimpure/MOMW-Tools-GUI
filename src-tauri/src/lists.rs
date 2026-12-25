//! The mod lists on Modding-OpenMW.com.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::saved::Saved;

const SITE: &str = "https://modding-openmw.com";
const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModList {
    pub slug: String,
    pub title: String,
    /// The site marks it as unfinished.
    pub unfinished: bool,
    pub page: String,
}

/// Names go into addresses and folder names, so allow only plain ones.
pub fn is_slug(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.starts_with('-')
}

fn title(slug: &str) -> String {
    let words = slug.strip_suffix("-wip").unwrap_or(slug).split('-').filter(|w| !w.is_empty());
    let titled = words.enumerate().map(|(i, w)| match w {
        "pbr" => "PBR".into(),
        "directors" => "Director's".into(),
        "of" | "and" if i > 0 => w.to_string(),
        _ => w[..1].to_uppercase() + &w[1..],
    });
    titled.collect::<Vec<String>>().join(" ")
}

fn parse_lists(json: &str) -> Result<Vec<ModList>, String> {
    let names: Vec<String> = serde_json::from_str(json)
        .map_err(|_| "The mod lists on Modding-OpenMW.com couldn't be understood.")?;
    Ok(names
        .into_iter()
        .filter(|n| is_slug(n))
        .map(|slug| ModList {
            title: title(&slug),
            unfinished: slug.ends_with("-wip"),
            page: format!("{SITE}/lists/{slug}/"),
            slug,
        })
        .collect())
}

#[derive(Deserialize)]
struct Step {
    category: String,
    name: Option<String>,
    url: Option<String>,
}

/// One mod of a list, as umo would install it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListMod {
    pub category: String,
    pub dir: String,
    pub name: String,
    pub slug: String,
    /// Data folders, below the category.
    pub folders: Vec<String>,
    pub plugins: Vec<String>,
}

impl ListMod {
    pub fn key(&self) -> String {
        format!("{}/{}", self.category, self.dir)
    }

    pub fn page(&self) -> String {
        format!("{SITE}/mods/{}/", self.slug)
    }
}

const NOT_MODS: [&str; 3] = ["settings", "Tools", "FirstSteps"];

pub(crate) fn parse_mods(json: &str) -> Result<Vec<ListMod>, String> {
    #[derive(Deserialize)]
    struct Raw {
        category: String,
        #[serde(default)]
        dir: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        slug: String,
        #[serde(default)]
        data_paths: Option<Vec<Option<String>>>,
        #[serde(default)]
        plugins: Option<Vec<Option<String>>>,
    }
    let raw: Vec<Raw> =
        serde_json::from_str(json).map_err(|_| "This mod list couldn't be understood.".to_string())?;
    // These become folder names.
    let plain = |s: &str| !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', ':']);
    let texts = |v: Option<Vec<Option<String>>>| -> Vec<String> {
        v.unwrap_or_default().into_iter().flatten().filter(|s| !s.trim().is_empty()).collect()
    };
    let mods = raw.into_iter().filter(|r| !NOT_MODS.contains(&r.category.as_str()));
    let mods = mods.filter(|r| plain(&r.category) && plain(&r.dir) && is_slug(&r.slug));
    Ok(mods
        .map(|r| ListMod {
            category: r.category,
            dir: r.dir,
            name: r.name,
            slug: r.slug,
            folders: texts(r.data_paths),
            plugins: texts(r.plugins),
        })
        .collect())
}

pub fn mods(slug: &str) -> Result<Vec<ListMod>, String> {
    if !is_slug(slug) {
        return Err("That isn't a mod list name.".into());
    }
    parse_mods(&get(&format!("/api/lists/{slug}"))?)
}

/// Whether this is what MOMW Configurator expects.
pub fn is_configs(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json).is_ok_and(|v| v["openmw_cfg"].is_object())
}

/// Everything about one list that Install and Configure need, in one version.
pub fn fetch(slug: &str) -> Result<Saved, String> {
    if !is_slug(slug) {
        return Err("That isn't a mod list name.".into());
    }
    let (of_mods, mods) = get_with_version(&format!("/api/lists/{slug}"))?;
    let (version, configs) = get_with_version(&format!("/api/cfg-generator/{slug}"))?;
    let version = version.ok_or("Modding-OpenMW.com didn't say which version its lists are at.")?;
    if of_mods.as_ref() != Some(&version) {
        return Err("Modding-OpenMW.com is being updated right now. Try again in a few minutes.".into());
    }
    if parse_mods(&mods)?.is_empty() || !is_configs(&configs) {
        return Err("This mod list couldn't be understood.".into());
    }
    Ok(Saved { mod_list: slug.into(), version, configs, mods })
}

/// Counts what umo would install. It skips the same categories.
fn count_mods(json: &str) -> Result<usize, String> {
    let steps: Vec<Step> =
        serde_json::from_str(json).map_err(|_| "This mod list couldn't be understood.".to_string())?;
    Ok(steps.iter().filter(|s| !NOT_MODS.contains(&s.category.as_str())).count())
}

fn get(path: &str) -> Result<String, String> {
    get_with_version(path).map(|(_, text)| text)
}

/// Also the site's version, if it says.
fn get_with_version(path: &str) -> Result<(Option<String>, String), String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("modlist-gui")
        .build();
    let fail = |e: ureq::Error| format!("Couldn't reach Modding-OpenMW.com: {e}");
    let mut res = ureq::Agent::new_with_config(config)
        .get(format!("{SITE}{path}"))
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(fail)?;
    let version = res.headers().get("momw-version").and_then(|v| v.to_str().ok());
    let version = version.map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v.len() <= 40);
    let text = res.body_mut().with_config().limit(MAX_BYTES).read_to_string().map_err(fail)?;
    Ok((version, text))
}

/// The version all lists are at, and which lists there are.
pub fn latest() -> Result<(String, Vec<ModList>), String> {
    let (version, text) = get_with_version("/api/lists")?;
    let version = version.ok_or("Modding-OpenMW.com didn't say which version its lists are at.")?;
    Ok((version, parse_lists(&text)?))
}

/// Mod names by Nexus game and mod number.
pub fn parse_names(json: &str) -> HashMap<(String, String), String> {
    let steps: Vec<Step> = serde_json::from_str(json).unwrap_or_default();
    let found = steps.into_iter().filter_map(|s| {
        let name = s.name?;
        let rest = s.url?.strip_prefix("https://www.nexusmods.com/")?.to_string();
        let (game, rest) = rest.split_once("/mods/")?;
        let id: String = rest.chars().take_while(char::is_ascii_digit).collect();
        (!id.is_empty()).then(|| ((game.to_string(), id), name))
    });
    found.collect()
}

/// Only for showing names, so a failure gives an empty list.
pub fn nexus_names(slug: &str) -> HashMap<(String, String), String> {
    if !is_slug(slug) {
        return HashMap::new();
    }
    get(&format!("/api/lists/{slug}")).map(|j| parse_names(&j)).unwrap_or_default()
}

pub fn all() -> Result<Vec<ModList>, String> {
    parse_lists(&get("/api/lists")?)
}

pub fn mod_count(slug: &str) -> Result<usize, String> {
    if !is_slug(slug) {
        return Err("That isn't a mod list name.".into());
    }
    count_mods(&get(&format!("/api/lists/{slug}"))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists_and_drops_odd_names() {
        let l = parse_lists(r#"["i-heart-vanilla-directors-cut","of-ash-and-blight-wip","../x","A B",""]"#)
            .unwrap();
        let t: Vec<_> = l.iter().map(|m| (m.title.as_str(), m.unfinished)).collect();
        assert_eq!(t, [("I Heart Vanilla Director's Cut", false), ("Of Ash and Blight", true)]);
        assert!(parse_lists("<html>").is_err());
    }

    #[test]
    fn counts_only_what_umo_installs() {
        let j = r#"[{"category":"FirstSteps"},{"category":"Landmasses"},{"category":"settings","url":null},{"category":"Flora","x":1}]"#;
        assert_eq!(count_mods(j).unwrap(), 2);
    }

    #[test]
    fn reads_mods() {
        let j = r#"[{"category":"Tools","dir":"T","slug":"t"},{"category":"A","dir":"../x","slug":"x"},
            {"category":"A","dir":"B","name":"The B","slug":"b","data_paths":["B/00",null],"plugins":null}]"#;
        let m = parse_mods(j).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].key().as_str(), m[0].folders.len(), m[0].plugins.len()), ("A/B", 1, 0));
    }

    #[test]
    fn finds_names_by_nexus_number() {
        let j = r#"[{"category":"x","name":"A","url":"https://www.nexusmods.com/morrowind/mods/12?tab=files"},
            {"category":"x","name":"B","url":"https://github.com/x"}]"#;
        let n = parse_names(j);
        assert_eq!(n.len(), 1);
        assert_eq!(n[&("morrowind".to_string(), "12".to_string())], "A");
    }

    #[test]
    #[ignore]
    fn live_site() {
        let l = all().unwrap();
        println!("{l:#?} {}", latest().unwrap().0);
        println!("{}", mod_count("morrowind-starter-pack").unwrap());
    }
}
