// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface PlatformInfo {
  os: "windows" | "macos" | "linux";
  osName: string;
  archiveFileName: string;
  downloadPage: string;
  supportError: string | null;
  supportNotes: string[];
}

export interface Component {
  name: string;
  version: string;
}

export interface InstalledPack {
  version: string;
  dir: string;
  installedAt: number;
  sourceFile: string;
  components: Component[];
  /** The user's own folder, used where it is. Never changed or deleted. */
  inPlace: boolean;
}

/** The app's own settings. */
export interface Settings {
  defaultFolder: string | null;
  checkOnStart: boolean;
  /** Look for a new version of this app when it opens. */
  checkAppOnStart: boolean;
  /** Folder of downloads shared by mod lists. null: off. */
  sharedDownloads: string | null;
  /** Portable lists share too. */
  sharePortable: boolean;
}

export interface SharedDownloads {
  /** null while sharing is off. */
  store: { files: number; bytes: number; unusedFiles: number; unusedBytes: number } | null;
  /** Space taken by separate copies of the same download. */
  duplicates: number;
}

export interface Deleted {
  /** Space really freed. */
  bytes: number;
  /** Removed from the list, but still in the shared folder or another list. */
  shared: number;
  failed: number;
}

/** A newer version of this app. */
export interface AppOffer {
  version: string;
  current: string;
  page: string;
  bytes: number;
  /** Why the app can't update itself, if so. */
  byHand: string | null;
}

export interface AppInfo {
  version: string;
  dataDir: string;
}

export interface PackStatus {
  current: InstalledPack | null;
  installed: InstalledPack[];
}

export interface FoundArchive {
  path: string;
  fileName: string;
  size: number;
  modified: number;
}

export type Compatibility = "tested" | "supported-untested" | "newer-untested" | "too-old" | "unknown";

export interface InspectResult {
  archivePath: string;
  fileName: string;
  packVersion: string | null;
  components: Component[];
  compatibility: Compatibility;
  fileCount: number;
  totalBytes: number;
  errors: string[];
  warnings: string[];
  canInstall: boolean;
  alreadyInstalled: boolean;
  /** A folder to use where it is, not a downloaded file. */
  isFolder: boolean;
}

export interface InstallProgress {
  phase: "checking" | "extracting" | "finishing";
  doneBytes: number;
  totalBytes: number;
  currentFile: string;
}

export interface ToolCheck {
  tool: string;
  ok: boolean;
  detail: string;
}

export interface SmokeReport {
  checks: ToolCheck[];
  elevated: boolean;
}

export interface Morrowind {
  dir: string;
  dataFiles: string;
  ini: string;
  warnings: string[];
}

/** OpenMW, or a fork of it, found in a folder. */
export interface EngineInfo {
  dir: string;
  name: string;
  programs: string[];
  version: string | null;
  warnings: string[];
}

export interface SavedEngine {
  id: string;
  name: string;
  dir: string;
  program: string;
  version: string | null;
  managed: boolean;
  warnings: string[];
  /** The downloaded file it was unpacked from. */
  source: string | null;
  /** The app unpacked it, so its files can be deleted. */
  deletable: boolean;
}

export interface EngineDeleteInfo {
  dir: string;
  bytes: number;
  /** False for the user's own folders: they're only taken off the list. */
  files: boolean;
  /** Mod lists that use it. It can't be deleted while there are any. */
  usedBy: string[];
}

export interface Locations {
  morrowind: Morrowind | null;
  engines: SavedEngine[];
  engine: string | null;
}

export interface FoundGames {
  morrowind: Morrowind[];
  engines: EngineInfo[];
}

export interface OpenmwDownload {
  page: string;
  steps: string[];
}

export interface EngineImportProgress {
  doneBytes: number;
  totalBytes: number;
}

export interface ListedInstance {
  id: string;
  name: string;
  mode: "standard" | "portable";
  root: string | null;
  folder: string | null;
  problem: string | null;
  /** What is left to do. */
  next: "install" | "configure" | "play";
  /** Standard only: OpenMW's shared settings are for this one. */
  active: boolean;
  installedVersion: string | null;
  saves: string | null;
}

/** A copy of a mod list's saved games. */
export interface SaveCopy {
  id: string;
  madeAt: number;
  files: number;
  bytes: number;
  /** What it was made before: "Configure", "Update" or putting back a copy. */
  reason: string;
}

/** What deleting a mod list would remove. */
export interface DeletePlan {
  paths: string[];
  bytes: number;
  /** Removed too, if nothing else is left in it. */
  folder: string | null;
  saves: boolean;
  active: boolean;
}

/** What OpenMW-Validator said. */
export interface Found {
  files: number;
  plugins: number;
  /** `minor`: the game still works. */
  groups: { title: string; minor: boolean; items: string[] }[];
}

/** A mod the user added to a list. */
export interface OwnMod {
  id: string;
  name: string;
  dir: string;
  on: boolean;
  folders: { path: string; on: boolean; plugins: { file: string; use: "off" | "on" | "grass" }[] }[];
  place: { at: "end" | "before" | "after"; key: string };
}

export interface ModChoice {
  key: string;
  name: string;
  category: string;
  page: string;
  off: boolean;
  /** Off, but umo can't leave it out of the download. */
  stillDownloaded: boolean;
  plugins: PluginChoice[];
}

/** One plugin of a list's mod. */
export interface PluginChoice {
  file: string;
  /** Turned off on its own. */
  off: boolean;
  /** The plugins it needs, if it is installed. */
  needs: string[];
}

export interface Storage {
  modsBytes: number;
  downloadsBytes: number;
  /** null: the app can't tell. */
  oldBytes: number | null;
  /** Also in the shared folder or another list: deleting them here frees no space. */
  sharedBytes: number;
}

export interface UpdateInfo {
  id: string;
  status: "current" | "available" | "gone" | "unknown";
  latest: string;
  /** Configure can keep using the installed version. */
  saved: boolean;
}

/** A portable folder that was started but not finished. */
export interface UnfinishedSetup {
  root: string;
  setup: {
    name: string;
    modList: string;
    engine:
      | { kind: "folder"; dir: string; program: string; folders: string[] }
      | { kind: "download"; file: string; bytes: number; program: string };
    morrowind: string;
  };
}

export interface ConfigureState {
  report: CheckReport | null;
  configDir: string;
  hasSettings: boolean;
  backups: { id: string; madeAt: number; files: string[] }[];
  launcher: string | null;
  /** MOMW Configurator's customization files that Configure also applies. */
  customizations: CustomFile[];
  /** The list's version that Configure uses. Null: the newest one. */
  listVersion: string | null;
}

/** A momw-customizations.toml, such as Wraithguard writes. */
export interface CustomFile {
  path: string;
  /** It has changes for this list. */
  applies: boolean;
  adds: number;
  removes: number;
  /** What it adds that isn't there. */
  problems: string[];
}

export interface PlaySnapshot {
  running: boolean;
  instance: string;
  result: {
    ok: boolean;
    message: string;
    problems: string[];
    outside: string[];
    saves: number;
    checked: boolean;
    log: string | null;
  } | null;
}

export interface CheckReport {
  /** Standard only: OpenMW's settings are for something else now. */
  inactive: boolean;
  leaks: string[];
  missingFolders: string[];
  missingFiles: string[];
  /** Plugins that need one that isn't loaded before them. */
  needs: string[];
  notes: string[];
}

export interface PortablePlan {
  engineFileBytes: number;
  folders: { name: string; bytes: number; suggested: boolean; required: boolean }[];
  morrowindBytes: number;
  toolsBytes: number;
  freeBytes: number;
  spareBytes: number;
  errors: string[];
  warnings: string[];
  /** An earlier attempt in this folder would be continued. */
  resumes: boolean;
  doneBytes: number;
}

export interface CopyProgress {
  doneBytes: number;
  totalBytes: number;
  currentFile: string;
}

export interface ModRow {
  name: string;
  stage: "details" | "downloading" | "downloaded" | "extracting" | "extracted" | "settingUp" | "done";
  doneBytes: number;
  totalBytes: number;
  error: string | null;
}

export interface DownloadRow {
  name: string;
  state: "waiting" | "started" | "downloading" | "done";
  doneBytes: number;
  totalBytes: number;
  before: boolean;
}

/** A file that is downloading now. */
export interface ActiveDownload {
  name: string;
  file: string | null;
  doneBytes: number;
  totalBytes: number;
  bytesPerSecond: number | null;
}

/** Told by the files on disk. */
export interface Downloads {
  modsDone: number;
  modsTotal: number;
  doneBytes: number;
  totalBytes: number;
  modsBefore: number;
  partsBefore: number;
  bytesBefore: number;
  bytesPerSecond: number | null;
  restarted: string[];
  rows: DownloadRow[];
  active: ActiveDownload[];
}

export interface InstallSnapshot {
  running: boolean;
  stopping: boolean;
  instance: string;
  kind: "details" | "install" | "configure" | "cleanup" | "import" | null;
  preparing: string | null;
  progress: { phase: string; done: number; total: number };
  mods: ModRow[];
  page: { url: string; name: string | null } | null;
  sizes: { downloadBytes: number; modsBytes: number } | null;
  downloads: Downloads | null;
  log: string[];
  report: CheckReport | null;
  /** Import only. */
  copy: { doneBytes: number; totalBytes: number; currentFile: string } | null;
  outcome: { ok: boolean; message: string; details: string } | null;
}

/** What an import from a setup made with umo would bring. */
export interface ImportFound {
  mods: number;
  modsBytes: number;
  unfinished: number;
  hasRecords: boolean;
  downloads: number;
  downloadsBytes: number;
  doneBytes: number;
  needBytes: number;
  freeBytes: number;
  problem: string | null;
}

export interface ModList {
  slug: string;
  title: string;
  unfinished: boolean;
  page: string;
}

/** A downloaded OpenMW, not extracted yet. */
export interface EngineDownload {
  path: string;
  fileName: string;
  programs: string[];
  totalBytes: number;
}

export interface StandardPlan {
  mods: string;
  downloads: string;
  freeBytes: number;
  errors: string[];
  warnings: string[];
}

export interface NexusStatus {
  signedIn: boolean;
  remembered: boolean;
  account: { name: string; premium: boolean } | null;
  problem: string | null;
  apiKeysPage: string;
}

export const api = {
  /** `again`: the user clicked Try again. */
  nexusStatus: (again = false) => invoke<NexusStatus>("nexus_status", { again }),
  nexusSignIn: () => invoke<NexusStatus>("nexus_sign_in"),
  nexusCancel: () => invoke<void>("nexus_cancel"),
  nexusUseKey: (key: string) => invoke<NexusStatus>("nexus_use_key", { key }),
  nexusSignOut: () => invoke<NexusStatus>("nexus_sign_out"),
  onNexusPage: (cb: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("nexus-page", (e) => cb(e.payload)),
  listInstances: () => invoke<ListedInstance[]>("list_instances"),
  checkInstance: (id: string) => invoke<CheckReport>("check_instance", { id }),
  /** Takes it out of the app; its files stay. */
  forgetInstance: (id: string) => invoke<void>("forget_instance", { id }),
  deletePlan: (id: string) => invoke<DeletePlan>("delete_plan", { id }),
  listSaveCopies: (id: string) => invoke<SaveCopy[]>("list_save_copies", { id }),
  /** Puts a copy back; the current saves are copied first. */
  restoreSaveCopy: (id: string, copy: string) => invoke<void>("restore_save_copy", { id, copy }),
  /** Deletes its files for good. */
  deleteInstance: (id: string) => invoke<void>("delete_instance", { id }),
  openPortable: (path: string) => invoke<unknown>("open_portable", { path }),
  getInstall: () => invoke<InstallSnapshot>("get_install"),
  /** `confirmed`: the user accepted the warning about saved games. */
  startInstall: (id: string, kind: "details" | "install", confirmed: boolean) =>
    invoke<void>("start_install", { id, kind, confirmed }),
  findUmoCache: () => invoke<string | null>("find_umo_cache"),
  inspectImport: (id: string, mods: string | null, cache: string | null) =>
    invoke<ImportFound>("inspect_import", { id, mods, cache }),
  startImport: (id: string, mods: string | null, cache: string | null) =>
    invoke<void>("start_import", { id, mods, cache }),
  validate: (id: string) => invoke<Found>("validate_instance", { id }),
  getOwn: (id: string) => invoke<OwnMod[]>("get_own", { id }),
  addOwn: (id: string, path: string, confirmed: boolean) => invoke<OwnMod>("add_own", { id, path, confirmed }),
  saveOwn: (id: string, mods: OwnMod[], confirmed: boolean) => invoke<void>("save_own", { id, mods, confirmed }),
  removeOwn: (id: string, ownId: string, confirmed: boolean) => invoke<void>("remove_own", { id, ownId, confirmed }),
  getMods: (id: string) => invoke<ModChoice[]>("get_mods", { id }),
  /** `confirmed`: the user accepted the warning about saved games. */
  saveMods: (id: string, off: string[], confirmed: boolean) => invoke<void>("save_mods", { id, off, confirmed }),
  getDownloads: (id: string) => invoke<Downloads | null>("get_downloads", { id }),
  getStorage: (id: string) => invoke<Storage>("get_storage", { id }),
  deleteDownloads: (id: string, onlyOld: boolean) =>
    invoke<Deleted>("delete_downloads", { id, onlyOld }),
  getSharedDownloads: () => invoke<SharedDownloads>("get_shared_downloads"),
  shareDownloadsNow: () =>
    invoke<{ added: number; merged: number; freed: number; elsewhere: number }>("share_downloads_now"),
  deleteUnusedShared: () => invoke<Deleted>("delete_unused_shared"),
  checkUpdates: () => invoke<UpdateInfo[]>("check_updates"),
  stopInstall: () => invoke<void>("stop_install"),
  onInstallRun: (cb: (s: InstallSnapshot) => void): Promise<UnlistenFn> =>
    listen<InstallSnapshot>("install-progress", (e) => cb(e.payload)),
  getModLists: () => invoke<ModList[]>("get_mod_lists"),
  countMods: (slug: string) => invoke<number>("count_mods", { slug }),
  inspectEngineDownload: (path: string) => invoke<EngineDownload>("inspect_engine_download", { path }),
  planStandard: (path: string) => invoke<StandardPlan>("plan_standard", { path }),
  createStandard: (path: string, name: string, modList: string) =>
    invoke<unknown>("create_standard", { path, name, modList }),
  planPortable: (path: string, download: [string, string] | null) =>
    invoke<PortablePlan>("plan_portable", { path, download }),
  createPortable: (
    path: string,
    name: string,
    modList: string,
    folders: string[],
    download: [string, string] | null,
    resume: boolean,
  ) => invoke<unknown>("create_portable", { path, name, modList, folders, download, resume }),
  listUnfinished: () => invoke<UnfinishedSetup[]>("list_unfinished"),
  deleteUnfinished: (path: string) => invoke<void>("delete_unfinished", { path }),
  getConfigure: (id: string) => invoke<ConfigureState>("get_configure", { id }),
  startConfigure: (id: string, navmesh: boolean, confirmed: boolean) =>
    invoke<void>("start_configure", { id, navmesh, confirmed }),
  getPlay: () => invoke<PlaySnapshot>("get_play"),
  startPlay: (id: string, anyway: boolean) => invoke<void>("start_play", { id, anyway }),
  onPlay: (cb: (s: PlaySnapshot) => void): Promise<UnlistenFn> =>
    listen<PlaySnapshot>("play-changed", (e) => cb(e.payload)),
  leaveOutMissing: (id: string) => invoke<ConfigureState>("leave_out_missing", { id }),
  restoreSettings: (id: string, backupId: string) =>
    invoke<ConfigureState>("restore_settings", { id, backupId }),
  cancelPortable: () => invoke<void>("cancel_portable"),
  onPortableProgress: (cb: (p: CopyProgress) => void): Promise<UnlistenFn> =>
    listen<CopyProgress>("portable-progress", (e) => cb(e.payload)),
  getLocations: () => invoke<Locations>("get_locations"),
  getOpenmwDownload: () => invoke<OpenmwDownload>("get_openmw_download"),
  findGames: () => invoke<FoundGames>("find_games"),
  setMorrowind: (path: string) => invoke<Locations>("set_morrowind", { path }),
  inspectEngine: (path: string) => invoke<EngineInfo>("inspect_engine", { path }),
  addEngine: (path: string, program: string, name: string) =>
    invoke<Locations>("add_engine", { path, program, name }),
  useEngine: (id: string) => invoke<Locations>("use_engine", { id }),
  forgetEngine: (id: string) => invoke<Locations>("forget_engine", { id }),
  engineDeletePlan: (id: string) => invoke<EngineDeleteInfo>("engine_delete_plan", { id }),
  deleteEngine: (id: string) => invoke<Locations>("delete_engine", { id }),
  unusedEngines: () => invoke<EngineDeleteInfo[]>("unused_engines"),
  deleteUnusedEngine: (dir: string) => invoke<void>("delete_unused_engine", { dir }),
  importEngine: (path: string, name: string) => invoke<Locations>("import_engine", { path, name }),
  renameEngine: (id: string, name: string) => invoke<Locations>("rename_engine", { id, name }),
  cancelEngineImport: () => invoke<void>("cancel_engine_import"),
  onEngineImportProgress: (cb: (p: EngineImportProgress) => void): Promise<UnlistenFn> =>
    listen<EngineImportProgress>("engine-import-progress", (e) => cb(e.payload)),
  getPlatform: () => invoke<PlatformInfo>("get_platform"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  checkAppUpdate: (asked: boolean) => invoke<AppOffer | null>("check_app_update", { asked }),
  skipAppUpdate: (version: string) => invoke<void>("skip_app_update", { version }),
  installAppUpdate: (version: string) => invoke<void>("install_app_update", { version }),
  stopAppUpdate: () => invoke<void>("stop_app_update"),
  getPackStatus: () => invoke<PackStatus>("get_pack_status"),
  findDownloadedPack: () => invoke<FoundArchive | null>("find_downloaded_pack"),
  getDownloadsDir: () => invoke<string | null>("get_downloads_dir"),
  findDownloadedOpenmw: () => invoke<FoundArchive | null>("find_downloaded_openmw"),
  /** Versions, system and the last task, with personal details taken out. */
  bugReport: () => invoke<string>("bug_report"),
  inspectPackArchive: (path: string) => invoke<InspectResult>("inspect_pack_archive", { path }),
  installPackArchive: (path: string) => invoke<InstalledPack>("install_pack_archive", { path }),
  cancelPackInstall: () => invoke<void>("cancel_pack_install"),
  setCurrentPack: (version: string) => invoke<void>("set_current_pack", { version }),
  removePack: (version: string) => invoke<void>("remove_pack", { version }),
  runPackSmokeTest: () => invoke<SmokeReport>("run_pack_smoke_test"),
  onInstallProgress: (cb: (p: InstallProgress) => void): Promise<UnlistenFn> =>
    listen<InstallProgress>("pack-install-progress", (e) => cb(e.payload)),
};

/** Commands reject with a plain string; normalise anything else. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

/** Always in MB, so speeds are easy to compare. */
export function formatSpeed(bytesPerSecond: number | null): string {
  if (bytesPerSecond === null) return "Measuring…";
  const mb = bytesPerSecond / (1024 * 1024);
  if (bytesPerSecond > 0 && mb < 0.01) return "under 0.01 MB/s";
  return `${mb.toFixed(mb < 10 ? 2 : 1)} MB/s`;
}

export function formatAge(unixSecs: number): string {
  const s = Math.max(0, Date.now() / 1000 - unixSecs);
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400 * 2) return `${Math.round(s / 3600)} h ago`;
  return new Date(unixSecs * 1000).toLocaleDateString();
}

export const compatLabel: Record<Compatibility, string> = {
  tested: "Tested",
  "supported-untested": "Supported, not fully tested",
  "newer-untested": "Newer than tested",
  "too-old": "Too old",
  unknown: "Unknown version",
};
