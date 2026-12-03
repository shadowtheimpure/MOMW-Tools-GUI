# MOMW Tools GUI

A cross-platform desktop app (Windows, macOS, Linux) for installing [Modding-OpenMW.com](https://modding-openmw.com/) mod lists without a terminal. It drives the official [MOMW Tools Pack](https://modding-openmw.gitlab.io/momw-tools-pack/) (umo, MOMW Configurator, …) instead of re-implementing it.

Independent project, not affiliated with the Modding-OpenMW.com team. The full plan is in [`docs/PLAN.md`](docs/PLAN.md).

## Status

In development. There is no release yet. Windows is mostly tested, Linux testing has started, and macOS is untested.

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

## Credits

The MOMW Tools Pack and its tools are by their respective authors (umo: fallchildren; MOMW Configurator & OpenMW-Validator: johnnyhostile; and others — see the pack's `Readmes/`). This app only launches them.
