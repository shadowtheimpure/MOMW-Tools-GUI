<script lang="ts">
  // Step 1: add the MOMW Tools Pack from a downloaded file, or use a Tools Pack folder the user already has.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import {
    api,
    compatLabel,
    errorText,
    formatAge,
    formatBytes,
    type FoundArchive,
    type InspectResult,
    type InstallProgress,
    type PackStatus,
    type PlatformInfo,
    type SmokeReport,
  } from "../api";

  let platform = $state<PlatformInfo | null>(null);
  let status = $state<PackStatus | null>(null);
  let loadError = $state("");

  // Import flow
  let importing = $state(false); // showing the import panel
  let found = $state<FoundArchive | null>(null);
  let dragOver = $state(false);
  let inspecting = $state(false);
  let inspection = $state<InspectResult | null>(null);
  let inspectError = $state("");
  let installing = $state(false);
  let progress = $state<InstallProgress | null>(null);
  let installError = $state("");

  // Tool check
  let smoke = $state<SmokeReport | null>(null);
  let smoking = $state(false);
  let smokeError = $state("");

  let pct = $derived(
    progress && progress.totalBytes > 0 ? Math.min(100, (progress.doneBytes / progress.totalBytes) * 100) : 0,
  );

  async function refresh() {
    status = await api.getPackStatus();
    if (!status.current) importing = true;
  }

  onMount(() => {
    let unlistenDrop: (() => void) | undefined;
    let unlistenProgress: (() => void) | undefined;
    (async () => {
      try {
        platform = await api.getPlatform();
        await refresh();
        found = await api.findDownloadedPack();
      } catch (e) {
        loadError = errorText(e);
      }
      unlistenProgress = await api.onInstallProgress((p) => (progress = p));
      unlistenDrop = await getCurrentWebview().onDragDropEvent((event) => {
        const p = event.payload;
        if (p.type === "enter" || p.type === "over") {
          dragOver = importing && !installing;
        } else if (p.type === "leave") {
          dragOver = false;
        } else if (p.type === "drop") {
          dragOver = false;
          if (importing && !installing && p.paths.length > 0) void choose(p.paths[0]);
        }
      });
    })();
    return () => {
      unlistenDrop?.();
      unlistenProgress?.();
    };
  });

  function startImport() {
    importing = true;
    inspection = null;
    inspectError = "";
    installError = "";
    void api.findDownloadedPack().then((f) => (found = f));
  }

  async function browse() {
    const defaultPath = (await api.getDownloadsDir()) ?? undefined;
    const picked = await open({
      multiple: false,
      directory: false,
      defaultPath,
      title: "Select the MOMW Tools Pack you downloaded",
      filters: [{ name: "MOMW Tools Pack", extensions: ["zip", "gz", "tgz"] }],
    });
    if (typeof picked === "string") await choose(picked);
  }

  // A pack the user unpacked themselves, used where it is.
  async function browseFolder() {
    const picked = await open({
      multiple: false,
      directory: true,
      title: "Select your MOMW Tools Pack folder",
    });
    if (typeof picked === "string") await choose(picked);
  }

  async function choose(path: string) {
    inspection = null;
    inspectError = "";
    installError = "";
    inspecting = true;
    try {
      inspection = await api.inspectPackArchive(path);
    } catch (e) {
      inspectError = errorText(e);
    } finally {
      inspecting = false;
    }
  }

  async function install() {
    if (!inspection) return;
    installing = true;
    installError = "";
    progress = null;
    smoke = null;
    try {
      await api.installPackArchive(inspection.archivePath);
      await refresh();
      importing = false;
      inspection = null;
      await runSmoke();
    } catch (e) {
      installError = errorText(e);
    } finally {
      installing = false;
      progress = null;
    }
  }

  async function runSmoke() {
    smoking = true;
    smokeError = "";
    try {
      smoke = await api.runPackSmokeTest();
    } catch (e) {
      smokeError = errorText(e);
    } finally {
      smoking = false;
    }
  }

  async function useVersion(v: string) {
    try {
      await api.setCurrentPack(v);
      smoke = null;
      await refresh();
    } catch (e) {
      loadError = errorText(e);
    }
  }

  async function removeVersion(v: string) {
    try {
      await api.removePack(v);
      await refresh();
    } catch (e) {
      loadError = errorText(e);
    }
  }

  function compatClass(c: string) {
    return c === "tested" ? "ok" : c === "too-old" || c === "unknown" ? "err" : "warn";
  }
</script>

<section class="page">
  <header>
    <h1>MOMW Tools Pack</h1>
    <p class="muted">
      The Tools Pack is a free set of modding tools from Modding-OpenMW.com. This app uses them for you, so you never
      have to open them yourself. Download the pack, then the app checks it and sets it up. If you already have the pack
      unpacked, the app can use that folder where it is.
    </p>
  </header>

  {#if loadError}
    <ErrorBox text={loadError} />
  {/if}

  {#if platform?.supportError}
    <div class="msg err">{platform.supportError}</div>
  {/if}

  <!-- Current pack -->
  {#if status?.current && !importing}
    {@const cur = status.current}
    <div class="card">
      <div class="row spread">
        <div>
          <h2>Tools Pack {cur.version} is installed</h2>
          <div class="muted small">
            Added {formatAge(cur.installedAt)}{cur.inPlace ? ", using your own folder" : ""}. You only need a new one when
            Modding-OpenMW.com says so.
          </div>
        </div>
        <button class="primary" onclick={startImport}>Add a newer pack…</button>
      </div>

      {#if smoke}
        {#if smoke.elevated}
          <div class="msg err">
            The tools won't run while this app is started as administrator. Close this app and start it again the normal
            way.
          </div>
        {/if}
        {#if smoke.checks.every((c) => c.ok)}
          <div class="msg ok">The tools work.</div>
        {:else}
          {#each smoke.checks as c}
            <div class="msg {c.ok ? 'ok' : 'err'}"><strong>{c.tool}</strong> · {c.detail}</div>
          {/each}
        {/if}
      {/if}
      {#if smokeError}<ErrorBox text={smokeError} />{/if}
    </div>

    <details class="card">
      <summary>Advanced</summary>
      {#if cur.inPlace}
        <p class="muted small">
          Uses your folder <span class="mono">{cur.dir}</span> where it is. The app doesn't change or delete it.
        </p>
      {:else}
        <p class="muted small">Added from <span class="mono">{cur.sourceFile}</span></p>
      {/if}
      <table class="kv versions">
        <tbody>
          {#each cur.components as c}
            <tr><td>{c.name}</td><td>{c.version}</td></tr>
          {/each}
        </tbody>
      </table>
      <div class="row check-row">
        <button onclick={runSmoke} disabled={smoking}>{smoking ? "Checking…" : "Check that the tools work"}</button>
        <button onclick={() => revealItemInDir(cur.dir)}>Show folder</button>
      </div>
      {#if status.installed.length > 1}
        <h3>Other versions you added</h3>
        {#each status.installed.filter((p) => p.version !== cur.version) as p}
          <div class="row spread other">
            <span
              >Tools Pack {p.version}
              <span class="muted small">· added {formatAge(p.installedAt)}{p.inPlace ? ", your own folder" : ""}</span></span
            >
            <span class="row">
              <button onclick={() => useVersion(p.version)}>Use this version</button>
              {#if p.inPlace}
                <button title="Your folder isn't deleted." onclick={() => removeVersion(p.version)}>Take off the list</button>
              {:else}
                <button class="danger" onclick={() => removeVersion(p.version)}>Remove</button>
              {/if}
            </span>
          </div>
        {/each}
      {/if}
    </details>
  {/if}

  <!-- Import flow -->
  {#if importing && platform}
    <div class="card step">
      <div class="step-num">1</div>
      <div class="step-body">
        <h2>Download the Tools Pack for {platform.osName}</h2>
        <p>
          On the Tools Pack page, download <span class="mono hl">{platform.archiveFileName}</span>.
          {#if platform.os === "windows"}Save it anywhere except Program Files.{/if}
        </p>
        <button class="primary" onclick={() => openUrl(platform!.downloadPage)}>Open download page</button>
        <span class="muted small url">{platform.downloadPage}</span>
        {#each platform.supportNotes as n}
          <div class="msg warn">{n}</div>
        {/each}
      </div>
    </div>

    <div class="card step">
      <div class="step-num">2</div>
      <div class="step-body">
        <h2>Select the downloaded file, or your own Tools Pack folder</h2>

        {#if found && !inspection && !inspecting}
          <div class="found">
            Found <span class="mono">{found.fileName}</span>
            <span class="muted">({formatBytes(found.size)}, downloaded {formatAge(found.modified)})</span>
            in your Downloads folder.
            <button class="primary" onclick={() => choose(found!.path)}>Use this file</button>
          </div>
        {/if}

        <div class="drop" class:over={dragOver}>
          <button onclick={browse} disabled={installing || inspecting}>Browse…</button>
          <span class="muted">or drag the file or folder onto this window</span>
        </div>
        <p class="muted small folder-note">
          Already have the pack unpacked?
          <button class="link" onclick={browseFolder} disabled={installing || inspecting}>Use your folder where it is…</button>
          The app checks it and uses it without copying or changing it.
        </p>

        {#if inspecting}
          <p class="muted">Checking… This takes a few seconds.</p>
        {/if}
        {#if inspectError}
          <ErrorBox text={inspectError} />
        {/if}

        {#if inspection}
          {@const r = inspection}
          <div class="result">
            <div class="row spread">
              <div>
                <h3>
                  {r.packVersion ? `Tools Pack ${r.packVersion}` : "Not a Tools Pack"}
                  {#if r.packVersion}
                    <span class="badge {compatClass(r.compatibility)}">{compatLabel[r.compatibility]}</span>
                  {/if}
                </h3>
                <div class="muted small">
                  {#if r.isFolder}
                    Your folder <span class="mono">{r.archivePath}</span> · {r.fileCount} files · {formatBytes(r.totalBytes)}
                  {:else}
                    <span class="mono">{r.fileName}</span> · {r.fileCount} files · {formatBytes(r.totalBytes)} unpacked
                  {/if}
                </div>
              </div>
            </div>

            {#each r.errors as e}
              <div class="msg err">{e}</div>
            {/each}
            {#each r.warnings as w}
              <div class="msg warn">{w}</div>
            {/each}
            {#if r.alreadyInstalled && r.canInstall}
              <div class="msg warn">
                This version is already added. {r.isFolder ? "Using this folder" : "Adding it again"} will replace it.
              </div>
            {/if}

            {#if installing}
              <div class="install-progress">
                <div class="progress"><div style="width: {pct}%"></div></div>
                <div class="row spread small">
                  <span class="muted">
                    {#if !progress || progress.phase === "checking" || r.isFolder}Checking…
                    {:else if progress.phase === "extracting"}
                      Unpacking {formatBytes(progress.doneBytes)} of {formatBytes(progress.totalBytes)}
                    {:else}Finishing up…{/if}
                  </span>
                  {#if !r.isFolder}<button onclick={() => api.cancelPackInstall()}>Cancel</button>{/if}
                </div>
                {#if progress?.currentFile}<div class="mono muted small file">{progress.currentFile}</div>{/if}
              </div>
            {:else}
              <div class="row actions">
                <button class="primary" disabled={!r.canInstall} onclick={install}>
                  {r.isFolder ? "Use this folder" : "Install Tools Pack"}
                </button>
                <button onclick={r.isFolder ? browseFolder : browse}>
                  {r.isFolder ? "Choose a different folder" : "Choose a different file"}
                </button>
              </div>
            {/if}
            {#if installError}
              <ErrorBox text={installError} />
            {/if}
          </div>
        {/if}
      </div>
    </div>

    {#if status?.current}
      <button class="link" onclick={() => (importing = false)} disabled={installing}>
        ← Keep using Tools Pack {status.current.version}
      </button>
    {/if}
  {/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .spread {
    justify-content: space-between;
  }
  .small {
    font-size: 12px;
  }
  .versions {
    margin-top: 14px;
  }
  .check-row {
    margin: 14px 0 4px;
  }
  summary {
    cursor: pointer;
  }
  .other {
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .step {
    display: flex;
    gap: 16px;
  }
  .step-num {
    flex: none;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--panel-2);
    border: 1px solid var(--accent);
    color: var(--accent);
    display: grid;
    place-items: center;
    font-weight: 700;
  }
  .step-body {
    flex: 1;
    min-width: 0;
  }
  .hl {
    color: var(--accent);
  }
  .url {
    margin-left: 10px;
  }
  .found {
    background: var(--panel-2);
    border-radius: 8px;
    padding: 10px 12px;
    margin-bottom: 10px;
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    align-items: center;
  }
  .drop {
    border: 2px dashed var(--line);
    border-radius: 10px;
    padding: 18px;
    display: flex;
    gap: 14px;
    align-items: center;
    justify-content: center;
    transition: border-color 0.1s;
  }
  .drop.over {
    border-color: var(--accent);
    background: rgba(214, 160, 72, 0.06);
  }
  .result {
    margin-top: 14px;
  }
  .folder-note {
    margin: 10px 0 0;
  }
  .actions {
    margin-top: 12px;
  }
  .install-progress {
    margin-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
