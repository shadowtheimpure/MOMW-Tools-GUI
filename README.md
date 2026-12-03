# MOMW Tools GUI

A cross-platform desktop app (Windows, macOS, Linux) for installing [Modding-OpenMW.com](https://modding-openmw.com/) mod lists without a terminal. It drives the official [MOMW Tools Pack](https://modding-openmw.gitlab.io/momw-tools-pack/) (umo, MOMW Configurator, …) instead of re-implementing it.

Independent project, not affiliated with the Modding-OpenMW.com team. The full plan is in [`docs/PLAN.md`](docs/PLAN.md).

## Status

| System | State |
|---|---|
| Windows | A [test version](https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases) is available. Most features are tested. |
| Linux | The main steps work on Linux Mint 22 (VirtualBox) and on Ubuntu 24.04 (WSL). There is no build to download yet. |
| macOS | Not tested. **The author does not own any Apple hardware, so macOS builds will inevitably be delayed.** |

**Copy your saved games before you change a mod list.** Updating or changing a list can make them unplayable.

## Tested features (Windows)

shadowtheimpure has tested everything here in the real app on Windows, unless a note says otherwise.

### Setting up

- Add the MOMW Tools Pack from a downloaded file. The app checks the file first, and then checks that the tools start.
- Sign in to Nexus Mods on its website, with a Premium or a Free account. The key is kept in Windows' password storage, never in a mod list's folder.
- Choose a mod list, then review your choices before anything is created.
- Use OpenMW from a folder or a zip file.
- Continue a setup that was stopped partway.

### Two kinds of mod list

- **Standard** uses the OpenMW and Morrowind you already have.
  - Have several Standard lists. The app shows which one is active, and Configure switches between them.
- **Portable** keeps OpenMW, Morrowind, the tools, mods, settings and saves in one folder.
  - Move the folder to another drive, or copy it to another Windows PC.
  - Start the game without this app, using `Play.cmd`.

### Installing mods

- See the download and install sizes first.
- Install a whole list with a Premium account.
- Install with a Free account, clicking "Slow download" on each Nexus page (tested with a few files, not a whole list).
- See how many mods are downloaded out of the total.
- See the speed of each file, and the total speed, in MB/s.
- Stop and continue, or close the app during a download and continue later.

### Configuring and playing

- Set up OpenMW for the list with MOMW Configurator.
- Go back to your earlier settings.
- Leave missing files out of the load order (tested only by Claude, on a real list).
- Prepare walking paths for characters (tested only by Claude, on a real Portable list).
- Check the list before playing, and run a full check with OpenMW-Validator.
- Start the game from the app.

### Changing a list

- Turn mods off and on again.
- Add your own mods, several at once, from `.zip`, `.7z` and `.rar` files.
- Choose where your own mods load, and remove them again.
- Check for list updates.

### Managing lists and the app

- See all your lists in one place, each with its next step.
- Remove a list from the app without deleting its files.
- Delete downloaded files to free space.
- Choose a default folder for new lists, and check for updates when the app opens.
- Read the built-in help without the internet.

## Tested on Linux so far

shadowtheimpure tested these in the real app on Ubuntu 24.04, running inside Windows (WSL), with a Standard list and a Premium account:

- Add the Linux Tools Pack and the official OpenMW file.
- Sign in to Nexus, and stay signed in after closing the app.
- Install the whole Starter Pack, with download speeds shown, and stop and continue partway.
- Configure the list and run the full check.
- Start a new game, save it, and load it again.

And on Linux Mint 22 in VirtualBox, with the AppImage, a Standard list and a Premium account:

- Sign in to Nexus, and stay signed in after closing the app or restarting (Mint asks for the keyring password).
- Install a list, with stop and continue partway.
- Configure the list and run the full check.
- Start the game.
- Turn mods off and on again.
- Add your own mods and remove them.
- Prepare walking paths for characters.
- Install with a Free account, clicking "Slow download" on each Nexus page, with stop and continue (tested with a few files, not a whole list).

Tested only by Claude:

- The (fake) Nexus key is saved in GNOME Keyring, also when no wallet exists yet. Other keyrings that support Secret Service should work, but haven't been tested.
- Nexus links for Free accounts: your own link setting is put back afterwards. Free accounts haven't been tried on KDE.

Linux doesn't support the Flatpak version of OpenMW. The first Linux version won't offer Portable lists.

The AppImage needs a Linux version from about spring 2024 or later (glibc 2.39).

## Not tested yet

- Updating a list to a newer version, including with mods turned off or your own mods added
- Installing a whole list with a Free account
- `.rar` mods split into several files
- Other Linux distros and desktops, such as KDE
- Everything on macOS

## Building

Prerequisites: [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS (Rust stable, Node.js 20+; WebView2 on Windows; `libwebkit2gtk-4.1-dev` and friends on Linux).

```sh
npm install
npm run tauri dev      # run in development
npm run tauri build    # installers in src-tauri/target/release/bundle/
```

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
3. extracts into its own data folder under `packs/<version>/` (never Program Files), keeping earlier versions for rollback;
4. makes tools executable (macOS/Linux), clears the macOS quarantine flag, and runs a quick check that the tools start.

Never run the app as administrator/root: MOMW Configurator refuses to run elevated.

## AI use

This project is made with the help of AI. Most of its code, automated tests and documentation were written by Claude, an AI model made by Anthropic, using Claude Code.

[shadowtheimpure](https://github.com/shadowtheimpure) leads the project, decides what it should do, approves the work, and tests it in the real app. Claude also runs automated tests and some tests with the real tools. The feature lists above say where a feature was tested only by Claude or not fully tested.

AI can make mistakes that testing doesn't find. Copy your saved games before you use this app, and please report problems on the [issues page](https://github.com/shadowtheimpure/MOMW-Tools-GUI/issues).

The app itself contains no AI features and sends nothing to an AI service.

## Contributors

- [shadowtheimpure](https://github.com/shadowtheimpure): project lead, design decisions and testing
- Claude (Anthropic): code, automated tests and documentation

## Credits

The MOMW Tools Pack and its tools are by their respective authors (umo: fallchildren; MOMW Configurator & OpenMW-Validator: johnnyhostile; and others — see the pack's `Readmes/`). This app only launches them.
