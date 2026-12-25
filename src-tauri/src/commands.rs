//! Tauri commands exposed to the UI. Thin wrappers: the real work lives in
//! modules such as `pack`, `locations`, `instance`, `install` and
//! `configure`. Long-running work runs on a blocking thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::appupdate;
use crate::archives;
use crate::configure::{self, backup};
use crate::domain::engine_rules::{download_steps, OPENMW_DOWNLOADS};
use crate::domain::platform::ToolRole;
use crate::domain::platform::{Os, DOWNLOAD_PAGE};
use crate::downloads::{self, Deleted, Records, Storage, Which};
use crate::import;
use crate::install::{self, Jobs, Kind, Outcome, Snapshot};
use crate::instance::check::{check_any, CheckReport};
use crate::instance::create::{self, EngineChoice, EngineSource, Plan};
use crate::instance::resume::{self, Unfinished};
use crate::instance::standard::{self, OpenmwDirs, StandardPlan};
use crate::instance::update;
use crate::instance::{Instance, InstanceStore, ListedInstance, Mode, Next};
use crate::lists::{self, ModList};
use crate::locations::download::{Download, DownloadInfo};
use crate::locations::engine::{self, EngineInfo};
use crate::locations::morrowind::{self, Morrowind};
use crate::locations::{LocationStore, Locations};
use crate::nexus::{self, Nexus};
use crate::own::{self, OwnMod};
use crate::pack::{self, smoke, FoundArchive, InspectResult, InstalledPack, PackStore};
use crate::play::{self, launcher, Games};
use crate::runnable;
use crate::saved;
use crate::settings::{self, Settings};
use crate::skip;
use crate::tracker::{Summary, Tracker};
use crate::umo::Umo;
use crate::validate;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    pub os: String,
    pub os_name: String,
    pub archive_file_name: String,
    pub download_page: String,
    /// Set if the Tools Pack can't be used on this machine at all.
    pub support_error: Option<String>,
    pub support_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStatus {
    pub current: Option<InstalledPack>,
    pub installed: Vec<InstalledPack>,
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| format!("Internal error: {e}"))?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: PathBuf,
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map_err(|e| e.to_string())
}

/// The app's own settings.
#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<Settings, String> {
    let dir = data_dir(&app)?;
    blocking(move || Ok(settings::load(&dir))).await
}

/// Saves the app's own settings.
#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    let dir = data_dir(&app)?;
    blocking(move || settings::save(&dir, &settings)).await
}

/// A newer version of this app, if there is one. `asked`: the user asked, so
/// also one they didn't want to be reminded of.
#[tauri::command]
pub async fn check_app_update(
    app: AppHandle,
    packs: State<'_, PackStore>,
    asked: bool,
) -> Result<Option<appupdate::Offer>, String> {
    let (dir, os) = (data_dir(&app)?, packs.platform.os);
    let current = app.package_info().version.to_string();
    blocking(move || {
        let found = appupdate::check(&appupdate::Source::default(), &current, os)?;
        let found = found.filter(|r| asked || appupdate::skipped(&dir).as_ref() != Some(&r.version));
        Ok(found.map(|r| appupdate::offer(&r, &current, os)))
    })
    .await
}

/// Don't remind the user about this version of the app again.
#[tauri::command]
pub async fn skip_app_update(app: AppHandle, version: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    blocking(move || appupdate::skip(&dir, &version)).await
}

/// Stops downloading a new version of the app.
#[tauri::command]
pub fn stop_app_update(update: State<'_, appupdate::AppUpdate>) {
    update.stop.store(true, Ordering::SeqCst);
}

/// Replaces the app's file and starts the new version. Only the version the
/// user agreed to. Emits `app-update-progress`.
#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    packs: State<'_, PackStore>,
    version: String,
) -> Result<(), String> {
    if games.snapshot().running {
        return Err("The game is running. Close it first.".into());
    }
    let (jobs, os) = (jobs.inner().clone(), packs.platform.os);
    let current = app.package_info().version.to_string();
    blocking(move || {
        let _running = jobs.start("", Kind::Cleanup)?;
        let state = app.state::<appupdate::AppUpdate>();
        state.stop.store(false, Ordering::SeqCst);
        let source = appupdate::Source::default();
        let release = appupdate::check(&source, &current, os)?.filter(|r| r.version == version);
        let release = release.ok_or("Another version has come out meanwhile. Check again in Settings.")?;
        let file = release.file.ok_or("This version has no file for your system.")?;
        let target = appupdate::target(os)?;
        let mut last = None::<std::time::Instant>;
        appupdate::install(&source, &file, os, &target, &state.stop, &mut |done, total| {
            if done == total || last.is_none_or(|t| t.elapsed().as_millis() >= 200) {
                last = Some(std::time::Instant::now());
                let _ = app.emit("app-update-progress", (done, total));
            }
        })?;
        *state.restart.lock().unwrap() = Some(target);
        app.exit(0);
        Ok(())
    })
    .await
}

/// This app's version and where it keeps its data.
#[tauri::command]
pub fn get_app_info(app: AppHandle) -> Result<AppInfo, String> {
    Ok(AppInfo { version: app.package_info().version.to_string(), data_dir: data_dir(&app)? })
}

/// The system the app runs on, and whether it is supported.
#[tauri::command]
pub fn get_platform(store: State<'_, PackStore>) -> PlatformInfo {
    let p = store.platform;
    let (support_error, support_notes) = match p.support() {
        Ok(notes) => (None, notes),
        Err(e) => (Some(e), vec![]),
    };
    PlatformInfo {
        os: p.os.id().into(),
        os_name: p.os.display_name().into(),
        archive_file_name: p.os.archive_file_name().into(),
        download_page: DOWNLOAD_PAGE.into(),
        support_error,
        support_notes,
    }
}

/// The Tools Packs that were added, and the one in use.
#[tauri::command]
pub fn get_pack_status(store: State<'_, PackStore>) -> PackStatus {
    let st = store.snapshot();
    let current = st.current.as_ref().and_then(|c| st.installed.iter().find(|p| &p.version == c).cloned());
    PackStatus { current, installed: st.installed }
}

/// Newest matching archive in the user's Downloads folder, if any.
#[tauri::command]
pub fn find_downloaded_pack(app: AppHandle, store: State<'_, PackStore>) -> Option<FoundArchive> {
    let downloads = app.path().download_dir().ok()?;
    pack::find_downloaded(&downloads, store.platform.os)
}

/// Newest official OpenMW download for this system in the user's Downloads
/// folder, if any.
#[tauri::command]
pub fn find_downloaded_openmw(
    app: AppHandle,
    store: State<'_, PackStore>,
    locations: State<'_, LocationStore>,
) -> Option<FoundArchive> {
    let downloads = app.path().download_dir().ok()?;
    let p = store.platform;
    let found = pack::find_newest(&downloads, &|n| crate::domain::engine_rules::is_openmw_download(n, &p))?;
    // Not if it's already been unpacked.
    (!locations.has_imported(&found.file_name)).then_some(found)
}

/// The user's Downloads folder, where file pickers start.
#[tauri::command]
pub fn get_downloads_dir(app: AppHandle) -> Option<String> {
    app.path().download_dir().ok().map(|p| p.to_string_lossy().into_owned())
}

/// Checks a downloaded Tools Pack before anything is extracted, or a Tools
/// Pack folder the user already has.
#[tauri::command]
pub async fn inspect_pack_archive(
    store: State<'_, PackStore>,
    path: String,
) -> Result<InspectResult, String> {
    let store = store.inner().clone();
    blocking(move || {
        let path = PathBuf::from(path);
        if path.is_dir() {
            store.inspect_folder(&path)
        } else {
            store.inspect_archive(&path)
        }
    })
    .await
}

/// Extract and register a pack, or use a folder where it is. Emits
/// `pack-install-progress` events while extracting.
#[tauri::command]
pub async fn install_pack_archive(
    app: AppHandle,
    store: State<'_, PackStore>,
    path: String,
) -> Result<InstalledPack, String> {
    let store = store.inner().clone();
    blocking(move || {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return store.add_folder(&path);
        }
        store.install(&path, &mut |p| {
            let _ = app.emit("pack-install-progress", p);
        })
    })
    .await
}

/// Stops adding a Tools Pack.
#[tauri::command]
pub fn cancel_pack_install(store: State<'_, PackStore>) {
    store.cancel_install();
}

/// Uses another Tools Pack that was added earlier.
#[tauri::command]
pub fn set_current_pack(store: State<'_, PackStore>, version: String) -> Result<(), String> {
    store.set_current(&version)
}

/// Deletes a Tools Pack that isn't in use. Only folders inside the app's own
/// packs folder are deleted; the user's own folder is only taken off the list.
#[tauri::command]
pub async fn remove_pack(store: State<'_, PackStore>, version: String) -> Result<(), String> {
    let store = store.inner().clone();
    blocking(move || store.remove(&version)).await
}

/// Checks that the tools in the current Tools Pack start on this system.
#[tauri::command]
pub async fn run_pack_smoke_test(store: State<'_, PackStore>) -> Result<smoke::SmokeReport, String> {
    let store = store.inner().clone();
    blocking(move || smoke::run(&store)).await
}

// ------------------------------------------------------------ locations

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenmwDownload {
    pub page: String,
    pub steps: Vec<String>,
}

/// Morrowind and OpenMW installs found on this computer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundGames {
    pub morrowind: Vec<Morrowind>,
    pub engines: Vec<EngineInfo>,
}

/// The saved Morrowind and copies of OpenMW.
#[tauri::command]
pub fn get_locations(store: State<'_, LocationStore>) -> Locations {
    store.snapshot()
}

/// Where to download OpenMW, and the steps for this system.
#[tauri::command]
pub fn get_openmw_download(packs: State<'_, PackStore>) -> OpenmwDownload {
    OpenmwDownload { page: OPENMW_DOWNLOADS.into(), steps: download_steps(&packs.platform) }
}

/// The folders OpenMW uses on this computer.
fn openmw_dirs(app: &AppHandle, os: Os) -> Result<OpenmwDirs, String> {
    let path = app.path();
    let home = path.home_dir().map_err(|e| e.to_string())?;
    Ok(match os {
        Os::Windows => {
            let d = path.document_dir().map_err(|e| e.to_string())?.join("My Games").join("OpenMW");
            OpenmwDirs { config: d.clone(), user_data: d }
        }
        Os::MacOs => OpenmwDirs {
            config: home.join("Library/Preferences/openmw"),
            user_data: home.join("Library/Application Support/openmw"),
        },
        // These follow XDG_CONFIG_HOME and XDG_DATA_HOME, like OpenMW.
        Os::Linux => OpenmwDirs {
            config: path.config_dir().map_err(|e| e.to_string())?.join("openmw"),
            user_data: path.data_dir().map_err(|e| e.to_string())?.join("openmw"),
        },
    })
}

/// Morrowind and OpenMW found in the usual places on this computer.
#[tauri::command]
pub async fn find_games(app: AppHandle, store: State<'_, LocationStore>) -> Result<FoundGames, String> {
    let os = store.os();
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let config = openmw_dirs(&app, os)?.config;
    blocking(move || {
        Ok(FoundGames { morrowind: morrowind::find(&home), engines: engine::find(&home, &config, os) })
    })
    .await
}

/// Checks a Morrowind folder and uses it.
#[tauri::command]
pub async fn set_morrowind(store: State<'_, LocationStore>, path: String) -> Result<Locations, String> {
    let store = store.inner().clone();
    blocking(move || store.set_morrowind(&PathBuf::from(path))).await
}

/// Checks a folder for OpenMW, without saving it.
#[tauri::command]
pub async fn inspect_engine(store: State<'_, LocationStore>, path: String) -> Result<EngineInfo, String> {
    let store = store.inner().clone();
    blocking(move || store.inspect_engine(&PathBuf::from(path))).await
}

/// Saves the user's own OpenMW folder and uses it.
#[tauri::command]
pub async fn add_engine(
    store: State<'_, LocationStore>,
    path: String,
    program: String,
    name: String,
) -> Result<Locations, String> {
    let store = store.inner().clone();
    blocking(move || store.add_engine(&PathBuf::from(path), &program, &name)).await
}

/// Uses another saved copy of OpenMW.
#[tauri::command]
pub fn use_engine(store: State<'_, LocationStore>, id: String) -> Result<Locations, String> {
    store.use_engine(&id)
}

/// Changes the name shown for a copy of OpenMW.
#[tauri::command]
pub fn rename_engine(store: State<'_, LocationStore>, id: String, name: String) -> Result<Locations, String> {
    store.rename_engine(&id, &name)
}

/// Takes a copy of OpenMW off the list. Its files are kept.
#[tauri::command]
pub fn forget_engine(store: State<'_, LocationStore>, id: String) -> Result<Locations, String> {
    store.forget_engine(&id)
}

/// Mod lists and unfinished setups that use this copy of OpenMW.
fn engine_users(instances: &Instances, dir: &Path) -> Vec<String> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = real(dir);
    let uses = |p: &Path| real(p).starts_with(&dir);
    let mut out: Vec<String> = instances
        .store
        .list()
        .into_iter()
        .filter(|l| {
            l.instance.as_ref().is_some_and(|i| i.record.mode == Mode::Standard && uses(&i.paths().openmw))
        })
        .map(|l| l.name)
        .collect();
    for u in resume::list(&instances.store) {
        if let resume::EngineFrom::Folder { dir: d, .. } = &u.setup.engine {
            if uses(d) {
                out.push(format!("{} (unfinished)", u.setup.name));
            }
        }
    }
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDeleteInfo {
    #[serde(flatten)]
    plan: crate::locations::EngineDeletePlan,
    /// Mod lists that use it. It can't be deleted while there are any.
    used_by: Vec<String>,
}

/// What deleting a copy of OpenMW would do, and which mod lists use it. Changes nothing.
#[tauri::command]
pub async fn engine_delete_plan(
    store: State<'_, LocationStore>,
    instances: State<'_, Instances>,
    id: String,
) -> Result<EngineDeleteInfo, String> {
    let (store, i) = (store.inner().clone(), instances.inner().clone());
    blocking(move || {
        let plan = store.delete_plan(&id)?;
        let used_by = engine_users(&i, &plan.dir);
        Ok(EngineDeleteInfo { plan, used_by })
    })
    .await
}

/// Deletes a copy of OpenMW the app unpacked, or takes the user's own folder
/// off the list. The UI asks first.
#[tauri::command]
pub async fn delete_engine(
    store: State<'_, LocationStore>,
    instances: State<'_, Instances>,
    jobs: State<'_, Jobs>,
    id: String,
) -> Result<Locations, String> {
    if jobs.snapshot().running || instances.busy.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("A mod list is being changed or created. Wait for that to finish.".into());
    }
    let (store, i) = (store.inner().clone(), instances.inner().clone());
    blocking(move || {
        let plan = store.delete_plan(&id)?;
        let users = engine_users(&i, &plan.dir);
        if !users.is_empty() {
            return Err(format!(
                "This copy of OpenMW is used by {}. Delete those mod lists first, or keep it.",
                users.join(", ")
            ));
        }
        store.delete_engine(&id)
    })
    .await
}

/// Copies the app unpacked that aren't on the list any more.
#[tauri::command]
pub async fn unused_engines(
    store: State<'_, LocationStore>,
    instances: State<'_, Instances>,
) -> Result<Vec<EngineDeleteInfo>, String> {
    let (store, i) = (store.inner().clone(), instances.inner().clone());
    blocking(move || {
        Ok(store
            .orphans()
            .into_iter()
            .map(|plan| EngineDeleteInfo { used_by: engine_users(&i, &plan.dir), plan })
            .collect())
    })
    .await
}

/// Deletes a copy the app unpacked that is no longer on the list. The UI asks first.
#[tauri::command]
pub async fn delete_unused_engine(
    store: State<'_, LocationStore>,
    instances: State<'_, Instances>,
    jobs: State<'_, Jobs>,
    dir: String,
) -> Result<(), String> {
    if jobs.snapshot().running || instances.busy.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("A mod list is being changed or created. Wait for that to finish.".into());
    }
    let (store, i) = (store.inner().clone(), instances.inner().clone());
    blocking(move || {
        let dir = PathBuf::from(dir);
        let users = engine_users(&i, &dir);
        if !users.is_empty() {
            return Err(format!(
                "This copy of OpenMW is used by {}, so nothing was deleted.",
                users.join(", ")
            ));
        }
        store.delete_orphan(&dir)
    })
    .await
}

/// Extract a downloaded OpenMW. Emits `engine-import-progress` events.
#[tauri::command]
pub async fn import_engine(
    app: AppHandle,
    store: State<'_, LocationStore>,
    packs: State<'_, PackStore>,
    path: String,
    name: Option<String>,
) -> Result<Locations, String> {
    let store = store.inner().clone();
    let tool = seven_zip(&packs);
    blocking(move || {
        store.import_engine(&PathBuf::from(path), &tool, name.as_deref().unwrap_or(""), &mut |p| {
            let _ = app.emit("engine-import-progress", p);
        })
    })
    .await
}

/// Stops unpacking an OpenMW download.
#[tauri::command]
pub fn cancel_engine_import(store: State<'_, LocationStore>) {
    store.cancel_import();
}

// ------------------------------------------------------------ nexus

/// Asks Nexus about the saved key, if there is one. `again`: the user
/// clicked Try again.
#[tauri::command]
pub async fn nexus_status(nexus: State<'_, Nexus>, again: Option<bool>) -> Result<nexus::Status, String> {
    let n = nexus.inner().clone();
    blocking(move || Ok(n.status(again.unwrap_or(false)))).await
}

/// Opens the Nexus page in the browser and waits for the user. Emits
/// `nexus-page` with the address, in case the browser didn't open.
#[tauri::command]
pub async fn nexus_sign_in(app: AppHandle, nexus: State<'_, Nexus>) -> Result<nexus::Status, String> {
    let n = nexus.inner().clone();
    blocking(move || {
        n.sign_in(&mut |page| {
            let _ = app.emit("nexus-page", page);
            let _ = app.opener().open_url(page, None::<&str>);
        })
    })
    .await
}

/// Stops waiting for the Nexus sign-in in the browser.
#[tauri::command]
pub fn nexus_cancel(nexus: State<'_, Nexus>) {
    nexus.cancel();
}

/// Signs in with a key the user copied from the Nexus website.
#[tauri::command]
pub async fn nexus_use_key(nexus: State<'_, Nexus>, key: String) -> Result<nexus::Status, String> {
    let n = nexus.inner().clone();
    blocking(move || n.use_key(&key)).await
}

/// Forgets the saved Nexus key.
#[tauri::command]
pub async fn nexus_sign_out(nexus: State<'_, Nexus>) -> Result<nexus::Status, String> {
    let n = nexus.inner().clone();
    blocking(move || n.sign_out()).await
}

// ------------------------------------------------------------ instances

/// Shared handle: the instance list, plus the state of a running copy.
#[derive(Clone)]
pub struct Instances {
    store: Arc<InstanceStore>,
    busy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

impl Instances {
    pub fn new(store: InstanceStore) -> Instances {
        Instances { store: Arc::new(store), busy: Arc::default(), cancel: Arc::default() }
    }
}

/// Clears the busy flag however a copy ends.
struct CopyGuard(Arc<AtomicBool>);
impl Drop for CopyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn copy_sources(locations: &LocationStore) -> Result<(EngineSource, Morrowind), String> {
    let l = locations.snapshot();
    let engine = l.engines.iter().find(|e| Some(&e.id) == l.engine.as_ref());
    let engine = engine.ok_or("Choose OpenMW on the Locations screen first.")?;
    let engine =
        EngineSource { dir: engine.dir.clone(), program: engine.program.clone(), managed: engine.managed };
    Ok((engine, saved_morrowind(locations)?))
}

fn saved_morrowind(locations: &LocationStore) -> Result<Morrowind, String> {
    let saved = locations.snapshot().morrowind.ok_or("Choose Morrowind on the Locations screen first.")?;
    morrowind::inspect(&saved.dir)
}

/// All the mod lists the app knows about, each with its next step.
#[tauri::command]
pub async fn list_instances(instances: State<'_, Instances>) -> Result<Vec<ListedInstance>, String> {
    let i = instances.inner().clone();
    blocking(move || Ok(i.store.list())).await
}

/// Checks a mod list's files and settings before playing.
#[tauri::command]
pub async fn check_instance(instances: State<'_, Instances>, id: String) -> Result<CheckReport, String> {
    let i = instances.inner().clone();
    blocking(move || check_any(&open_instance(&i, &id)?)).await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub id: String,
    pub status: update::Status,
    pub latest: String,
    /// Configure can keep using the installed version.
    pub saved: bool,
}

/// Asks the site for its version and compares. Lists that are up to date but have no
/// saved copy of their settings yet get one, while the site still has that version.
#[tauri::command]
pub async fn check_updates(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
) -> Result<Vec<UpdateInfo>, String> {
    let (jobs, i) = (jobs.inner().clone(), instances.inner().clone());
    blocking(move || {
        let (latest, lists) = lists::latest()?;
        let found = i.store.list().into_iter().filter(|l| l.problem.is_none()).filter_map(|l| {
            let inst = l.instance?;
            let on_site = lists.iter().any(|m| m.slug == inst.record.mod_list);
            let status = update::status(&inst, &l.installed_version?, &latest, on_site);
            let mut saved = saved::for_configure(&inst).is_some();
            if !saved && status == update::Status::Current && !jobs.is_running() {
                saved = saved::catch_up(&inst).is_some();
            }
            Some(UpdateInfo { id: l.id, status, latest: latest.clone(), saved })
        });
        Ok(found.collect())
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModChoice {
    pub key: String,
    pub name: String,
    pub category: String,
    pub page: String,
    pub off: bool,
    /// Off, but umo can't leave it out of the download.
    pub still_downloaded: bool,
    pub plugins: Vec<PluginChoice>,
}

/// One plugin of a list's mod.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginChoice {
    pub file: String,
    /// Turned off on its own.
    pub off: bool,
    /// The plugins it needs, if it is installed.
    pub needs: Vec<String>,
}

/// The user's changes to the list, for Install. `None` if there are none.
fn skip_plan(inst: &Instance) -> Result<Option<skip::Plan>, String> {
    skip_plan_with(inst, || saved::mods(inst))
}

fn skip_plan_with(
    inst: &Instance,
    mods: impl FnOnce() -> Result<Vec<lists::ListMod>, String>,
) -> Result<Option<skip::Plan>, String> {
    let off = skip::load(inst);
    let own = own::load(inst)?;
    if off.is_empty() && own.is_empty() {
        return Ok(None);
    }
    Ok(Some(skip::Plan { mods: mods()?, off, own }))
}

/// A list's mods and their plugins, and which ones the user turned off.
#[tauri::command]
pub async fn get_mods(instances: State<'_, Instances>, id: String) -> Result<Vec<ModChoice>, String> {
    let i = instances.inner().clone();
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let plan = skip::Plan { mods: saved::mods(&inst)?, off: skip::load(&inst), own: vec![] };
        let list = inst.paths().mods.join(&inst.record.mod_list);
        let plugin = |m: &lists::ListMod, file: &String| {
            let at =
                m.folders.iter().map(|f| list.join(&m.category).join(f).join(file)).find(|p| p.is_file());
            PluginChoice {
                file: file.clone(),
                off: plan.off.contains(&skip::plugin_key(m, file)),
                needs: at.map(|p| skip::masters(&p)).unwrap_or_default(),
            }
        };
        let choice = |m: &lists::ListMod| ModChoice {
            key: m.key(),
            name: m.name.clone(),
            category: m.category.clone(),
            page: m.page(),
            off: plan.off.contains(&m.key()),
            still_downloaded: !plan.umo_can_skip(m),
            plugins: m.plugins.iter().map(|f| plugin(m, f)).collect(),
        };
        Ok(plan.mods.iter().map(choice).collect())
    })
    .await
}

/// Saves which mods, and which single plugins, are turned off. `confirmed`: the user agreed to change a list that is already installed.
#[tauri::command]
pub async fn save_mods(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
    off: Vec<String>,
    confirmed: bool,
) -> Result<(), String> {
    refuse_while_playing(&games, &instances, &id)?;
    let (jobs, i) = (jobs.inner().clone(), instances.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        if !confirmed && update::installed(&inst).is_some() {
            return Err("Read the warning about your saved games first.".into());
        }
        let _running = jobs.start(&id, Kind::Cleanup)?;
        // The screen doesn't show these, so they aren't being turned on.
        skip::forget_gone(&inst, &saved::mods(&inst)?)?;
        skip::save(&inst, &off.into_iter().collect())
    })
    .await
}

/// The user's own mods in a list.
#[tauri::command]
pub async fn get_own(instances: State<'_, Instances>, id: String) -> Result<Vec<OwnMod>, String> {
    let i = instances.inner().clone();
    blocking(move || own::load(&open_instance(&i, &id)?)).await
}

/// One change to the user's own mods, with nothing else going on.
async fn change_own<T: Send + 'static>(
    jobs: &Jobs,
    games: &State<'_, Games>,
    instances: &State<'_, Instances>,
    id: String,
    confirmed: bool,
    work: impl FnOnce(&Instance) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    refuse_while_playing(games, instances, &id)?;
    let (jobs, i) = (jobs.clone(), instances.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        if !lists::is_slug(&inst.record.mod_list) {
            return Err("This folder doesn't have a valid mod list name.".into());
        }
        if !confirmed && update::installed(&inst).is_some() {
            return Err("Read the warning about your saved games first.".into());
        }
        let _running = jobs.start(&id, Kind::Cleanup)?;
        work(&inst)
    })
    .await
}

/// Adds one of the user's own mods from an archive.
#[tauri::command]
pub async fn add_own(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
    packs: State<'_, PackStore>,
    path: PathBuf,
    confirmed: bool,
) -> Result<OwnMod, String> {
    let packs = packs.inner().clone();
    change_own(jobs.inner(), &games, &instances, id, confirmed, move |i| {
        let pack = packs.current().map(|p| p.dir).unwrap_or_default();
        own::add(i, &path, &i.tool(&packs.platform, &pack, ToolRole::SevenZip))
    })
    .await
}

/// Saves the user's choices for their own mods. Names and folders can't be changed this way.
#[tauri::command]
pub async fn save_own(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
    mods: Vec<OwnMod>,
    confirmed: bool,
) -> Result<(), String> {
    change_own(jobs.inner(), &games, &instances, id, confirmed, move |i| own::save(i, &mods)).await
}

/// Deletes the app's copy for good. The UI asks first.
#[tauri::command]
pub async fn remove_own(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
    own_id: String,
    confirmed: bool,
) -> Result<(), String> {
    change_own(jobs.inner(), &games, &instances, id, confirmed, move |i| own::remove(i, &own_id)).await
}

/// Runs OpenMW-Validator. Changes nothing.
#[tauri::command]
pub async fn validate_instance(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
) -> Result<validate::Found, String> {
    if jobs.is_running() {
        return Err("The app is busy. Wait for that to finish.".into());
    }
    let (i, packs) = (instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        if check_any(&inst)?.inactive {
            return Err("OpenMW isn't set up for this mod list now. Run Configure first.".into());
        }
        runnable::tools(&inst, &packs.platform, packs.current().as_ref())?;
        let pack = packs.current().map(|p| p.dir).unwrap_or_default();
        validate::run(&inst, &inst.tool(&packs.platform, &pack, ToolRole::Validator))
    })
    .await
}

fn instance_umo(inst: &Instance, packs: &PackStore) -> Umo {
    let pack = packs.current().map(|p| p.dir).unwrap_or_default();
    Umo::for_instance(inst, &packs.platform, &pack)
}

/// How much space a list's mods and downloads use, and how much of it is old downloads.
#[tauri::command]
pub async fn get_storage(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
) -> Result<Storage, String> {
    // umo is asked too, so it mustn't be busy.
    if jobs.is_running() {
        return Err("The app is busy. Wait for that to finish.".into());
    }
    let (i, packs) = (instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let umo = instance_umo(&inst, &packs);
        let records = Records::ask(&umo, &inst.record.mod_list);
        Ok(downloads::storage(&inst.paths().mods, &umo.cache_dir(), records.as_ref()))
    })
    .await
}

/// The caches of the lists that use the shared downloads folder.
fn sharing_caches(i: &Instances, packs: &PackStore, s: &Settings) -> Vec<PathBuf> {
    let lists = i.store.list().into_iter().filter_map(|l| l.instance);
    lists
        .filter(|inst| inst.record.mode == Mode::Standard || s.share_portable)
        .map(|inst| instance_umo(&inst, packs).cache_dir())
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedDownloads {
    /// `None` while sharing is off.
    store: Option<archives::StoreInfo>,
    /// Space taken by separate copies of the same download.
    duplicates: u64,
}

/// The shared downloads folder, and what sharing could still save.
#[tauri::command]
pub async fn get_shared_downloads(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
) -> Result<SharedDownloads, String> {
    let (jobs, i, packs) = (jobs.inner().clone(), instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let s = settings::load(jobs.data_dir());
        let mut folders = sharing_caches(&i, &packs, &s);
        folders.extend(s.shared_downloads.clone());
        Ok(SharedDownloads {
            store: s.shared_downloads.as_deref().map(archives::info),
            duplicates: archives::duplicates(&folders),
        })
    })
    .await
}

/// Puts the downloads of every sharing list into the shared folder. Copies of
/// files that are already there become links.
#[tauri::command]
pub async fn share_downloads_now(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
) -> Result<archives::Given, String> {
    let (jobs, i, packs) = (jobs.inner().clone(), instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let _running = jobs.start("", Kind::Cleanup)?;
        let s = settings::load(jobs.data_dir());
        let store = s.shared_downloads.clone().ok_or("Turn on shared downloads first.")?;
        archives::prepare(&store)?;
        let mut out = archives::Given::default();
        for cache in sharing_caches(&i, &packs, &s) {
            let g = archives::give(&store, &cache, true, jobs.stop_flag());
            out.added += g.added;
            out.merged += g.merged;
            out.freed += g.freed;
            out.elsewhere += g.elsewhere;
        }
        Ok(out)
    })
    .await
}

/// Deletes the shared downloads no mod list uses. The UI warns and asks first.
#[tauri::command]
pub async fn delete_unused_shared(jobs: State<'_, Jobs>) -> Result<Deleted, String> {
    let jobs = jobs.inner().clone();
    blocking(move || {
        let _running = jobs.start("", Kind::Cleanup)?;
        let store =
            settings::load(jobs.data_dir()).shared_downloads.ok_or("Turn on shared downloads first.")?;
        Ok(archives::remove_unused(&store))
    })
    .await
}

/// Real mod names by umo's names. Empty if the site can't be reached.
fn mod_names(inst: &Instance) -> std::collections::HashMap<String, String> {
    let mods = saved::mods(inst).unwrap_or_default();
    mods.into_iter().map(|m| (crate::skip::sanitize(&m.name), m.name)).collect()
}

/// Which downloads are finished. `None` if the list has no details yet.
#[tauri::command]
pub async fn get_downloads(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
) -> Result<Option<Summary>, String> {
    // umo is asked too, so it mustn't be busy.
    if jobs.is_running() {
        return Ok(None);
    }
    let (i, packs) = (instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let list = &inst.record.mod_list;
        let off = skip_plan(&inst)?.map(|p| p.umo_names()).unwrap_or_default();
        let t = Tracker::ask(&instance_umo(&inst, &packs), list, mod_names(&inst), &off);
        Ok(t.map(|t| t.summary()))
    })
    .await
}

/// Deletes downloads for good. The UI warns and asks first.
#[tauri::command]
pub async fn delete_downloads(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
    only_old: bool,
) -> Result<Deleted, String> {
    let (jobs, i, packs) = (jobs.inner().clone(), instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let _running = jobs.start(&id, Kind::Cleanup)?;
        if i.store.list().iter().any(|l| l.id == id && l.next == Next::Install) {
            return Err("Finish installing this list first. Its downloads are still needed.".into());
        }
        let umo = instance_umo(&inst, &packs);
        if only_old {
            let records = Records::ask(&umo, &inst.record.mod_list);
            downloads::delete(&umo.cache_dir(), Which::Old, records.as_ref())
        } else {
            downloads::delete(&umo.cache_dir(), Which::All, None)
        }
    })
    .await
}

/// Takes a mod list out of the app. Never deletes its files.
#[tauri::command]
pub async fn forget_instance(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
) -> Result<(), String> {
    games.refuse_if_running(&id)?;
    let busy = jobs.snapshot();
    if busy.running && busy.instance == id {
        return Err("This mod list is being changed. Wait for that to finish.".into());
    }
    let i = instances.inner().clone();
    blocking(move || i.store.forget(&id)).await
}

/// Text for a bug report, with personal details taken out.
#[tauri::command]
pub async fn bug_report(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    locations: State<'_, LocationStore>,
    packs: State<'_, PackStore>,
) -> Result<String, String> {
    let (jobs, instances, locations, packs) =
        (jobs.inner().clone(), instances.inner().clone(), locations.inner().clone(), packs.inner().clone());
    let version = app.package_info().version.to_string();
    let home = app.path().home_dir().ok().map(|h| h.to_string_lossy().into_owned());
    blocking(move || {
        let mut os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        if let Ok(release) = std::fs::read_to_string("/etc/os-release") {
            if let Some(name) = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")) {
                os += &format!(" ({})", name.trim_matches('"'));
            }
        }
        let loc = locations.snapshot();
        let openmw = loc
            .engines
            .iter()
            .find(|e| Some(&e.id) == loc.engine.as_ref())
            .map(|e| format!("{} {}", e.program, e.version.as_deref().unwrap_or("(unknown version)")));
        // Kinds and states only: the user named the lists.
        let lists = instances
            .store
            .list()
            .iter()
            .map(|l| {
                format!(
                    "{:?}, next: {:?}{}",
                    l.mode,
                    l.next,
                    if l.problem.is_some() { ", has a problem" } else { "" }
                )
            })
            .collect();
        let s = jobs.snapshot();
        let facts = crate::bugreport::Facts {
            app: version,
            os,
            pack: packs.current().map(|p| p.version),
            openmw,
            lists,
            job: s.kind.map(|k| format!("{k:?}{}", if s.running { " (still running)" } else { "" })),
            outcome: s
                .outcome
                .as_ref()
                .map(|o| format!("{} {}", if o.ok { "OK:" } else { "Failed:" }, o.message)),
            details: s.outcome.map(|o| o.details).unwrap_or_default(),
            log: s.log,
        };
        let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).ok();
        Ok(crate::bugreport::text(&facts, home.as_deref(), user.as_deref()))
    })
    .await
}

/// Copies of a mod list's saved games, newest first.
#[tauri::command]
pub async fn list_save_copies(
    instances: State<'_, Instances>,
    id: String,
) -> Result<Vec<crate::instance::saves::SaveCopy>, String> {
    let i = instances.inner().clone();
    blocking(move || Ok(crate::instance::saves::list(&open_instance(&i, &id)?))).await
}

/// Put a copy of the saved games back. The current ones are copied first.
#[tauri::command]
pub async fn restore_save_copy(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
    copy: String,
) -> Result<(), String> {
    refuse_while_playing(&games, &instances, &id)?;
    let busy = jobs.snapshot();
    if busy.running && busy.instance == id {
        return Err("This mod list is being changed. Wait for that to finish.".into());
    }
    let i = instances.inner().clone();
    blocking(move || crate::instance::saves::restore(&open_instance(&i, &id)?, &copy)).await
}

/// What deleting a mod list would remove. Changes nothing.
#[tauri::command]
pub async fn delete_plan(
    instances: State<'_, Instances>,
    id: String,
) -> Result<crate::instance::delete::DeletePlan, String> {
    let i = instances.inner().clone();
    blocking(move || crate::instance::delete::plan(&i.store, &open_instance(&i, &id)?)).await
}

/// Deletes a mod list's files for good. The user has confirmed it twice.
#[tauri::command]
pub async fn delete_instance(
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    id: String,
) -> Result<(), String> {
    games.refuse_if_running(&id)?;
    let busy = jobs.snapshot();
    if busy.running && busy.instance == id {
        return Err("This mod list is being changed. Wait for that to finish.".into());
    }
    let i = instances.inner().clone();
    blocking(move || crate::instance::delete::delete(&i.store, &open_instance(&i, &id)?)).await
}

fn open_instance(instances: &Instances, id: &str) -> Result<Instance, String> {
    let found = instances.store.list().into_iter().find(|l| l.id == id);
    let found = found.ok_or("That mod list isn't here any more.")?;
    match (found.instance, found.problem) {
        (Some(inst), None) => Ok(inst),
        (_, problem) => Err(problem.unwrap_or_else(|| "That mod list can't be opened.".into())),
    }
}

// ------------------------------------------------------------ unfinished

/// Portable setups that were stopped partway and can be continued.
#[tauri::command]
pub async fn list_unfinished(instances: State<'_, Instances>) -> Result<Vec<Unfinished>, String> {
    let i = instances.inner().clone();
    blocking(move || Ok(resume::list(&i.store))).await
}

/// Deletes what an unfinished setup made. The UI asks first.
#[tauri::command]
pub async fn delete_unfinished(instances: State<'_, Instances>, path: String) -> Result<(), String> {
    let i = instances.inner().clone();
    blocking(move || resume::delete(&i.store, &PathBuf::from(path))).await
}

/// The same mod list, or two that use the same OpenMW settings.
fn shares_settings(instances: &Instances, a: &str, b: &str) -> bool {
    a == b
        || match (open_instance(instances, a), open_instance(instances, b)) {
            (Ok(a), Ok(b)) => a.paths().config == b.paths().config,
            _ => false,
        }
}

/// Settings mustn't change under a running game.
fn refuse_while_playing(games: &Games, instances: &Instances, id: &str) -> Result<(), String> {
    let s = games.snapshot();
    if s.running && shares_settings(instances, id, &s.instance) {
        return Err("The game is running. Close it first.".into());
    }
    Ok(())
}

// ------------------------------------------------------------ configure

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureState {
    /// `None` if there are no settings to check yet.
    pub report: Option<CheckReport>,
    pub config_dir: PathBuf,
    pub has_settings: bool,
    pub backups: Vec<backup::Backup>,
    /// Portable only: starts the game without this app.
    pub launcher: Option<PathBuf>,
    /// MOMW Configurator's customization files that Configure also applies.
    pub customizations: Vec<configure::custom::CustomFile>,
    /// The version Configure uses. `None`: the newest one.
    pub list_version: Option<String>,
}

fn configure_state(inst: &Instance) -> ConfigureState {
    let config_dir = inst.paths().config;
    let has_settings = config_dir.join("openmw.cfg").is_file();
    ConfigureState {
        report: check_any(inst).ok().filter(|_| has_settings),
        has_settings,
        config_dir,
        backups: backup::list(inst),
        launcher: launcher::write(inst).ok().flatten(),
        customizations: configure::custom::check(inst),
        list_version: saved::for_configure(inst).map(|s| s.version),
    }
}

/// A list's OpenMW settings: whether they exist, the check report, and earlier settings that can be put back.
#[tauri::command]
pub async fn get_configure(instances: State<'_, Instances>, id: String) -> Result<ConfigureState, String> {
    let i = instances.inner().clone();
    blocking(move || Ok(configure_state(&open_instance(&i, &id)?))).await
}

// ------------------------------------------------------------ play

/// Whether the game is running, and for which list.
#[tauri::command]
pub fn get_play(games: State<'_, Games>) -> play::Snapshot {
    games.snapshot()
}

/// Starts the game and returns. Emits `play-changed` when it closes.
#[tauri::command]
pub async fn start_play(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    games: State<'_, Games>,
    instances: State<'_, Instances>,
    locations: State<'_, LocationStore>,
    id: String,
    anyway: bool,
) -> Result<(), String> {
    let (jobs, games, i) = (jobs.inner().clone(), games.inner().clone(), instances.inner().clone());
    let os = locations.os();
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let busy = jobs.snapshot();
        if busy.running
            && (busy.instance == id
                || (busy.kind == Some(Kind::Configure) && shares_settings(&i, &id, &busy.instance)))
        {
            return Err(
                "This mod list or OpenMW's settings are being changed. Wait for that to finish.".into()
            );
        }
        let report = check_any(&inst)?;
        if report.inactive {
            return Err("OpenMW isn't set up for this mod list now. Run Configure first.".into());
        }
        if skip::is_pending(&inst) {
            return Err("You changed which mods are on. Run Configure first.".into());
        }
        if !anyway && !report.ok() {
            return Err("The check found problems. Fix them first, or choose to play anyway.".into());
        }
        runnable::engine(&inst)?;
        let _ = launcher::write(&inst);
        let dirs = openmw_dirs(&app, os)?;
        games.start(&id)?;
        let session = play::start(&inst, &[dirs.config, dirs.user_data]).inspect_err(|_| games.end(None))?;
        let _ = app.emit("play-changed", games.snapshot());
        std::thread::spawn(move || {
            games.end(session.finish(&inst).ok());
            let _ = app.emit("play-changed", games.snapshot());
        });
        Ok(())
    })
    .await
}

/// Takes missing files out of the list's load order.
#[tauri::command]
pub async fn leave_out_missing(
    games: State<'_, Games>,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    id: String,
) -> Result<ConfigureState, String> {
    refuse_while_playing(&games, &instances, &id)?;
    let (jobs, i) = (jobs.inner().clone(), instances.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let _running = jobs.start(&id, Kind::Configure)?;
        configure::leave_out_missing(&inst)?;
        Ok(configure_state(&inst))
    })
    .await
}

/// Puts back OpenMW settings from before an earlier Configure.
#[tauri::command]
pub async fn restore_settings(
    games: State<'_, Games>,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    id: String,
    backup_id: String,
) -> Result<ConfigureState, String> {
    refuse_while_playing(&games, &instances, &id)?;
    let (jobs, i) = (jobs.inner().clone(), instances.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let _running = jobs.start(&id, Kind::Configure)?;
        backup::restore(&inst, &backup_id)?;
        // It may not pass the check; the screen shows why.
        let _ = configure::finish(&inst);
        Ok(configure_state(&inst))
    })
    .await
}

/// Starts MOMW Configurator and returns at once. Emits `install-progress`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_configure(
    app: AppHandle,
    games: State<'_, Games>,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
    navmesh: bool,
    confirmed: bool,
) -> Result<(), String> {
    refuse_while_playing(&games, &instances, &id)?;
    let (jobs, instances, packs) = (jobs.inner().clone(), instances.inner().clone(), packs.inner().clone());
    let inst = open_instance(&instances, &id)?;
    // Standard lists change OpenMW's own settings, so the user agrees first.
    if inst.root.is_none() && !confirmed {
        return Err("Agree to change your OpenMW settings first.".into());
    }
    if !lists::is_slug(&inst.record.mod_list) {
        return Err("This folder doesn't have a valid mod list name.".into());
    }
    let running = jobs.start(&id, Kind::Configure)?;
    let _ = app.emit("install-progress", jobs.snapshot());
    tauri::async_runtime::spawn_blocking(move || {
        let mut changed = |s: Snapshot| {
            let _ = app.emit("install-progress", s);
        };
        let pack = packs.current().map(|p| p.dir);
        let go = || {
            let mut inst = inst;
            if inst.root.is_some() && inst.record.paths.tools.is_none() {
                let pack = pack.as_ref().ok_or("Add the Tools Pack first.")?;
                jobs.update(|s| {
                    s.preparing = Some("Copying the modding tools into your portable folder…".into())
                });
                changed(jobs.snapshot());
                inst = create::add_tools(&instances.store, &inst, pack, jobs.stop_flag(), &mut |_| {})?;
                jobs.update(|s| s.preparing = None);
            }
            jobs.update(|s| s.preparing = Some("Copying your saved games first…".into()));
            changed(jobs.snapshot());
            crate::instance::saves::copy(&inst, "Configure")?;
            jobs.update(|s| s.preparing = None);
            let none = PathBuf::new();
            let pack_dir = pack.as_ref().unwrap_or(&none);
            runnable::tools(&inst, &packs.platform, packs.current().as_ref())?;
            // The list as it was for the mods that are there.
            let saved = saved::for_configure(&inst).or_else(|| saved::catch_up(&inst));
            let skip = skip_plan_with(&inst, || match &saved {
                Some(s) => s.mods(),
                None => lists::mods(&inst.record.mod_list),
            })?;
            let req = configure::Request {
                inst: &inst,
                platform: &packs.platform,
                pack_dir,
                navmesh,
                skip: skip.as_ref(),
                saved: saved.as_ref(),
            };
            let mut out = configure::run(&jobs, &req, &mut changed)?;
            // Without a saved copy, the newest version of the list was used.
            // Not after Stop: there is nothing to explain.
            let stopped = jobs.stop_flag().load(Ordering::SeqCst);
            let newest = saved.is_none() && !out.ok && !stopped;
            if let Some(have) = update::installed(&inst).filter(|_| newest) {
                let latest = lists::latest().map(|(v, _)| v).unwrap_or_default();
                if update::status(&inst, &have, &latest, true) == update::Status::Available {
                    out.message += "\nThis mod list has a newer version, and the app has no saved copy of the one you installed, so Configure used the newest. On the Install screen, choose Get details and then Install. Then run Configure again.";
                }
            }
            Ok(out)
        };
        let outcome: Result<Outcome, String> = go();
        let outcome =
            outcome.unwrap_or_else(|message| Outcome { ok: false, message, details: String::new() });
        jobs.update(|s| s.outcome = Some(outcome));
        drop(running);
        changed(jobs.snapshot());
    });
    Ok(())
}

/// Adds a Portable folder to the app, for example after it was moved or copied.
#[tauri::command]
pub async fn open_portable(instances: State<'_, Instances>, path: String) -> Result<Instance, String> {
    let i = instances.inner().clone();
    blocking(move || i.store.open_portable(&PathBuf::from(path))).await
}

/// The Tools Pack's 7-Zip. Empty without a Tools Pack.
fn seven_zip(packs: &PackStore) -> PathBuf {
    let spec = packs.platform.tool_layout().into_iter().find(|s| s.role == ToolRole::SevenZip);
    match (packs.current(), spec) {
        (Some(pack), Some(spec)) => spec.rel_path.split('/').fold(pack.dir, |acc, c| acc.join(c)),
        _ => PathBuf::new(),
    }
}

fn portable_sources(
    locations: &LocationStore,
    seven_zip: &std::path::Path,
    download: Option<(String, String)>,
) -> Result<(EngineChoice, Morrowind), String> {
    let Some((file, program)) = download else {
        let (engine, game) = copy_sources(locations)?;
        return Ok((EngineChoice::Folder(engine), game));
    };
    let d = Download::open(&PathBuf::from(file), locations.os(), seven_zip)?;
    Ok((EngineChoice::Download(d, program), saved_morrowind(locations)?))
}

// ------------------------------------------------------------ install

/// How the current or last task is going.
#[tauri::command]
pub fn get_install(jobs: State<'_, Jobs>) -> Snapshot {
    jobs.snapshot()
}

/// Stops the running task.
#[tauri::command]
pub fn stop_install(app: AppHandle, jobs: State<'_, Jobs>) {
    jobs.stop();
    let _ = app.emit("install-progress", jobs.snapshot());
}

/// Starts a run and returns at once. Emits `install-progress` events.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_install(
    app: AppHandle,
    games: State<'_, Games>,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    nexus: State<'_, Nexus>,
    packs: State<'_, PackStore>,
    id: String,
    kind: Kind,
    confirmed: bool,
) -> Result<(), String> {
    games.refuse_if_running(&id)?;
    let (jobs, instances) = (jobs.inner().clone(), instances.inner().clone());
    let (nexus, packs) = (nexus.inner().clone(), packs.inner().clone());
    if !matches!(kind, Kind::Details | Kind::Install) {
        return Err("Use the screen for this.".into());
    }
    if kind == Kind::Install && !confirmed && update::installed(&open_instance(&instances, &id)?).is_some() {
        return Err("Read the warning about your saved games first.".into());
    }
    let running = jobs.start(&id, kind)?;
    let _ = app.emit("install-progress", jobs.snapshot());
    tauri::async_runtime::spawn_blocking(move || {
        let mut changed = |s: Snapshot| {
            let _ = app.emit("install-progress", s);
        };
        let mut open = |url: &str| {
            let _ = app.opener().open_url(url, None::<&str>);
        };
        let result = install(&jobs, &instances, &nexus, &packs, &id, kind, &mut changed, &mut open);
        let outcome = result.unwrap_or_else(|message| Outcome { ok: false, message, details: String::new() });
        jobs.update(|s| s.outcome = Some(outcome));
        drop(running);
        changed(jobs.snapshot());
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn install(
    jobs: &Jobs,
    instances: &Instances,
    nexus: &Nexus,
    packs: &PackStore,
    id: &str,
    kind: Kind,
    changed: &mut dyn FnMut(Snapshot),
    open: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let mut preparing = |jobs: &Jobs, text: &str| {
        jobs.update(|s| s.preparing = Some(text.into()));
        changed(jobs.snapshot());
    };
    let mut inst = open_instance(instances, id)?;
    let list = inst.record.mod_list.clone();
    if !lists::is_slug(&list) {
        return Err("This folder doesn't have a valid mod list name.".into());
    }
    let pack = packs.current().map(|p| p.dir);
    if inst.root.is_some() && inst.record.paths.tools.is_none() {
        let pack = pack.as_ref().ok_or("Add the Tools Pack first.")?;
        preparing(jobs, "Copying the modding tools into your portable folder…");
        inst = create::add_tools(&instances.store, &inst, pack, jobs.stop_flag(), &mut |_| {})?;
    }
    preparing(jobs, "Checking your Nexus account…");
    let key = nexus.key()?.ok_or("Sign in on the Nexus account screen first.")?;
    let account = nexus.status(false);
    let account = account.account.ok_or(account.problem.unwrap_or("Sign in again.".into()))?;
    let names = match (kind, account.premium) {
        (Kind::Install, false) => match saved::for_install(&inst) {
            Some(s) => lists::parse_names(&s.mods),
            None => lists::nexus_names(&list),
        },
        _ => Default::default(),
    };
    let none = PathBuf::new();
    let pack = pack.as_ref().unwrap_or(&none);
    let umo = Umo::for_instance(&inst, &packs.platform, pack);
    if !inst.tool(&packs.platform, pack, ToolRole::Umo).is_file() {
        return Err("The modding tools are missing. Add the Tools Pack again.".into());
    }
    runnable::tools(&inst, &packs.platform, packs.current().as_ref())?;
    if jobs.stop_flag().load(Ordering::SeqCst) {
        return Err("Stopped.".into());
    }
    let mod_names = if kind == Kind::Install { mod_names(&inst) } else { Default::default() };
    // An update can change what the saved games need.
    if kind == Kind::Install && update::installed(&inst).is_some() {
        preparing(jobs, "Copying your saved games first…");
        crate::instance::saves::copy(&inst, "Update")?;
    }
    let store = shared_store(jobs.data_dir(), &inst).filter(|_| kind == Kind::Install);
    let mut taken = 0;
    if let Some(store) = &store {
        preparing(jobs, "Looking for these downloads in the shared folder…");
        if let Some(r) = Records::ask(&umo, &list) {
            let t = archives::take(store, &umo.cache_dir(), &|m, s| r.wants(m, s), jobs.stop_flag());
            taken = t.linked + t.copied;
        }
    }
    jobs.update(|s| s.preparing = None);
    let skip = skip_plan(&inst)?;
    if kind == Kind::Install {
        import::clear_unfinished(&inst, &umo);
    }
    let req = install::Request {
        kind,
        umo: &umo,
        key: &key,
        mod_list: &list,
        beta: inst.record.beta,
        premium: account.premium,
        names,
        track: true,
        mod_names,
        skip: skip.as_ref(),
    };
    if kind == Kind::Install {
        check_space(&inst, &req)?;
    }
    // Before umo, so a version that appears meanwhile isn't missed.
    let details = kind == Kind::Details;
    let copy = if details && saved::can_save(&inst) { lists::fetch(&list).ok() } else { None };
    let site = || lists::latest().ok().map(|(v, _)| v);
    let version = if details { copy.as_ref().map(|c| c.version.clone()).or_else(site) } else { None };
    let mut result = install::run_for(&inst, version, jobs, &req, changed, open);
    if let (Some(copy), true) = (&copy, result.as_ref().is_ok_and(|o| o.ok)) {
        // If the site changed meanwhile, umo may have got the newer version.
        if site().is_some_and(|v| v == copy.version) {
            // Without it, Configure uses the newest version, as before.
            let _ = saved::keep_details(&inst, copy);
        }
    }
    if umo.holds(&key) {
        return Err("umo saved your Nexus key in this mod list's folder. Don't share the folder, and cancel the key on the Nexus website.".into());
    }
    // Also after Stop or a failure: what was downloaded is still good.
    if let Some(store) = &store {
        let given = archives::give(store, &umo.cache_dir(), false, &AtomicBool::new(false));
        if let Ok(out) = &mut result {
            out.message += &shared_note(taken, &given);
        }
    }
    result
}

/// Where umo usually keeps its records and downloads, if they are there.
#[tauri::command]
pub fn find_umo_cache(app: AppHandle, packs: State<'_, PackStore>) -> Option<String> {
    let windows = packs.platform.os == Os::Windows;
    let base = if windows { app.path().local_data_dir() } else { app.path().cache_dir() };
    import::usual_cache(&base.ok()?, windows).map(|p| p.to_string_lossy().into_owned())
}

/// What could be imported from a setup made with umo. Changes nothing.
#[tauri::command]
pub async fn inspect_import(
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
    mods: Option<PathBuf>,
    cache: Option<PathBuf>,
) -> Result<import::Found, String> {
    if jobs.is_running() {
        return Err("Something is already running. Wait for it to finish.".into());
    }
    let (i, packs) = (instances.inner().clone(), packs.inner().clone());
    blocking(move || {
        let inst = open_instance(&i, &id)?;
        let umo = instance_umo(&inst, &packs);
        import::inspect(&inst, &umo, mods.as_deref(), cache.as_deref(), &same_drive)
    })
    .await
}

/// Starts an import and returns at once. Emits `install-progress` events.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_import(
    app: AppHandle,
    games: State<'_, Games>,
    jobs: State<'_, Jobs>,
    instances: State<'_, Instances>,
    packs: State<'_, PackStore>,
    id: String,
    mods: Option<PathBuf>,
    cache: Option<PathBuf>,
) -> Result<(), String> {
    games.refuse_if_running(&id)?;
    let (jobs, instances, packs) = (jobs.inner().clone(), instances.inner().clone(), packs.inner().clone());
    let running = jobs.start(&id, Kind::Import)?;
    jobs.update(|s| s.preparing = Some("Looking at your setup…".into()));
    let _ = app.emit("install-progress", jobs.snapshot());
    tauri::async_runtime::spawn_blocking(move || {
        let result = open_instance(&instances, &id).and_then(|inst| {
            let umo = instance_umo(&inst, &packs);
            let mut last: Option<std::time::Instant> = None;
            import::run(&inst, &umo, mods.as_deref(), cache.as_deref(), jobs.stop_flag(), &mut |p| {
                jobs.update(|s| {
                    s.preparing = Some("Copying your setup…".into());
                    s.copy = Some(p);
                });
                if last.is_none_or(|t| t.elapsed().as_millis() >= 300) {
                    last = Some(std::time::Instant::now());
                    let _ = app.emit("install-progress", jobs.snapshot());
                }
            })
        });
        let (ok, message) = match result {
            Ok(f) => (true, import_message(&f)),
            Err(e) => (false, e),
        };
        jobs.update(|s| s.outcome = Some(Outcome { ok, message, details: String::new() }));
        drop(running);
        let _ = app.emit("install-progress", jobs.snapshot());
    });
    Ok(())
}

fn import_message(f: &import::Found) -> String {
    let count = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    format!(
        "Imported {} and {}. Your original folders weren't changed. Next, get the list's details, then install what is left.",
        count(f.mods, "finished mod"),
        count(f.downloads, "download")
    )
}

/// The shared downloads folder, if this list uses it.
fn shared_store(data_dir: &std::path::Path, inst: &Instance) -> Option<PathBuf> {
    let s = settings::load(data_dir);
    let store = s.shared_downloads?;
    (inst.record.mode == Mode::Standard || s.share_portable).then_some(store)
}

fn shared_note(taken: usize, given: &archives::Given) -> String {
    let files = |n: usize| if n == 1 { "1 download".to_string() } else { format!("{n} downloads") };
    let mut out = String::new();
    if taken > 0 {
        out += &format!("\n{} came from the shared folder.", files(taken));
    }
    if given.added > 0 {
        out += &format!("\n{} added to the shared folder.", files(given.added));
    }
    if given.elsewhere > 0 {
        out += &format!(
            "\n{} couldn't be shared: this mod list is on another drive than the shared folder.",
            files(given.elsewhere)
        );
    }
    out
}

/// Stop before installing if the rest of the mods won't fit.
fn check_space(inst: &crate::instance::Instance, req: &install::Request<'_>) -> Result<(), String> {
    let Some(sizes) = install::read_sizes(req) else { return Ok(()) };
    let p = inst.paths();
    let have = (crate::downloads::folder_bytes(&p.downloads), crate::downloads::folder_bytes(&p.mods));
    let free = |d: &std::path::Path| crate::instance::create::free_space(d).unwrap_or(u64::MAX);
    let free = (free(&p.downloads), free(&p.mods));
    let want = (sizes.download_bytes, sizes.mods_bytes);
    match crate::downloads::space_problem(want, have, free, same_drive(&p.downloads, &p.mods)) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// Whether two folders are on the same drive.
fn same_drive(a: &std::path::Path, b: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return x.dev() == y.dev();
        }
    }
    let root = |p: &std::path::Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
    root(a) == root(b)
}

/// Look inside a downloaded OpenMW without extracting it.
#[tauri::command]
pub async fn inspect_engine_download(
    locations: State<'_, LocationStore>,
    packs: State<'_, PackStore>,
    path: String,
) -> Result<DownloadInfo, String> {
    let os = locations.os();
    let tool = seven_zip(&packs);
    blocking(move || Ok(Download::open(&PathBuf::from(path), os, &tool)?.info())).await
}

/// The mod lists on Modding-OpenMW.com.
#[tauri::command]
pub async fn get_mod_lists() -> Result<Vec<ModList>, String> {
    blocking(lists::all).await
}

/// How many mods a mod list has.
#[tauri::command]
pub async fn count_mods(slug: String) -> Result<usize, String> {
    blocking(move || lists::mod_count(&slug)).await
}

/// Where a new Standard list's files would go, and the free space there. Changes nothing.
#[tauri::command]
pub async fn plan_standard(
    app: AppHandle,
    instances: State<'_, Instances>,
    locations: State<'_, LocationStore>,
    path: String,
) -> Result<StandardPlan, String> {
    let i = instances.inner().clone();
    let locations = locations.inner().clone();
    blocking(move || {
        let (engine, game) = copy_sources(&locations)?;
        let dirs = openmw_dirs(&app, locations.os())?;
        standard::plan(&i.store, &PathBuf::from(path), &engine, &game, &dirs)
    })
    .await
}

/// Creates a Standard list that uses the saved Morrowind and OpenMW.
#[tauri::command]
pub async fn create_standard(
    app: AppHandle,
    instances: State<'_, Instances>,
    locations: State<'_, LocationStore>,
    path: String,
    name: String,
    mod_list: String,
) -> Result<Instance, String> {
    let i = instances.inner().clone();
    let locations = locations.inner().clone();
    if i.busy.swap(true, Ordering::SeqCst) {
        return Err("Another mod list is being created.".into());
    }
    let guard = CopyGuard(i.busy.clone());
    blocking(move || {
        let _guard = guard;
        if !lists::is_slug(&mod_list) {
            return Err("Choose a mod list first.".into());
        }
        let (engine, game) = copy_sources(&locations)?;
        let dirs = openmw_dirs(&app, locations.os())?;
        standard::create(&i.store, &PathBuf::from(path), &name, &mod_list, &engine, &game, dirs)
    })
    .await
}

/// What a new Portable folder would hold, and the space it needs. Changes nothing.
#[tauri::command]
pub async fn plan_portable(
    packs: State<'_, PackStore>,
    locations: State<'_, LocationStore>,
    path: String,
    download: Option<(String, String)>,
) -> Result<Plan, String> {
    let locations = locations.inner().clone();
    let tools = packs.current().ok_or("Add the Tools Pack first.")?.dir;
    let seven_zip = seven_zip(&packs);
    blocking(move || {
        let (engine, game) = portable_sources(&locations, &seven_zip, download)?;
        create::plan(&PathBuf::from(path), &engine, &game, &tools, locations.os())
    })
    .await
}

/// Build the new folder from the games. Emits `portable-progress` events.
#[tauri::command]
pub async fn create_portable(
    app: AppHandle,
    instances: State<'_, Instances>,
    locations: State<'_, LocationStore>,
    packs: State<'_, PackStore>,
    path: String,
    name: String,
    mod_list: String,
    folders: Vec<String>,
    download: Option<(String, String)>,
    resume: bool,
) -> Result<Instance, String> {
    let i = instances.inner().clone();
    let locations = locations.inner().clone();
    let tools = packs.current().ok_or("Add the Tools Pack first.")?.dir;
    let seven_zip = seven_zip(&packs);
    if i.busy.swap(true, Ordering::SeqCst) {
        return Err("A copy is already running.".into());
    }
    let guard = CopyGuard(i.busy.clone());
    i.cancel.store(false, Ordering::SeqCst);
    blocking(move || {
        let _guard = guard;
        if !lists::is_slug(&mod_list) {
            return Err("Choose a mod list first.".into());
        }
        let (engine, game) = portable_sources(&locations, &seven_zip, download)?;
        let req = create::Request {
            target: &PathBuf::from(path),
            name: &name,
            mod_list: &mod_list,
            engine: &engine,
            morrowind: &game,
            tools: &tools,
            folders: &folders,
            os: locations.os(),
            resume,
        };
        create::create(&i.store, &req, &i.cancel, &mut |p| {
            let _ = app.emit("portable-progress", p);
        })
    })
    .await
}

/// Stops creating a Portable folder.
#[tauri::command]
pub fn cancel_portable(instances: State<'_, Instances>) {
    instances.cancel.store(true, Ordering::SeqCst);
}
