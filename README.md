# MOMW Tools GUI

A cross-platform desktop app (Windows, macOS, Linux) for installing [Modding-OpenMW.com](https://modding-openmw.com/) mod lists without a terminal. It drives the official [MOMW Tools Pack](https://modding-openmw.gitlab.io/momw-tools-pack/) (umo, MOMW Configurator, …) instead of re-implementing it.

Independent project, not affiliated with the Modding-OpenMW.com team. The full plan is in [`docs/PLAN.md`](docs/PLAN.md).

## Status

| System | State |
|---|---|
| Windows | A [test version](https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases) is available. Most features are tested. |
| Linux |  A [test version](https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases) is available as an AppImage. Most features are tested. |
| macOS | Not tested. A [test version](https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases) is available. **The author does not own any Apple hardware, so macOS testing will inevitably be delayed.** |

You need your own copies of Morrowind and OpenMW, the MOMW Tools Pack, and a Nexus Mods account.

**Copy your saved games before you change a mod list.** Updating or changing a list can make them unplayable.

What has been tested, and what hasn't, is in the [testing details](docs/TESTING.md).

## Installing

Download the file for your system from the [releases page](https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases).

- **Windows:** download the Windows zip, unzip it, and run `MOMW Tools GUI.exe`. The app has no installer. Windows may show a warning because the program isn't signed.
- **Linux:** download the AppImage, allow it to run as a program, and open it. It needs a Linux version from about spring 2024 or later (glibc 2.39). The Flatpak version of OpenMW isn't supported.
- **macOS:** download the macOS zip and unzip it. It runs on Apple Silicon and Intel Macs with macOS 11 or newer. The app isn't signed by Apple, so macOS blocks it the first time: open System Settings > Privacy & Security and click "Open Anyway". Keep Portable folders on a Mac drive (APFS or Mac OS Extended), because drives such as exFAT can't hold the links that OpenMW needs on a Mac. To make a Portable list, add the downloaded OpenMW on the Locations screen first.

### Updating

Version 0.10.2 and newer offer a new version when the app opens. You can also check in Settings. Versions 0.10.0 and 0.10.1 can't update themselves, so download the new version from the releases page. On macOS, 0.10.7 and older can't update themselves either.

## Features

### Setting up

- See what you need before you start, on a welcome screen when the app first opens.
- Add the MOMW Tools Pack from a downloaded file. The app checks the file first, and then checks that the tools start.
- Or use a Tools Pack folder you already have, where it is. The app checks it the same way, and never changes or deletes it.
- Sign in to Nexus Mods on its website, with a Premium or a Free account. The key is kept in your system's password storage, never in a mod list's folder.
- Choose a mod list, then review your choices before anything is created.
- Follow the steps in the menu. Finished steps are ticked, and a Continue button goes to the next one.
- Use OpenMW from a folder, a zip file, its Windows installer, or its macOS .dmg file. The app takes OpenMW out of these without running anything.
- Continue a setup that was stopped partway.
- The app finds the Tools Pack and the OpenMW download in your Downloads folder.
- Give each OpenMW you add a name, such as its version or a fork's name, and rename it later.
- Delete a copy of OpenMW the app unpacked, unless a mod list still uses it. Your own OpenMW folders are only taken off the list.

### Two kinds of mod list

- **Standard** uses the OpenMW and Morrowind you already have.
  - Have several Standard lists. The app shows which one is active, and Configure switches between them.
- **Portable** (recommended) keeps OpenMW, Morrowind, the tools, mods, settings and saves in one folder.
  - Move the folder to another drive, or copy it to another computer with the same system (Windows, Linux or macOS).
  - Start the game without this app, using `Play.cmd` on Windows, `play.sh` on Linux or `play.command` on macOS.

### Installing mods

- See the download and install sizes first. The app checks there is enough free space before it installs.
- Install a whole list with a Premium account.
- With a Premium account, set up a new list with one button: get the details, install, configure and check, one after the other.
- Install with a Free account, clicking "Slow download" on each Nexus page.
- See how many mods are downloaded out of the total.
- See the speed of each file, and the total speed, in MB/s.
- Stop and continue, or close the app during a download and continue later.
- Import a setup you started with the MOMW tools themselves, so you don't start over. See [Importing an existing setup](#importing-an-existing-setup).

### Configuring and playing

- Set up OpenMW for the list with MOMW Configurator.
- Go back to your earlier settings.
- Saved games are copied before an update or Configure, and can be put back.
- Leave missing files out of the load order.
- Prepare walking paths for characters.
- Check the list before playing, and run a full check with OpenMW-Validator.
- See when Configure also applies a `momw-customizations.toml`, such as Wraithguard writes, and what in it points to files or folders that aren't there.
- Start the game from the app.

### Changing a list

The [customizing guide](docs/CUSTOMIZING.md) explains how to do this, step by step.

- Turn mods off and on again.
- Turn off single plugins of a mod, such as one patch in MOMW Patches. The app shows which plugins need a mod you turned off, and can turn them off too.
- Add your own mods, several at once, from `.zip`, `.7z` and `.rar` files.
- Choose where your own mods load, drag them into order, and remove them again.
- Check for list updates.

### Managing lists and the app

- See all your lists in one place, each with its next step.
- Remove a list from the app without deleting its files.
- Delete a list and its files for good, after two confirmations. Your own Morrowind and OpenMW, and a Standard list's settings and saves, are never deleted.
- Delete downloaded files to free space.
- Share downloads between mod lists (experimental): a mod that several lists use is downloaded and stored once. See [Shared downloads](#shared-downloads-experimental).
- Choose a default folder for new lists, and check for updates when the app opens.
- Be told about new versions of this app, and update it from inside the app.
- Read the built-in help without the internet.
- Errors say what to do, and can be copied for a bug report with personal details taken out.

## Importing an existing setup

If you started installing a mod list with the MOMW tools themselves (umo), the app can copy what is finished into a new list, so you don't start over. It doesn't matter how far you got. Your original folders aren't changed.

### Before you start

- Close umo. The app can't read its records while it runs.
- Make sure there is enough free space. The finished mods are copied, so they take their space a second time until you delete the old setup. Downloads take no extra space if the new list is on the same drive.
- Know where your two umo folders are:
  - **The mods folder** you gave umo when you set it up. It has a folder inside with the mod list's name, such as `total-overhaul`.
  - **umo's cache folder**, with its records (`cache.db`) and downloads (`archive-cache`). If it is in the usual place, the app fills it in:

    | System | Usual place |
    | --- | --- |
    | Windows | `%LOCALAPPDATA%\umomwd\umomwd\Cache` |
    | Linux | `~/.cache/umomwd` |
    | macOS | `~/Library/Caches/umomwd` |

### Import it

1. In the app, create a new list for the **same mod list**, Standard or Portable. Don't install anything in it yet.
2. On the **Install** screen, choose the new list and open **Import an existing setup**.
3. Next to **Mods folder**, click **Choose…** and select your umo mods folder. Do the same for **umo's cache folder** if it isn't filled in, or isn't the right one.
4. Click **See what can be imported**. It shows the finished mods, the mods that will be installed again, the downloads and the space needed. Nothing is copied yet.
5. Click **Import**. You can stop it. To continue, import from the same folders again.
6. Click **Get details**, then **Install or continue**. Only what is missing or has changed is installed.
7. Go on with **Configure** and **Check and play** as usual.

Keep the old setup until the new list works. Then you can delete the old folders yourself.

### Good to know

- umo's records are needed to keep the mods. Without `cache.db`, only the downloads can be imported, and the mods are unpacked again.
- umo saves its records when it ends normally or is stopped with Ctrl+C. If it crashed or was closed another way, some finished mods may be installed again.
- If the mod list was updated on the website since then, the mods that changed are installed again.
- Settings, saved games and `momw-customizations.toml` aren't imported. Neither is your Nexus key: sign in on the Nexus account screen.
- You can only import into a list that has no mods yet.

## Shared downloads (experimental)

> **This feature is experimental.** It is new and has only been tested with test data, not yet with a real install. If something goes wrong, turn it off: your lists keep their downloads.

Mod lists often use the same mods. Normally each list downloads and keeps its own copy. With shared downloads on, each download is kept once in a shared folder, and every list that needs it gets a link to it. A link takes no extra space. A list then gets those mods without downloading them again, and with a Free Nexus account without a Nexus page for each one.

### Turn it on

1. Open **Settings** and find **Shared downloads**.
2. Click **Turn on and choose folder…** and choose an empty folder. Put it on the same drive as your mod lists: links only work within one drive. A list on another drive gets a copy instead, which saves the download but not the space.
3. If you want Portable lists to share too, tick **Portable mod lists share too**. A Portable folder still holds whole files, so it can be moved or copied as before.

**Space taken by copies of the same download** shows how much your lists could save.

![Shared downloads on Settings, turned off, with Turn on and choose folder marked](docs/images/shared-off.png)

### Share the downloads you already have

Click **Share existing downloads now**. The app adds your lists' downloads to the shared folder, and replaces separate copies of the same file with links. This can take a while with large lists. It says how much space was freed.

![Shared downloads after sharing: the message with the space freed, and Share existing downloads now marked](docs/images/shared-on.png)

### After that

- **Install** first takes what the list needs from the shared folder, then downloads the rest. Its new downloads are added to the shared folder. The message at the end says how many came from the shared folder.
- **Storage…** on My mod lists shows a list's shared downloads. Deleting them there only removes them from that list, so it frees no space.
- To free space, click **Delete unused downloads…** on Settings. It deletes the shared downloads that no list uses any more.
- **Turn off** stops sharing. The folder stays, and each list keeps whole copies of its downloads.

![Storage for a mod list, with Shared downloads marked](docs/images/shared-storage.png)

Only downloads are shared. Each list keeps its own installed mods, because the tools change some mod files during the install.

## Linux notes

Don't use the OpenMW from your distro's package manager. Its version may be too old or changed for your distro, and the Flatpak version isn't supported at all. Instead, download OpenMW for Linux from the [OpenMW releases on GitHub](https://github.com/OpenMW/openmw/releases): the file ending in `Linux-64Bit.tar.gz`, not the one with `debug` in its name. Add it on the Locations screen. The app unpacks it without running anything.

Portable lists on Linux have been tested on Fedora 45 KDE, but not on an exFAT drive.

## Building

Prerequisites: [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS (Rust stable, Node.js 20+; WebView2 on Windows; `libwebkit2gtk-4.1-dev` and friends on Linux).

```sh
npm install
npm run tauri dev      # run in development
npm run tauri build    # installers in src-tauri/target/release/bundle/
```

The macOS app can only be built on a Mac. The manual GitHub workflow (`.github/workflows/build.yml`) builds one app for Apple Silicon and Intel Macs and packs it as `MOMW-Tools-GUI-<version>-macos-universal.zip`. It runs only when started by hand.

After the first `npm install`, commit `package-lock.json` (and `src-tauri/Cargo.lock` after the first build) so builds are reproducible.

Placeholder icons are in `src-tauri/icons/`. To replace them, put a 1024×1024 PNG at `app-icon.png` and run `npm run tauri icon app-icon.png`.

## Tests

```sh
cargo test --manifest-path src-tauri/Cargo.toml   # Rust unit tests
npm run check                                      # Svelte/TypeScript type check
```

The core rules (`src-tauri/src/domain/`) have no dependencies and are tested against real MOMW Tools Pack 1.60 file listings in `src-tauri/src/domain/fixtures/`.

## Layout

```
src/                     Svelte UI
  lib/api.ts             typed wrappers for the Rust commands
  lib/screens/           one component per onboarding step
src-tauri/src/
  domain/                pure logic: platforms & tool layout, version.txt, compatibility, archive safety rules
  pack/                  Tools Pack import: archive reading/extraction, installed-pack store, tool smoke test
  commands.rs            Tauri commands used by the UI
  process.rs             running external tools (no console windows on Windows)
docs/PLAN.md             plan, decisions log, milestones
MOMW Tools Pack/         dev-only reference copies — git-ignored, never bundled
```

## How the Tools Pack is handled

The app never downloads the pack. The user downloads it from the official page; the app then:

1. checks the archive's file list before writing anything: correct OS and CPU, required tools present, `version.txt` readable, no paths escaping the folder, not truncated, sane size;
2. compares the pack version with the tested-versions table in `src-tauri/src/domain/compat.rs` (minimum **1.58**, tested **1.60**);
3. extracts into its own data folder under `packs/<version>/` (never Program Files), keeping earlier versions for rollback. A folder the user already has gets the same checks and is used where it is, without being copied or changed;
4. makes tools executable (macOS/Linux), clears the macOS quarantine flag, and runs a quick check that the tools start.

Never run the app as administrator/root: MOMW Configurator refuses to run elevated.

## AI use

This project is made with the help of AI. Most of its code, automated tests and documentation were written by Claude, an AI model made by Anthropic, using Claude Code.

[shadowtheimpure](https://github.com/shadowtheimpure) leads the project, decides what it should do, approves the work, and tests it in the real app. Claude also runs automated tests and some tests with the real tools. The [testing details](docs/TESTING.md) say where a feature was tested only by Claude or not fully tested.

AI can make mistakes that testing doesn't find. Copy your saved games before you use this app, and please report problems on the [issues page](https://github.com/shadowtheimpure/MOMW-Tools-GUI/issues).

The app itself contains no AI features and sends nothing to an AI service.

## Contributors

- [shadowtheimpure](https://github.com/shadowtheimpure): project lead, design decisions and testing
- Claude (Anthropic): code, automated tests and documentation

## Credits

The MOMW Tools Pack and its tools are by their respective authors (umo: fallchildren; MOMW Configurator & OpenMW-Validator: johnnyhostile; and others — see the pack's `Readmes/`). This app only launches them. Each tool keeps its own license.

## License

This app is released under the [MIT License](LICENSE). You may use, change and share it, including in other projects, as long as you keep the copyright notice. It comes with no warranty.
