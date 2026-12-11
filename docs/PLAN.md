# MOMW Tools GUI — Development Plan

_Status: v0.3 (M1+M2 implemented) · 2026-12-02 · based on MOMW Tools Pack 1.60 (umo 0.11.4, MOMW Configurator 1.28)_

## 0. Decisions log

| # | Decision | Status |
|---|---|---|
| D1 | Stack: **Tauri 2** | Decided 2026-12-02 |
| D2 | `nxm://` handler: **GUI takes ownership for the duration of an install, then restores whatever app held it before** (see §4.3) | Decided 2026-12-02 |
| D3 | Pack acquisition: **no automatic download.** The GUI links to the official download page, the user downloads the archive for their platform, then selects it with a Browse button and the GUI extracts and installs it (§4.1) | Decided 2026-12-02 (replaces "release versions only", which was blocked by releases stopping at 1.49) |
| D4 | Customizations editor: **after the base app works correctly** (post-v1) | Decided 2026-12-02 |
| D5 | **Standalone project**, not coordinated with the MOMW team. Their tools are treated as a third-party interface we don't control | Decided 2026-12-02 |
| D6 | **Instances:** every installed modlist has its own instance record holding all its paths; instances are **Standard** or **Portable** (§4.6). The instance model is part of M3 | Decided 2026-12-02 |

## 1. Goal

A single cross-platform desktop app (Windows, macOS, Linux incl. Steam Deck, amd64 + arm64) that takes a user from nothing to a configured, playable Modding-OpenMW.com (MOMW) mod list without opening a terminal. It does this by **driving the official MOMW Tools Pack**, not by re-implementing it.

Hard requirement: the GUI ships **without** the Tools Pack. On first run (and whenever the user wants to update) it sends the user to the official download page, then imports the archive they downloaded: it checks the archive, extracts it and sets it up for their OS and CPU architecture.

## 2. What the Tools Pack contains (findings)

| Tool | Role in the GUI | How it is driven |
|---|---|---|
| **umo** (0.11.4, Python/Nuitka) | Downloads, extracts and patches every mod in a list | CLI subcommands; has a hidden JSON progress mode (see §4.2) |
| **momw-configurator** (1.28, Go) | Writes `openmw.cfg`/`settings.cfg`, runs Delta Plugin, GoCoverify, Lumenaire, optionally navmeshtool + validator | CLI; every setup value can be passed as a flag |
| **openmw-validator** (1.15) | Checks the finished `openmw.cfg` | CLI (`--cfg`, `--stdout`, `--out`) |
| **Wraithguard Toolkit** (5.0.7) | Load-order sorting, conflicts, cell preview. Already has its own GUI | Launch as an external app |
| tes3cmd, delta_plugin, gocoverify, lumenaire, merged_lands, 7zmo | Called *by* umo / configurator | GUI only needs their paths |

### Per-platform layout differences the downloader must handle

- **Windows** (`momw-tools-pack-windows.zip`): flat folder of `.exe`s; `umo.exe` + `umo/` runtime folder; `7z.dll`. amd64 only.
- **Linux** (`momw-tools-pack-linux.tar.gz`): arch-suffixed binaries (`*-linux-amd64` / `*-linux-arm64`); `tes3cmd` is a shell launcher that picks `tes3cmd-linux-<arch>/`. **Verified 2026-12-02: `umo`, `7zmo`, `delta_plugin` and `wraithguard` are x86-64 only**, so ARM64 Linux can't install lists; the GUI blocks it with an explanation. Wraithguard ships as both binary and AppImage.
- **macOS** (`momw-tools-pack-macos.zip`): arch-suffixed binaries; `7zmo` is universal; **`delta_plugin` is x86-64 only** (needs Rosetta 2 on Apple Silicon; GUI warns). `umo` is a shell wrapper that **hard-codes `/Applications/umo.app`** and sets `NUITKA_ORIGINAL_ARGV0`. `umo.app` is also umo's `nxm://` protocol handler on macOS. tes3cmd needs macOS 15+.
- Every pack has `version.txt` listing pack + per-tool versions. The GUI parses this.

### Where the pack is published

- Official page lists **dev builds** from GitLab job artifacts on `master`:
  `https://gitlab.com/api/v4/projects/modding-openmw%2Fmomw-tools-pack/jobs/artifacts/master/raw/momw-tools-pack-{linux.tar.gz|macos.zip|windows.zip}?job=make`
- Older releases (≤1.49) were also in the GitLab **generic package registry** (`/-/packages/<id>`). Newer changelog entries have no package link.
- No published checksums and no stable "latest release" URL. (Not needed since D3: the user downloads the archive.)

### Release availability (background for D3)

Checked 2026-12-02 against the official changelog page:
- **1.45–1.49** have release downloads in the GitLab package registry (1.49 = `/-/packages/63712457`).
- **1.50–1.60 have no release download.** The changelog says releases without a link should be downloaded as the dev build.
- So "releases only" today means **pack 1.49**, which predates: 7-Zip 26.02, Configurator 1.26–1.28, Lumenaire (replacing S3LightFixes), GoCoverify (replacing Groundcoverify), Merged Lands, Wraithguard, umo 0.11.2–0.11.4, and tes3cmd ARM64 builds.
- Risk: current MOMW lists are built around the newer tools (e.g. lists containing `Lumenaire.omwaddon` need Configurator ≥1.28 to run Lumenaire), so 1.49 may produce broken or degraded installs.
- Package-registry pages render client-side, so file names and the API response still need checking from a real browser or the user's machine (M0).

## 3. Recommended stack

**Tauri 2** (Rust backend + web UI, TypeScript + Svelte or React).

Why:
- ~10–15 MB installer vs ~150 MB Electron; produces `.msi`/`.exe`, `.dmg`/`.app`, `.AppImage`/`.deb`/`.rpm`, all with arm64 targets.
- Rust backend is a good fit for the real work: spawning and streaming child processes, HTTP downloads with resume, zip/tar.gz extraction, OS path detection.
- Official plugins cover hard parts: `deep-link` (register `nxm://`/`momw://`), `updater` (GUI self-update), `shell`, `dialog`, `notification`, `single-instance` (needed so `nxm://` links reach the running app).
- Uses the same system webview (WebView2 / WebKitGTK 4.1 / WKWebView) as Wraithguard, which pack users already need.

Alternative if you prefer one language with the configurator: **Wails (Go)**. Comparable footprint; weaker plugin ecosystem for deep links and updates.

## 4. Architecture

```
┌──────────────────────── UI (web) ─────────────────────────┐
│ Onboarding · List browser · Install dashboard · Configure │
│ Validate · Play · Settings · Logs                         │
└──────────────▲───────────────────────────────┬────────────┘
               │ events (progress, prompts)    │ commands
┌──────────────┴───────────────────────────────▼────────────┐
│ Rust core                                                 │
│  PackManager   – detect OS/arch, check, download, extract │
│  UmoDriver     – write config, spawn umo, parse JSON lines│
│  NexusBridge   – SSO login, premium check, nxm forwarding │
│  ConfigDriver  – write configurator TOML, spawn, parse log│
│  PathDetector  – Morrowind, OpenMW, cfg dirs              │
│  JobRunner     – one job at a time, cancel, resume, logs  │
└───────────────────────────────────────────────────────────┘
```

### 4.1 PackManager

Manual import, no network access from this module (D3).

**1. Guide the user to the download**
- Detect OS + arch, then show exactly which file to get: `momw-tools-pack-windows.zip`, `momw-tools-pack-macos.zip` or `momw-tools-pack-linux.tar.gz`.
- **Open download page** button opens `https://modding-openmw.gitlab.io/momw-tools-pack/` in the default browser (Tauri `opener`).
- Short instructions under it: "Download the file for <your OS>, then click Browse and select it." Don't name a specific version on the page; it changes.

**2. Select the archive**
- **Browse…** opens a native file dialog filtered to `*.zip` / `*.tar.gz` / `*.tgz`, starting in the user's Downloads folder.
- Convenience: if a matching `momw-tools-pack-<platform>.*` file is already in Downloads, offer it ("Use momw-tools-pack-windows.zip, downloaded 10 min ago?"). Drag-and-drop onto the window does the same.
- Never touch or delete the user's archive.

**3. Check before extracting** (read the archive listing only, no extraction yet)
- Format: valid zip or gzip-tar; not empty or truncated (catches half-finished browser downloads).
- Contents: `version.txt` present at the root (tools have been in the archive root since 1.43; also accept a single wrapping folder).
- Platform: archive matches this OS. Reject a Windows zip on Linux with a clear message ("This is the Windows pack; you need momw-tools-pack-linux.tar.gz").
- Architecture: required binaries exist for this CPU (e.g. `momw-configurator-linux-arm64` on ARM Linux). Linux arm64 `umo` availability to confirm in M0.
- Safety: reject absolute paths, `..` segments and symlinks pointing outside the target folder (zip-slip), and cap total uncompressed size.
- Parse `version.txt`, show pack + tool versions, compare with the **tested-versions table** (§9): tested = proceed; untested newer = warn and allow; older than minimum = warn strongly.

**4. Extract and install**
- Target: user-writable app-data folder (never Program Files: umo and the configurator reject privileged paths, and the configurator refuses to run elevated). Optional custom location in Settings.
- Extract to `packs/<pack-version>.tmp/` with a progress bar → rename to `packs/<pack-version>/` → update the `current` pointer in the GUI's settings. Keep the previous version for one-click rollback; offer to delete older ones.
- Rust crates: `zip`, `tar` + `flate2`.

**5. Post-extract fixes**
- Unix: preserve or set exec bits (zip entries from macOS may lose them; set `+x` on every known binary and the `tes3cmd` launcher).
- macOS: remove quarantine (`xattr -dr com.apple.quarantine`) so Gatekeeper doesn't block each tool. umo is run directly from `<pack>/umo.app/Contents/MacOS/umo` (no copy to `/Applications`); its handler role is covered by D2. Setting `NUITKA_ORIGINAL_ARGV0` for it is still to verify in M0.
- Rewrite tool paths into umo's `config.json` (`TES3CMD`) and `momw-configurator.toml` (`*Exe` keys) so a new pack takes effect right away.
- Smoke test after import: MOMW Configurator `--help` (exit 0; also detects running elevated), TES3CMD with no args (exit 2), OpenMW-Validator `--help` (exit 0). `umo check` is deferred to M3, because umo starts its interactive Nexus setup when it has no config yet.

**6. Updates**
- No automatic update checks against GitLab. Settings → Tools Pack shows the installed version and an **Import newer pack…** button that repeats steps 1–5.
- Optional, off by default: fetch the public changelog page to show "a newer version may be available." This is read-only, and nothing is downloaded automatically.

### 4.2 UmoDriver (most of the work)

**Skip umo's interactive setup.** umo's setup only writes a small JSON file:

```json
{ "NEXUS_API_KEY": "...", "TES3CMD": "/abs/path", "BASEPATH": "/abs/mods", "CACHE_DIR": "/abs/cache" }
```

Location: platformdirs `user_config_dir("umomwd")/config.json` (Linux `~/.config/umomwd/`, macOS `~/Library/Application Support/umomwd/`, Windows likely `%LOCALAPPDATA%\umomwd\umomwd\` — confirm with `umo info`). Overridable with `UMO_CONF_FILE`, and each value with `UMO_NEXUS_API_KEY`, `UMO_TES3CMD`, `UMO_BASEPATH`, `UMO_CACHE_DIR`. **Both modes** use a settings file of the instance's own (`<state>/umo/config.json`) plus the environment overrides, and pass `--mod-basedir` to the configurator. The user's own umo settings are never read or changed. The file holds a placeholder, not the key.

**Machine-readable progress.** With env `YAMZ=1`, umo turns off its log and Rich progress bars and writes one JSON object per line to stdout:

```json
{"action":"downloading","state":"init","mod":"Patch for Purists","archive":"PfP.7z"}
{"action":"syncing_momw_data","state":"running","n":30,"total":100}
```

Actions seen in source: `syncing_momw_data`, `syncing`, `syncing_mod_data`, `downloading`, `extracting`, `run_actions`, `cleanup`, `postprocessing`. States: `init`, `running`, `archive_init`, `archive_info`, `archive_done`, `done`, `complete`, `error` (with `payload` = message). This is enough for per-mod progress rows and an overall bar. It is **undocumented**, so it gets its own parser module with tests built from recorded runs, and should be raised with umo's author (fallchildren).

**Commands the GUI uses:** `list momw` (or the MOMW API directly), `sync`, `install` (`--sync`, `--subset`, `--skip`, `--skip-tags`, `--threads`, `--limit-speed`, `--download-only`, `--no-notifications`), `check`, `info`, `list local`, `list details`, `vacuum`, `cache rollback/backup`, `add`/`remove` (custom list).

**Run rules:** one umo process at a time (install binds 127.0.0.1:6666). Cancel = SIGINT (exit code 2; Windows needs a console process group + CTRL_BREAK). Installs resume where they left off, so a cancel is safe and "Resume" is just re-running.

### 4.3 NexusBridge

- **Login:** do umo's SSO flow in the GUI: websocket to `wss://sso.nexusmods.com`, send `{"id": <uuid>, "appid": "umo"}`, open `https://www.nexusmods.com/sso?id=<uuid>&application=umo`, receive the key, keep it in the OS password storage. Fallback: paste field for a key from the API-keys page.
- **Premium check:** call the Nexus API (`users/validate`) to show account status and daily request limits. umo hides this in JSON mode.
- **Free (non-Premium) accounts:** during `install` umo opens each Nexus file page and waits for the user to click *Slow download*. The resulting `nxm://` link must reach umo's socket on 127.0.0.1:6666.

#### `nxm://` handler: borrow and return (D2)

The GUI takes over `nxm://` only while an install job runs, then puts back whatever was registered before (MO2, Vortex, umo, or nothing). We never run `umo setup` for the handler. `momw://` is left alone: umo only uses it for adding mods to its custom list, outside installs.

**Lifecycle:**
1. **Snapshot:** before an install starts, read the current handler and write it to `handler-backup.json` in app data, *before* changing anything.
2. **Claim:** register the GUI (Tauri `deep-link` plugin + `single-instance`, so a click on a link reaches the running window instead of a second copy).
3. **Forward:** each incoming `nxm://` link goes to umo's socket on 127.0.0.1:6666; the UI ticks it off the click queue.
4. **Restore:** when the job ends (success, error or cancel), restore the snapshot and delete the backup file.
5. **Crash safety:** on every launch, if a backup file exists and no job is running, restore it first. Users can also restore from Settings.
6. Premium accounts skip all of this, since umo downloads directly.

**Per-OS mechanics:**

| OS | Read current | Claim | Restore |
|---|---|---|---|
| Windows | `HKCU\Software\Classes\nxm` (default value, `URL Protocol`, `shell\open\command`), and check `HKLM` / `UrlAssociations\nxm\UserChoice` | Write our command under `HKCU\Software\Classes\nxm` | Rewrite saved values, or delete the key if there was none |
| Linux | `xdg-mime query default x-scheme-handler/nxm` | Install our `.desktop` file, `xdg-mime default <ours>.desktop x-scheme-handler/nxm` | `xdg-mime default <saved>.desktop …`, or remove our entry from `mimeapps.list` if there was none |
| macOS | `NSWorkspace.urlForApplication(toOpen:)` / `LSCopyDefaultHandlerForURLScheme` | `NSWorkspace.setDefaultApplication(at:toOpenURLsWithScheme:)` (may show a system confirmation dialog) | Same call with the saved bundle |

**Caveats to test in M0:**
- macOS: the scheme must be declared in our `Info.plist` at build time; runtime switching needs a small native call (`objc2` crate), and the OS may ask the user to confirm each change.
- Windows: a `UserChoice` entry overrides `HKCU\Software\Classes` and its hash can't be written. If one exists we warn and fall back to asking the user.
- Running MO2/Vortex instances may re-register themselves on launch. Re-check the handler when the job starts and warn if it changed.

### 4.4 ConfigDriver

- Every configurator setting can be a flag or a TOML key, so **the GUI never runs `momw-configurator setup`**.
- GUI writes `momw-configurator.toml`: for Portable instances inside the instance, passed with `--cfg`; for Standard instances in the OpenMW config dir (Linux `~/.config/openmw/`, macOS `~/Library/Preferences/openmw/`, Windows `Documents\My Games\OpenMW\`). Keys: `DeltaPluginExe`, `GoCoverifyExe`, `LumenaireExe`, `IniImporterExe`, `NavmeshtoolExe`, `OpenmwExe`, `ValidatorExe`, `MorrowindDotIniPath`, `ModBaseDir`, `MorrowindDataFiles`. Tool paths are rewritten after every pack update.
- Runs `config <list>` with toggles exposed as checkboxes: `--dev`, `--beta`, `--run-navmeshtool`, `--run-validator`, `--portable-dir`, `--no-customizations`, and advanced `--no-delta-plugin/--no-gocoverify/--no-lightfixes`.
- Output is plain timestamped log lines (no JSON). Show it as a live log, with known stage lines matched for a coarse stage indicator.
- Wire up `run <portable-dir>` for a "Play" button and test mode.

### 4.5 PathDetector

Auto-detect, always with a manual override: Morrowind install (Steam library folders, GOG registry/Galaxy, common paths), `Morrowind.ini`, `Data Files`, OpenMW install (`openmw`, `openmw-iniimporter`, `openmw-navmeshtool`). Warn on **Flatpak OpenMW** (not supported by the configurator). Validate each path live, as Wraithguard does.

### 4.6 Instances: Standard and Portable (D6)

Each installed modlist is an **instance**. The app keeps one record per instance, and tool drivers take their paths from that record, never from app-wide settings.

- **Standard:** uses the user's existing Morrowind and OpenMW installs and the normal OpenMW config location.
- **Portable:** everything needed to play is in one movable folder.

**Instance record:** id, name, modlist, mode, list options (dev/beta), and paths: OpenMW, Morrowind (`Data Files` and `Morrowind.ini`), mods, download cache, config, user data, tool state and Tools Pack. Portable records are stored in the instance with paths relative to its root; the app's own data holds only a registry of instance roots. Standard records are stored in app data with absolute paths.

**Portable layout (proposed):**

```
<instance>/
  OpenMW/      engine
  Morrowind/   copy of the user's own game files
  mods/        umo BASEPATH
  config/      openmw.cfg, settings.cfg, shaders.yaml, navmesh DB
  userdata/    saves, screenshots
  state/       instance record, umo state, momw-configurator.toml
  tools/       optional Tools Pack copy
  Play         launcher
```

**Creating one:**
1. Check that the target is writable, not a protected folder (e.g. Program Files), and has enough space. Copy OpenMW and Morrowind in; never move or change the originals.
2. Write umo's config file first, then run umo with the full set of overrides listed in the test results below. Run the configurator with `--cfg`, `--mod-basedir`, `--morrowind-ini`, `--morrowind-datafiles` and `--portable-dir`. Tool paths point to the instance's copies where present.
3. Set up OpenMW's local `openmw.cfg` with `config=` and `user-data=` inside the instance, and remove the default user config entry so the user's normal OpenMW config isn't loaded. The config files need OpenMW 0.48+; the OpenMW launcher needs 0.49+.
4. After **every** configurator run, rewrite absolute paths in `openmw.cfg` as relative ones. OpenMW resolves them relative to the `openmw.cfg` that contains them.
5. **Leak check:** fail if any path in the instance's OpenMW configs resolves outside the root (including through symlinks or junctions), is absolute, or uses `?userconfig?`, `?userdata?` or `?global?`.
6. Play starts the instance's OpenMW directly, so neither the GUI nor the configurator is needed.

**After a move:** the user opens the folder in the app. It updates the registry and regenerates the absolute paths in the tools' settings before the next sync, install or configure.

**Rules and limits:**
- The Nexus API key is **never** written inside a portable instance. It is kept per device and passed to umo through `UMO_NEXUS_API_KEY`. Check that umo doesn't write it to its config, cache or logs.
- For moving between the user's own devices; the app offers no sharing or export, since Morrowind and mods have their own licenses. Say so when creating one.
- Tied to the OS it was created on.
- Each portable instance uses its own disk space for game files and mods; show the estimate first.
- Not covered: graphics driver caches and the GUI's own app data.

**Test results, part 1 (Windows, pack 1.60, 2026-12-02; no mods installed):**
- Passed: OpenMW and the base game, using relative paths, started before and after the folder was moved. The old folder was gone. The log showed no paths outside the instance, and no tracked file outside it changed. The original Morrowind install was not hidden.
- umo needs a complete config file before its **first** run. Environment variables alone do not stop its setup, which opens a Nexus sign-in page. Never start umo without one.
- For umo, set all of: `UMO_CONF_FILE`, `UMO_CONF_DIR`, `UMO_CACHE_DIR`, `UMO_BASEPATH`, `UMO_NEXUS_API_KEY`, and on Windows `WIN_PD_OVERRIDE_LOCAL_APPDATA`. The config file must contain a `NEXUS_API_KEY` value; use a placeholder, since the environment variable overrides it.
- Without `UMO_CONF_DIR`, umo writes `umo.ico` to the user profile. `umo list local` ignores `UMO_CACHE_DIR` and reads the default database; `WIN_PD_OVERRIDE_LOCAL_APPDATA` redirects it, but to a different database from `UMO_CACHE_DIR`. Point both at the same folder (not yet tested).
- From umo's source: `cache.db` is stored in `CACHE_DIR`, and `BASEPATH` is made absolute on every run.
- The configurator accepts `--cfg`; the file needs a `[FilePaths]` heading. It wrote absolute paths for all 190 mod folders, plus the Morrowind path, so rewriting paths is required.
- `momw-customizations.toml` appeared next to the `--cfg` file.
- OpenMW wrote its navmesh DB to `userdata/`, not `config/`.

**Test results, part 2 (Windows, 2026-12-02; copy of an installed Morrowind Starter Pack, 24 GB):**
- Passed: configure, rewrite 191 paths, leak check (0 outside, 0 missing), start with mods, quicksave, move to a new folder and drive letter, load the save. No tracked file outside the instance changed, and the OpenMW log showed no paths outside it. The drive letters were `subst` mappings of one disk. Originals were not hidden.
- Delta Plugin, GoCoverify and Lumenaire wrote into the instance (`Tools/MOMWToolsPack`), and their output loaded after the move. A mod's own ESP (`Dubdilla Location Fix.ESP`) was also modified during configure.
- The first launch failed: the generated `openmw.cfg` listed `plaguebearers.omwscripts`, which was in neither the original mods nor the copy. Not caused by moving. Removing that line from the test copy fixed it. **After every configure, check that each listed content file exists, and explain any that don't.**
- **Path length:** in a long folder path, 7,316 of the mod files passed Windows' 260-character limit. The longest path inside this list is 191 characters. Check the length before creating an instance and recommend a short folder.
- The first run logged 12 lines from a Lua settings error (`LightHotkey_flagKey`); cause not investigated. The run after the move did not show it.
- Still untested: umo sync/install/update, hidden originals, a different physical disk or PC.

**Test results, part 3 (Windows, 2026-12-02; setup again after the move):**
- With outdated paths in `momw-configurator.toml`, the configurator stopped with exit code 1 and asked for a file. `openmw.cfg` was unchanged. The GUI must correct these paths before running it.
- With corrected paths, it finished (5 seconds). No old paths remained in the settings files checked. It wrote 191 full paths again, so they must be rewritten after every run.
- It listed the missing `plaguebearers.omwscripts` again. With that line removed again, the earlier save loaded.
- The log showed no paths outside the instance, the leak check passed, and no tracked file outside it changed.

**Built so far (2026-12-02; not yet connected to the app's screens):**
- `src-tauri/src/domain/openmw_cfg.rs`: makes full paths relative, finds leaks, checks path length (text only).
- `src-tauri/src/instance/`: instance records, the list of instances, reopening a moved or copied folder, the configurator's settings file, and the folder/file checks (links are followed).
- Run on the real 24 GB test copy: 191 paths rewritten, result identical to the settings that ran in the game, and the missing `plaguebearers.omwscripts` was reported.
- `src-tauri/src/instance/create.rs`: copies OpenMW and Morrowind into an empty folder, after checking space, path length and overlap. It builds in a `.creating-…` subfolder, checks it, then moves it into place. Cancelling or failing removes only its own files. Folders next to OpenMW that aren't part of it (mods, Tools Pack) are left unticked.
- "Portable (testing)" screen (now "Portable folders"; see the progress log for where it is shown). It also checks folders and reopens moved ones.
- Real copy on Windows: 2.14 GB, 21,758 files, 94 seconds (debug build). The game started before and after a move, with no outside paths in its log and no tracked outside file changed. The config is a starting point that MOMW Configurator replaces.
- Confirmed by the user in the real app on Windows (2026-12-02): the Portable (testing) screen works.
- Not built yet: umo's settings, Nexus login, choosing Standard or Portable. macOS is refused for now; Linux is untested.

**To verify (gate before building the Portable UI):**
- Windows first: install a small list, move the folder, hide the originals, then play, save, sync and reconfigure.
- umo honours the overrides for everything, and where it keeps `cache.db`; whether it stores absolute paths.
- The configurator doesn't depend on umo's standard config when given `--mod-basedir`.
- Delta Plugin, GoCoverify, Lumenaire and navmesh outputs stay in the instance and survive a move.
- umo's port and `nxm://` handling with several instances (still one job at a time).
- macOS (`.app` bundle and signing) and Linux (AppImage vs. tarball; Flatpak OpenMW unsupported).

### 4.7 Locations screen (built 2026-12-02)

- Finds Morrowind (GOG, Steam, registry, common folders) and OpenMW (installer entries, common folders, and the folder MOMW Configurator already uses). The user can always select a folder instead.
- OpenMW can be an existing folder, or a `.zip`/`.tar.gz` the app checks and extracts into its own `engines` folder. Archives are checked for unsafe paths, size, wrong OS and source code before extraction. The selected program is never run. On Windows it can also be the official NSIS installer, which the Tools Pack's 7-Zip unpacks (`pack/sevenzip.rs`). The installer is never run. Its file list is checked first, its size is measured without writing anything (its list doesn't give sizes), and its own parts (`$PLUGINSDIR`, `Uninstall.exe`) are left out. On macOS it can also be the official `.dmg` (`locations/dmg.rs`), for Standard lists: `hdiutil` opens it read-only and hidden from Finder, `ditto` copies the one OpenMW app in its top folder (keeping links and Apple's signature), the "downloaded" mark is taken off the copy as for the Tools Pack, and the image is always closed again. Nothing in it is run. Only the logic is tested so far, with a pretend disk; the macOS tools need a real Mac.
- Forks are accepted: a folder counts if it has a likely game program plus OpenMW's `resources`/`openmw.cfg`. If several programs fit, the user picks one. The choice is saved in `locations.json`, and instance records have a `program` field for it.
- OpenMW 0.51.0 release files: Windows `.exe` installer, macOS `.dmg`, Linux `.tar.gz`. There is no official Windows release zip; development builds are zips. The per-platform directions say this.
- Not supported: Flatpak, AppImage, and other kinds of installer (`.msi`), extracting `.7z`, `.rar` or `.xz`, and a `.dmg` in a portable folder (portable folders are off on macOS) or on other systems.
- Confirmed by the user in the real app on Windows (2026-12-02): Tools Pack import, the Locations screen, and importing an OpenMW zip.
- Not tested: macOS, Linux, and a real fork (unless the zip the user imported was one).

## 5. User flow (v1)

1. **Welcome / pre-flight:** OS and arch detected, disk space, not running as admin/root.
2. **Get the tools:** "Open download page" button, then Browse to the downloaded archive (or accept the one found in Downloads). The GUI checks, extracts and smoke-tests it, then shows the pack and tool versions.
3. **Connect Nexus:** SSO button, then Premium or Free status with a short explanation of what Free means.
4. **Choose a list:** the list, Standard or Portable (Portable is shown on Windows; elsewhere once it is tested there), a name and a folder. This comes before OpenMW so a Portable instance can extract OpenMW straight into its own folder (user decision, 2026-12-02).
5. **Locations, then review and create:** Morrowind and OpenMW. Standard uses them where they are. Portable copies them, or extracts a chosen OpenMW download into the new folder. Space is checked before creating. Later: subset/skip, dev/beta.
6. **Install:** dashboard with overall progress, per-mod rows (sync → download → extract → actions), error list with retry, pause/cancel/resume, and a Free-account click queue.
7. **Configure:** run the configurator with chosen options; live log; backups noted.
8. **Validate and play:** validator summary, open the log, **Play** button, "Open in Wraithguard" for custom mods.
9. **Later visits:** home screen shows installed lists, "Update available" (sync + install), tools pack update, cache vacuum.

## 6. Milestones

| # | Milestone | Done when |
|---|---|---|
| M0 | Spike & verify (1 week) | Record real `YAMZ=1` output for `sync`/`install` (Premium and Free) on all 3 OSes; confirm umo config path on Windows; confirm Linux arm64 umo situation |
| M1 | Skeleton | Tauri app, CI building all 5 targets, process runner with streamed logs and cancel |
| M2 | PackManager | Download-page link, Browse/drag-drop/Downloads detection, archive checks (platform, arch, zip-slip, truncation), extraction with progress, version table, rollback, macOS quarantine + umo.app handling, `umo check` smoke test |
| M3 | Onboarding and instances | Nexus SSO, path detection, instance records (Standard + Portable) and registry, per-instance umo + configurator configs, portable folder creation with copying, relative-path rewriting, leak check and reconnect after a move; the rewriting and leak check have unit tests. The §4.6 verification passes on Windows before the Portable option is shown; its install/configure steps may be run by hand until M4/M6 |
| M4 | Install | List browser, sync/install dashboard from JSON events, resume, errors |
| M5 | Free-account flow | nxm handler borrow/forward/restore with crash recovery, click queue |
| M6 | Configure & validate | Configurator run, validator summary, Play; for Portable, path rewriting and leak check after every run, and the instance's own Play launcher |
| M7 | Polish & release | Updates, vacuum, settings, signed builds, docs, beta with the MOMW Discord |

Later: customizations editor for `momw-customizations.toml`, custom mod list (`umo add`), multiple profiles within one instance, converting Standard instances to Portable.

## 7. Repository layout (proposed)

```
/src-tauri          Rust core (pack, umo, nexus, configurator, paths, jobs)
  /src/parsers      umo JSON-line + configurator log parsers (+ fixture tests)
/src                Web UI
/fixtures           Recorded real tool output for tests
/docs               This plan, decisions, research notes
/MOMW Tools Pack    Dev-only reference copies — excluded from git and from builds
```

Add `MOMW Tools Pack/` to `.gitignore` and the Tauri bundle exclude list from day one.

## 8. Risks

- **Undocumented JSON mode** may change between umo versions. Mitigate with a version-gated parser, fixture tests per umo version, and a raw-log fallback view (run umo without `YAMZ` and show its text output).
- **User imports the wrong or a broken file** (another OS's pack, a half-finished download, a renamed archive). Covered by the import checks in §4.1 step 3, with plain-language error messages.
- **Users may import an untested pack version.** The tested-versions table warns them, and rollback keeps the previous pack one click away.
- **Antivirus false positives** (umo, configurator, Windows). Document this; sign our own binaries; never bundle theirs.
- **macOS Gatekeeper and `/Applications` dependency** for umo. Needs an explicit consent step.
- **Elevation:** the configurator refuses root/admin, so the GUI must never run elevated.
- **Licensing:** umo is AGPL-3.0, other tools are MIT/GPL. We only download and launch them as separate processes and do not redistribute, which keeps the GUI's own license free. Credit all tools in an About page.
- **Portable instances depend on tool behaviour we don't control:** a tool may write outside the instance or store absolute paths. Mitigate with the leak check and the §4.6 verification per tested pack version.
- **Nexus API terms:** we reuse umo's registered SSO app id `appid: "umo"` (decided: the GUI only obtains the key on umo's behalf and umo makes all API calls).

## 9. Open decisions

1. ~~Minimum supported pack version~~: **1.58** (decided 2026-12-02).
2. ~~Nexus app identity~~: **use umo's app id `umo`**. The GUI is only a wrapper; umo is the Nexus client (decided 2026-12-02).

Because the project is standalone (D5), every pack update could change tool behaviour. The UI must pin a known-good pack version, run a compatibility self-check (`version.txt` tool versions vs a tested-versions table) after download, and refuse or warn on untested versions.

## 10. Progress log

**2026-12-02: M1 + M2 implemented** (code in repo; first compile on a real machine pending, since the dev sandbox has no crates.io/npm access)
- Tauri 2 + Svelte 5 + TypeScript scaffold, placeholder icons, GitHub Actions CI (tests + bundles for Windows, macOS arm64/x86_64, Linux x86_64).
- `src-tauri/src/domain/`: dependency-free rules (platform + tool layout, `version.txt` parser, compatibility table: min 1.58, tested 1.60; archive safety and verdict messages). **21 unit tests pass**, including against real 1.60 listings for all three OSes.
- `src-tauri/src/pack/`: zip/tar.gz listing and extraction (format by magic bytes, CRC/gzip trailer checks, zip-slip + symlink guards, cancel, throttled progress events), versioned install under app local data with rollback, state file, Downloads-folder detection, tool smoke test.
- UI: Tools Pack screen with download-page link, Browse/drag-and-drop/found-in-Downloads, check results, extraction progress with cancel, installed-version view, switching/removing versions.
- First compile and launch on Windows succeeded (`npm run tauri dev`).
- Instances (Standard + Portable) added to M3 (D6, §4.6); design only, nothing built yet.
- Decisions applied: minimum pack 1.58 (§9.1); Nexus login keeps umo's app id (§9.2, the GUI is a wrapper and umo is what talks to Nexus).

**2026-12-02: Nexus sign-in and umo settings built** (part of M3)
- `src-tauri/src/nexus/`: website sign-in, pasted-key fallback, Free/Premium check, sign out. The key is in the OS password storage (`keyring`); if that fails it is kept in memory until the app closes. It is never sent to the UI or written to a file, and redirects are not followed.
- `umo info` hides account errors, so the app asks `users/validate.json` itself. It sends no app name, only a generic User-Agent.
- `src-tauri/src/umo/`: `Umo::command` is the only way to start umo. It writes the settings first, sets every override and removes the user's own `UMO_*` variables. On Windows `CACHE_DIR` is `<downloads>\umomwd\umomwd\Cache`, so `umo list local` uses the same records. The Tools Pack check now also runs `umo check`.
- Tested on Windows with fake keys and local servers. Real umo (`check`, `list local`) wrote only inside its folder and never wrote the key.
- A real Nexus sign-in works on Windows (confirmed by the user). Untested: umo downloads; macOS; Linux. On Linux umo also writes `~/.local/share/icons/umo.ico` and `list local` uses the default cache folder.

**2026-12-02: Choose a mod list, and Review and create** (part of M3)
- Step order is now: Tools Pack, Nexus, Choose a mod list, Locations, Review and create.
- `lists.rs`: list names and mod counts from `/api/lists`. List sizes are not published (`/static/presynced` gives 404), so the space needed for mods is unknown until umo has synced.
- Portable creation builds in place: no staging folder, and an OpenMW download is extracted straight into `OpenMW`. The record is written last. (Replaced by resuming, below: unfinished folders are now kept.)
- `instance/standard.rs`: `<folder>/mods` and `<folder>/downloads`; umo's state goes in app data. OpenMW's own settings aren't touched at this step.
- Tested on Windows with a real OpenMW zip and Morrowind: 19 s, check clean. The user confirmed that creating a Portable folder works in the app. Creating a Standard one in the app is not yet confirmed.

**2026-12-02: Install screen, and Portable made self-contained** (M3/M4)
- User requirement: a Portable instance is fully self-contained, including saves and settings.
- Portable now includes the Tools Pack (`tools/`, about 245 MB). Older folders get it before their next install. umo's temporary files go in `state/umo/tmp`. The check fails if the engine's `openmw.cfg` lacks `user-data` or `config`.
- Kept outside on purpose: the Nexus key (OS password storage) and the app's own list of folders. During a Free-account install, the `nxm` link setting changes temporarily. umo also copies matching files from the user's Downloads folder into the instance, so nothing depends on it later.
- `cache.db` can hold umo's temporary Nexus download links. After each run, the app looks for the key in umo's files and warns if it is there.
- `install/`: `umo sync` ("Get details") and `umo install --no-gui` with `YAMZ=1`. umo exits 0 even if mods are missing, so success also needs `version.txt`. Sizes come from `umo cache query synced` with umo's own allowances (x1.2, x1.85). Windows job objects end everything umo starts; this is a hard stop, not Ctrl+C. One run at a time, with a lock file.
- `nxm.rs`: no deep-link plugins. Links start the app with `--forward-nxm`, which passes the link to umo and exits. With `--no-gui`, umo writes each page to `.umo-url`, so the app knows and opens the page. Free accounts are refused on macOS.
- Tested on Windows: pretend umo, fake key, separate registry key, a fake link forwarded by the real program, a real Portable folder with tools (41 s, no full paths). The user confirmed on 2026-12-02 that Get details and Install work for real on Windows. Not separately confirmed: stopping and continuing, updating, both account types. Untested: macOS, Linux.

**2026-12-02: Configure screen, and continuing unfinished setups** (M3/M6)
- `instance/resume.rs`: a marker (`.setup-incomplete.json`) is written first and removed when the record is written. Unfinished roots are listed in `instances.json`. A stop, failure or crash keeps the folder. Continue skips files with the same size and date (2 s tolerance), re-extracts OpenMW unless it was complete, and replaces parts whose source changed. Folders from before the marker are recognised only by exact shape (no mods, downloads or saves). Delete removes only the app's own parts. A lock stops two copies of the app from working at once. Interrupted tool copies (`add_tools`) also continue.
- The Choose a mod list screen lists unfinished folders, and mod lists that still need Install (no `version.txt`) or Configure (no `state/configured.json`).
- `configure/`: checks that every needed file exists (otherwise the configurator asks questions or picks tools from elsewhere), copies the settings to `state/backups`, runs the configurator, then `fix_paths` and the check. A failed or stopped run puts the old settings back. Standard needs the user's agreement and uses `--openmw-cfg-out`, `--settings-cfg-out` and `--shaders-yaml-out`, plus the user's `momw-customizations.toml`. Missing files can be commented out of the load order.
- Navigation mesh: a second run (`--only-tools ... --run-navmeshtool`). With `--portable-dir` it writes `config/navmesh.db`, but OpenMW reads `userdata/navmesh.db`, so it is moved when complete.
- `--run-validator` writes its log to `Documents/My Games/OpenMW` even with `--portable-dir`, so the app does not use it. The Validate step must avoid this.
- GoCoverify reads `Documents/My Games/OpenMW/groundcoverify.toml` even for Portable. (Fixed below.)
- Tested on Windows: the Starter Pack copy (portable, stop part-way, leave out `plaguebearers.omwscripts`, navmesh 9 min / 1.8 GB), Standard settings sent to a test folder, and creating a folder killed twice then continued (21,065 Morrowind files identical). Screens checked with pretend data. The user confirmed that Configure and Continue work in the app on Windows. Not separately confirmed: starting the game after this Configure, Standard mode in the app. Untested: macOS, Linux.

**2026-12-02: Check and play** (M6)
- `play/`: checks, starts the game from its own folder, and reads `config/openmw.log` when it closes. The game keeps running if the app closes. Settings and mods can't be changed while it runs (only for games started from the app, until the app is restarted).
- OpenMW logs `Fatal error: ...` only after its error box is closed. `domain/game_log.rs` reads that line and the folders OpenMW says it uses.
- Portable: after playing, reports any logged folder outside the instance, and any file changed in the normal OpenMW folders. If there is no new log, no promise is made.
- `play/launcher.rs`: `Play.cmd` (Windows) or `play.sh`, relative paths only. Made at creation, after Configure, and when a screen opens the instance. A file of that name that isn't ours is left alone.
- Portable runs GoCoverify itself with `state/groundcoverify.toml` (the tool's built-in default text): configurator without GoCoverify and Lumenaire, then GoCoverify, then `--only-tools`. Result identical to the configurator's own.
- `openmw-validator` isn't used (writes to Documents).
- Tested on Windows with the Starter Pack copy: configure, missing-file error, play (test closed it by force), `Play.cmd`; nothing changed in Documents. Screen checked with pretend data. The user confirmed that Play and Play.cmd work on Windows with a Portable list. Untested: Standard in the app, macOS, Linux.

**2026-12-02: Originals hidden** (Portable gate, partly passed)
- Renamed for about 2 minutes, then put back: the original Morrowind folder, an OpenMW fork, the app's extracted engine, and an older mods folder. With them hidden, the Starter Pack copy configured, started, and loaded a save (Balmora, Guild of Mages). No path outside the copy in `openmw.log` or the tool settings; nothing changed in Documents.
- Windows refused to rename another Starter Pack folder (access denied, cause not found), so it was not hidden. Not every drive was searched for other copies. The game was closed by force, so saving while hidden is untested. The test's game and mods were on the same disk, through a `subst` letter.

**2026-12-02: Moved to another disk** (Portable gate, partly passed)
- The Starter Pack copy was copied to another drive (a network/iSCSI disk, 30.3 GB, 3 min) and the source folder renamed during the test. Right after the move it loaded a save; after Configure it loaded it again. No full paths in `openmw.cfg`, none outside the folder in the log or tool settings, nothing changed in Documents. The C: originals were not hidden.
- The user played there from the app, saved and quit; it worked.
- Still to do: another PC; Install/update after a move.
- Update test on E: first failed because the test copy had `tools` but its record didn't. `add_tools` now accepts a `tools` folder whose every Tools Pack file is identical; anything else is refused and left alone.
- Update after a move: an I Heart Vanilla test folder (installed by the app) was copied to another drive. The user ran Install there; it finished quickly with no new downloads. umo's settings pointed only to E:, the copy got its own id, and no file changed on C: or in Documents. Not covered: a mod that really has an update; Configure and Play on this copy; another PC.
- The Starter Pack copy downloaded everything again because it never had umo's records. Not caused by moving.
- Another PC: the user copied a test folder to another Windows PC and reported that it worked as expected (asked to: play with Play.cmd, save, load, check that Documents\My Games\OpenMW isn't created). Not inspected by the developer. Still not covered: installing a real mod update after a move; macOS; Linux.

**2026-12-02: Portable available on Windows** (user decision)
- `PORTABLE` in `commands.rs` decides: on for Windows, off in released macOS and Linux versions (development builds keep it everywhere). `get_platform` reports it to the screens. The testing labels are gone; the screen is now called Portable folders.
- Tested: 96 unit tests, type check, a released Windows build compiles, and its screens with pretend data (shown on Windows, hidden elsewhere). The user confirmed that the released .exe shows both. No installer until all features and tests are done (user decision).

**2026-12-02: Only one Standard list is active**
- Standard lists share OpenMW's settings. `check::is_active`: a list is active if `openmw.cfg` has a `data` folder inside that list's mods folder. Nothing is remembered, so changes made outside the app and restored settings count too.
- An inactive list can't be played (also with Play anyway) or have files left out, and needs Configure again. Settings can't be configured or restored while a game started from the app uses them. Screens name the active list and warn before restoring over it.
- Tested: unit test with two lists and a restore; screens with pretend data.
- The user confirmed Standard on Windows in the app (2026-12-02): create, Get details, Install, Configure, new game with save and load, restoring the earlier settings, and the old game afterwards. The active mark appeared after Configure and was gone after restoring. Not covered: two real Standard lists, walking paths in Standard, the block while a game runs; macOS; Linux.

**2026-12-02: My mod lists screen** (part of M7)
- `MyLists.svelte`: opens first once there is a mod list or an unfinished setup. Shows name, type, folder, state and one main button (Install, Configure, Play, or Show while something runs). Unfinished setups can be continued here too.
- `forget_instance` removes a list from the app and deletes no files. Refused while that list is being changed or played. A removed portable folder can be added back by opening it; a removed Standard list can't, because its umo records and settings copies belong to its old id (the files stay in app data).
- Tested: 97 unit tests, type check, screens with pretend data. The user confirmed on Windows that the screen, its main buttons and removing a list (also after a restart) work in the app.

**2026-12-02: Updates** (part of M7)
- The site sends its version in the `MOMW-Version` header; for an installed list it equals umo's `version.txt`. It is one number for all lists, so a newer one may not change a given list. The check runs only when the user clicks it. Lists removed from the site, and beta or dev lists, are reported separately.
- umo leaves `version.txt` alone when nothing changed (seen on a real folder), so `instance/update.rs` also remembers the site version from Get details and marks it installed after a complete Install.
- As soon as umo changes mods, `state/installing.json` is written and `configured.json` removed: an update stopped part-way needs Install again, and a finished one needs Configure.
- User requirement: warn that updating could make saved games unplayable. Shown on My mod lists next to an update, and on Install for any installed list, with a box to tick (also enforced in Rust).
- Tested: 99 unit tests, the real site's version, type check, screens with pretend data. Not tested: a real update; umo's behaviour when the site version changes. The user confirmed on Windows that the check works in the app (no update was out) and accepts that a real update stays untested until a list changes. The warning's screens were not separately confirmed.

**2026-12-02: Download cleanup** (part of M7)
- umo (read in its source, 0.11.4) keeps downloads as `archive-cache/<mod>/<file>_<version>.archive`. `install` skips finished mods before looking for their downloads, so finished mods don't need them. Changing or updating a mod does. `umo vacuum` is not used: it also deletes mod folders it doesn't know.
- `downloads.rs`: space used; delete old or all downloads. Only files with umo's naming, exactly one folder deep; links aren't followed. Old = for a mod of this list, but not what `umo cache query synced` wants. Without details, old can't be told. Mods that umo doesn't know for this list are never old. Refused until the list is fully installed, and while another task runs.
- User requirement: warn that later changes (such as customizing) may need the files downloaded again. Shown before every deletion.
- Tested: unit tests (also with a junction), real umo records on a scratch copy with small stand-in files (the added old file was the only one found; a .zip was left alone), screens with pretend data. The user confirmed on Windows with a test folder: all downloads deleted in the app, Install afterwards finished without downloading the mods again, and the game started. Not covered: deleting old downloads after a real update.

**2026-12-02: Turning mods off** (customizing, part 1; part 2 is adding own mods)
- `skip.rs`, "Choose mods..." on My mod lists. The choice is kept in `state/skip.json`. Mod folders are never deleted.
- umo's `--skip` matches parts of names, so it only gets names that can't match a mod that is on. The others are still downloaded, but not loaded. If nothing is left to do, umo writes no `version.txt`, so its own records are checked instead.
- The configurator's customizations also match parts of lines, so they are not used. With mods off: the configurator runs without tools, the app removes the lines from `openmw.cfg`, then the tools run.
- Plugins (also groundcover) that need a missing plugin stop Configure before the tools and are named: Delta Plugin fails on them without saying why.
- `state/skip-changed.json` marks a choice that isn't in the settings yet. Until then Play is refused. Turning a mod on also needs Install.
- User requirement: warnings about saved games and other mods.
- Tested: 108 unit tests; the real configurator and tools on a copy of the Starter Pack (Portable and Standard, also with Tamriel Rebuilt off); umo's names against real records; the screen with pretend data. The user confirmed every step they were asked to try on Windows: mods off, Configure, the game without them, then on again with Install and Configure. Not tested: a list update with mods off, Install when a mod that is off was never installed.

**2026-12-02: Adding own mods** (customizing, part 2)
- `own.rs`, "My own mods..." on My mod lists. Several zip files, or several folders, at once (user requirement); a bad one doesn't stop the others. Also .tar.gz. .7z and .rar: see below.
- The app's copy is in `mods/own-<list>`, so it travels with a Portable folder and umo never touches it. The choices are in `state/own.json`. Unsafe archives are refused; a half-made copy is never used.
- Parts of a mod are found by their plugins and game folders. With several parts only the main one is on at first. Each plugin: use, use as grass, don't use.
- Place: after the whole list, or before/after a mod of the list. A mod without plugins passes its place on to its neighbour. Tool-made patches stay last. Mods in the same place follow the user's order.
- Configure puts them in after removing mods that are off and before the tools. Plugins that load before one they need are named too. A damaged `own.json` is an error.
- Tested: 112 unit tests; three zips and a folder with the real configurator and tools on a copy of the Starter Pack (Portable and Standard, with a mod off, too early, and after Tamriel Rebuilt); the screen with pretend data. The user confirmed every step they were asked to try on Windows: several zips at once, placing one, Configure, the game with them, and removing one. Not tested: a list update with own mods.

**2026-12-02: .7z and .rar for own mods**
- `pack/sevenzip.rs` uses the Tools Pack's 7-Zip (26.02 opens 7z, RAR 4 and RAR 5). The kind is told by the file's first bytes and given to 7-Zip. Listed and checked first (paths, links, streams, sizes), unpacked into a private folder without links or streams, then checked again (plain files only, sizes as listed).
- Refused with a reason: password, unsafe paths, links, damaged files, missing parts, unknown sizes. No Tools Pack: the app says it is needed.
- Tested: 113 unit tests; the real 7-Zip with good, locked, cut-off and unsafe files; seven real 7z mods and one real RAR mod. One of these is a RAR and was run separately (six parts found). The user confirmed on Windows: a .7z and a .rar added together, Configure, and the game with them. Not tested: a RAR file made of several parts, macOS, Linux.

**2026-12-02: OpenMW-Validator** (M6)
- `validate.rs`, "Full check" on Check and play. It only reads, and is refused while another task runs or if a Standard list isn't active.
- The validator writes a log to Documents even with `--stdout`. Only `--out` stops that. The log goes to `state/tmp`, is read and then deleted (it holds full paths).
- It looks for relative paths from where it is started, so it is started in the settings folder.
- Folders that are empty, listed twice or fully replaced are shown as harmless.
- Tested: 114 unit tests; the real validator 1.15 on both Portable test folders (no problems; none of the 626 watched settings, state and Documents files changed) and on broken settings (all eight kinds of problem shown); the screen with pretend data. The user confirmed on Windows with a test folder: the button, no problems found, no new log in Documents. Not tested: a real Standard list, macOS, Linux.

**2026-12-02: Settings screen** (M7)
- `settings.rs`, `settings.json` in the app's data folder. A damaged file is kept aside and the defaults are used.
- Folder for new mod lists (filled in on Choose a mod list), check for updates when the app opens (off at first; says nothing if it can't), show the app's data folder, versions of the app and the Tools Pack.
- Tested: 115 unit tests, the screens with pretend data. The user confirmed on Windows: the folder is filled in, both settings are kept after a restart, and the data folder is shown.

**2026-12-02: Help screen** (M7)
- `Help.svelte`, below Settings. Offline, six topics. Portable parts are hidden where Portable is. Button names in it must be kept the same as on the screens.
- Tested: every topic with pretend data, with and without Portable; `npm run check`. The user confirmed on Windows: all topics, the problems, and Help without the internet.

**2026-12-02: Stopping and continuing an install**
- The user's test: continuing seemed to download everything again, and downloads were slow.
- From their files: half-finished downloads had not been deleted or replaced by the last restart. umo counts only what is left of them, so the app showed them from 0. The same happened after a broken connection. The app now adds what was already there (`Progress::kept`, `whole`).
- umo (0.11.4) saves `cache.db` only at the end or on Ctrl+C. Stop killed it, so its records of that run were lost: unpacking was done again. Now Stop sends Ctrl+C first (Windows: this app started again with `--interrupt <pid>`, because only a process in the same console can), and kills after 4 s. A crash or power cut still loses those records; finished downloads are checked and kept, but unpacking is done again.
- umo's own causes of a real second download: a size or checksum that doesn't match, a failed MD5 lookup on Nexus, a file of unknown size, a part under 64 KiB. Not changeable from here.
- Slow downloads: umo's connection code did 1 GB/s here with 10 encrypted HTTP/2 downloads from a local server, so it isn't a limit by itself. The same list came in at 19 MB/s at 10:01 and 1 MB/s at 11:56. In the new list, files first came in at up to 10 MB/s, then about 15-35 KB/s each. Cause not known (Nexus, the network, or umo with the real server).
- Tested: 116 unit tests; Ctrl+C on a Python program that waits for threads, like umo. Not tested: real umo, a real install.

**2026-12-02: Download tracker**
- `tracker.rs`, on the Install screen: mods downloaded out of all, bytes, speed over the last 20 s, what was kept from before, and a checklist. Counted every 2 s from the files on disk, not from umo's messages. Names any mod with a file that really went back to the start.
- A mod counts when all its files are there (exact size if umo has no checksum), or it is already unpacked and set up. Wanted files come from `umo cache query synced`. Turned-off mods are left out.
- The site's mod names are labels only: umo calls some mods differently (OAAB Data, Tamriel Data HD), so filtering by them would lose mods.
- "Count finished downloads" does the same when nothing runs.
- Tested: 118 unit tests; a copy of the records of the user's Expanded Vanilla (459 mods, 15.8 GB, asked in 3.4 s, scanned in 13 ms); the screen with pretend data. Not tested: a real install.
- The user confirmed on Windows that the counts are right. The slow downloads went away by themselves (Premium account, no change to the download code), so most likely a passing problem at Nexus.
- Speed of each file in MB/s ("Downloading now"), measured over 8 s from the file on disk; what was there before the run doesn't count. A file that hasn't grown for 20 s isn't listed. Tested: 119 unit tests, the screen with pretend data. The user confirmed every step they were asked to try on Windows (2026-12-03, Expanded Vanilla, Premium): the speeds and total, Stop and continue, the install finishing, Configure, Check and play. The user then confirmed every step of a second test on Windows with Standard lists: closing the app during a download and continuing, Configure and the Active mark, the full check, starting the game, and moving the Active mark to another Standard list. The user also reported that the Free account test worked on Windows (sign-in, Slow download links, speeds, Stop and continue, back to Premium; a few files only). Whether the link setting was checked with another mod manager is not known. Not tested: a whole list with a Free account.

**Linux, first pass (2026-12-03, Ubuntu 24.04 in WSL2):**
- User decision: the Linux version must not depend on one distro or desktop, and must use whichever keyring the desktop has.
- Keys use the Secret Service standard (GNOME Keyring, newer KWallet, KeePassXC). Without a main wallet the app makes its own, "MOMW Tools GUI". Without any password storage the key is kept in memory until the app closes, and the message says what to turn on. KWallet before 5.97 has no Secret Service and isn't supported.
- Tested with a fake key in a temporary session: GNOME Keyring with a wallet, GNOME Keyring without one (its password window answered), and the failure without password storage. Not tested: KWallet, KeePassXC, a locked wallet.
- Stop on Linux asks umo first and waits 4 s, like on Windows.
- Built with rustc 1.91 and --ignore-rust-version; some libraries ask for 1.94. The app starts, and the Tools Pack, Nexus account, Locations and Settings screens look right. Development builds show Portable folders; released Linux builds don't.
- OpenMW's folders follow XDG_CONFIG_HOME and XDG_DATA_HOME. Not tested with custom ones.
- Tested with real files: importing Tools Pack 1.60 and OpenMW 0.51.0, the tool check, umo `check` and `list local` with a fake key (key not written; `list local` also wrote `~/.cache/umomwd/cache.db` and `~/.local/share/icons/umo.ico`).
- Tested on a copy of the Starter Pack installed on Windows: Standard Configure (17 s, 192 folders, nothing missing), the validator (99,781 files, 88 plugins, no problems; on the portable copy with the Standard settings put in), and OpenMW started directly up to its main menu and closed, on a hidden screen with software drawing.
- The user confirmed every step they were asked to try in the app's release build on Ubuntu 24.04 in WSL (Standard, Starter Pack, Premium): Tools Pack and OpenMW through the file windows, Nexus sign-in (kept after a restart), Create, Get details, Install with Stop and continue, download speeds, Configure, the full check, and a new game with save and load.
- Not tested on Linux: other distros, desktops and keyrings, a Linux computer without Windows, turning mods off, own mods, updates, walking paths, Portable, a distro-independent package.

**Free accounts on Linux (2026-12-03):**
- `nxm_linux.rs`: during an install, a small desktop entry receives Nexus links, chosen by one line in `mimeapps.list` (or the desktop's own list, if that one sets it). The earlier text is saved first and put back exactly; if others changed the list meanwhile, only our line goes back, and another program's new choice is left alone. Linked lists stay links; read-only ones are refused. `kbuildsycoca` is run if it is there.
- The program's path is written without quotes, because the generic `xdg-open` fails with them and GLib fails with `%%`. A path with unusual characters gets a temporary link, `nxm-open`, in the app's data folder. An AppImage uses `APPIMAGE`.
- Tested: 123 unit tests on Windows, 112 on Linux; a fake link through `gio open` and `xdg-open`, with and without an earlier setting, from a plain and an odd folder, as no desktop, GNOME and XFCE (all put back). `xdg-open` as KDE needs KDE's own programs, which weren't there. Not tested: a browser, a real Free account, real desktops.

**AppImage (2026-12-03, for testing, not published):**
- `scripts/build-appimage.sh` makes it on Ubuntu 24.04 with linuxdeploy 1-alpha-20251107-1, its GTK plugin, appimagetool 1.9.1 and type2-runtime 20251108. The script downloads nothing. Size: 80 MB.
- Mint 22 (VirtualBox) showed a blank window: `AppRun` now turns off WebKit's DMABUF drawing, which the user confirmed fixes it. It also skips the system's GTK modules.
- Mint 22 named a "login" wallet that didn't exist: the app now uses its own wallet there too, and finds a key in it if a main wallet appears later. Reproduced and tested with GNOME Keyring and a fake key.
- The user tested the AppImage on Mint 22 (2026-12-03): sign-in kept after reopening the app, install with stop and continue, configure, full check and playing, all without errors, with a Premium account. Sign-in was kept after restarting Mint, which asks for the keyring password, as expected. Turning a mod off and on, adding and removing an own mod, and preparing walking paths worked too. Then, with a Free account: each "Slow download" click started in the app, without errors, and stop and continue worked (a few files).
- It needs glibc 2.39, so Debian 12, Ubuntu 22.04 and Mint 21 are too old. The official OpenMW 0.51.0 needs 2.38.
- Other programs don't get the AppImage's own settings: `AppRun` keeps the earlier values in `MOMW_WAS_...`, and `process::command` and a small `xdg-open` put them back.
- Tested: 124 unit tests on Windows, 113 on Linux; normal start (mounted, and unmounted after closing); first screen with the system's own GTK and WebKit hidden; the `xdg-open` wrapper; a fake Nexus link through the AppImage. The keyring test passed with the test program, not inside the AppImage. Not tested: other distros and desktops, or Wayland.

**KDE (2026-12-03, Kubuntu 24.04 in VirtualBox):**
- KWallet wasn't running, so there was no password storage: the app now starts it.
- After a restart the app reported a damaged key. Likely cause, from KWallet 5.115's code: its Secret Service forgets which program opened the wallet when that program disconnects, and returns an empty secret. `nexus/kwallet.rs` now uses KWallet's own D-Bus calls where KWallet provides the password storage, and reads the key back after saving. Newer versions with a separate Secret Service program use the normal path.
- Tested with a pretend KWallet 5 and 6 (also refusing to open, and losing what was saved) and GNOME Keyring. The user confirmed that sign-in survives a restart. With a Premium account, before that fix: install with stop and continue, configure, navmeshes and playing worked. Then, with a Free account: each "Slow download" click started in the app, and stop and continue worked, without errors (a few files). Not tested: KWallet 6 for real, KeePassXC.

**Fedora 45 KDE (2026-12-03, VirtualBox):**
- The user tested the AppImage: adding the Tools Pack, sign-in (kept after reopening the app and restarting), install with stop and continue, configure and playing all worked without errors. The account type and which KWallet path the app used were not recorded.
- Dolphin showed a general icon for the AppImage file. Its icon (`.DirIcon`, 128x128 PNG) is present and was shown on the other systems. KDE bug 510656 has a user report that Fedora lacks the part Dolphin needs for AppImage icons (libappimage); not checked on the machine. No change made.

**Portable on Linux (2026-12-03):**
- `PORTABLE` is now on for Linux. Folders from the other system (Windows or not) are refused when opened.
- Linux OpenMW has 44 links between library files. Links to files inside the OpenMW folder become real copies (about 90 MB more), so the folder also works on drives without links. `lib` is always copied. Creating stops early on a drive that doesn't let programs start.
- Configure sends Lumenaire's settings to `state/home`, and umo's second cache goes to `state/umo/cache`. umo still writes `~/.local/share/icons/umo.ico`.
- Tested in WSL with a separate home folder and the rest of the home folder read-only: create from the 0.51.0 download and from a folder (identical), configure the Starter Pack (196 folders, no leaks), move, start through `play.sh` to the main menu. Outside: only the graphics driver's cache. Real umo with a fake key. 126 unit tests on Windows, 117 on Linux. The user confirmed on Fedora 45 KDE that every step they were asked to try works: create from the download, install with stop and continue, configure with navmesh, play and save, move, `play.sh` with the save, find the folder again, configure again. Not tested: exFAT, other distros, another computer.

**Pretend list updates (2026-12-03):**
- The user allowed pretend updates, because real ones are rare. A pretend umo plays an update where one mod changes, one is new, one is taken off the list, and one stays the same.
- Fixed: an update that changed no mod didn't ask for Configure, although the load order may have changed.
- Fixed: umo keeps the details of mods that an update took off the list. They were counted as wanted, and their downloads never counted as old. `Umo::wanted` leaves them out.
- Fixed: a file counted as finished if an older version of it was installed. The versions must now match (`umo::is_finished`).
- Fixed: choices about mods that left the list or were renamed stopped working without a word. Configure now names them (`Plan::outdated`), and saving Choose mods no longer asks for Install because of them.
- New: if Configure fails and the site has a newer version, it says to update first. Configure uses the newest version of the list. Not tested: this message.
- Tested: 131 unit tests on Windows (the pretend updates run only there), 117 on Linux; real umo 0.11.4 on a copy of real records with one extra mod put in (26 in the records, 25 counted). How umo behaves in an update was read in its current source code, which may be newer than 0.11.4. Not tested: a real update, and the new messages in the app.

**Updating the app itself (2026-12-03):**
- User decision: compare the installed version with the newest one on the repository, and offer it with "Update and restart", "Not now", and "Don't remind me about this version". The repository is public now, which this needs.
- `appupdate.rs`: reads GitHub's list of releases (its "latest" address leaves out pre-releases, and all releases are that). Compares plain versions only. Nothing is sent but a generic User-Agent. The check is on at first and can be turned off in Settings, where "Check now" also shows a version the user didn't want to hear about.
- The file for Windows (zip) or Linux (AppImage) must have the size and SHA-256 GitHub gives, come over HTTPS from this repository, and be a program. Without a SHA-256 the app only offers the page. There is no signature of our own, so this trusts GitHub and the GitHub account.
- The app's file keeps its name and place. The old one is kept as `.<name>.momw-old` and deleted once the new version has started. Refused while mods are being changed or a game runs. If the folder can't be written, on macOS, or in a development build, the app only offers the page.
- File names of releases are now part of how this works: `MOMW-Tools-GUI-<version>-windows-x64.zip` with `MOMW Tools GUI.exe` in it, `MOMW-Tools-GUI-<version>-x86_64.AppImage`, and the tag `v<version>`.
- The version shown at the bottom left now comes from the app itself.
- Tested: 137 unit tests on Windows, 122 on Linux; the real 0.10.1 release was downloaded and put in place in a test folder on both; the window with pretend data. Not tested: the whole update in the real app, and the restart. That needs two versions that both have it.

**Shared downloads (2026-12-11):**
- User request: don't keep a separate copy of a download that several lists use. User decision: a shared folder with hard links (option B), for Standard lists, and Portable ones if the user turns it on.
- Read in umo 0.11.4's source: a file at `archive-cache/<mod>/<file>_<version>.archive` that matches the list's size and SHA-256 is taken as downloaded ("adding lose archive to cache"), and then no Nexus link is asked for. umo never writes into a finished download: new ones are made as `.part` and renamed. It does change unpacked mods in place (tes3cmd, mipmaps, permissions), so mod folders are not shared.
- Not chosen: one umo cache for all lists. `cache.db` also holds what is unpacked, by list name, so two lists of the same name would mix up.
- `archives.rs`: before Install, `take` links the files the list wants (`Records::wants`) from the shared folder into its cache, or copies them from another drive. After Install, also after Stop or a failure, `give` links its finished downloads into the shared folder. A different file under the same name replaces the shared one. "Share existing downloads now" on Settings compares same-size files byte by byte and replaces equal copies with links. A file with one link is used by no list; Settings can delete those.
- Storage shows shared downloads; deleting them from a list counts as freeing nothing. Settings shows the space separate copies of the same download take.
- Tested: 168 unit tests on Windows and 155 on Linux, also with a list on another drive (Windows C: and E:, WSL /tmp and /mnt/c). The Settings card in the Linux test copy with two pretend lists: sharing existing downloads (2 added, 1 copy made a link, link counts checked on disk) and Storage showing them as shared. Not tested: a real install that takes files from the shared folder, deleting unused ones on screen.

