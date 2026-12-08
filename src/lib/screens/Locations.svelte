<script lang="ts">
  // Step 4: where Morrowind and OpenMW are. Downloads of OpenMW are unpacked, named and deleted here.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    api,
    errorText,
    formatAge,
    formatBytes,
    type EngineDeleteInfo,
    type EngineInfo,
    type FoundArchive,
    type EngineImportProgress,
    type FoundGames,
    type Locations,
    type OpenmwDownload,
  } from "../api";

  import { setup, target } from "../setup.svelte";

  let locations = $state<Locations | null>(null);
  let { next }: { next: () => void } = $props();

  // For a portable mod list, a download is unpacked when its folder is created.
  // On macOS, OpenMW is an app that is added here first and then copied whole.
  const mac = navigator.userAgent.includes("Mac");
  let intoPortable = $derived(!mac && setup.mode === "portable" && !!setup.list && !!target());
  let openmwReady = $derived(intoPortable && setup.download ? true : !!locations?.engine);

  let found = $state<FoundGames | null>(null);
  // An OpenMW download in the Downloads folder.
  let foundFile = $state<FoundArchive | null>(null);
  let download = $state<OpenmwDownload | null>(null);
  let searching = $state(true);
  let loadError = $state("");
  let morrowindError = $state("");
  let engineError = $state("");

  // A folder being added, waiting for the user to confirm.
  let picked = $state<EngineInfo | null>(null);
  let program = $state("");
  let name = $state("");

  // Copies the app unpacked that aren't on the list any more.
  let unused = $state<EngineDeleteInfo[]>([]);
  // A copy waiting for the user to confirm deleting it.
  let deleting = $state<(EngineDeleteInfo & { id: string | null; name: string }) | null>(null);
  let deleteBusy = $state(false);

  // A downloaded file waiting for a label before it's unpacked.
  let pending = $state<{ path: string; fileName: string } | null>(null);
  let importName = $state("");
  // A saved copy being renamed.
  let renaming = $state<string | null>(null);
  let newName = $state("");

  let checkingZip = $state(false);
  let importing = $state(false);
  let progress = $state<EngineImportProgress | null>(null);
  let pct = $derived(progress?.totalBytes ? Math.min(100, (progress.doneBytes / progress.totalBytes) * 100) : 0);

  // Don't offer what is already saved.
  let newMorrowinds = $derived((found?.morrowind ?? []).filter((m) => m.dir !== locations?.morrowind?.dir));
  let newEngines = $derived(
    (found?.engines ?? []).filter((e) => !locations?.engines.some((s) => s.dir === e.dir)),
  );

  async function search() {
    searching = true;
    try {
      found = await api.findGames();
    } catch (e) {
      loadError = errorText(e);
    } finally {
      searching = false;
    }
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    (async () => {
      const unlisten = await api.onEngineImportProgress((p) => (progress = p));
      if (gone) unlisten();
      else stop = unlisten;
      try {
        locations = await api.getLocations();
        download = await api.getOpenmwDownload();
        foundFile = await api.findDownloadedOpenmw();
        unused = await api.unusedEngines();
      } catch (e) {
        loadError = errorText(e);
      }
      await search();
    })();
    return () => {
      gone = true;
      stop?.();
    };
  });

  async function pickFolder(title: string) {
    const p = await open({ directory: true, multiple: false, title });
    return typeof p === "string" ? p : null;
  }

  async function useMorrowind(path: string | null) {
    if (!path) return;
    morrowindError = "";
    try {
      locations = await api.setMorrowind(path);
    } catch (e) {
      morrowindError = errorText(e);
    }
  }

  async function checkEngine(path: string | null) {
    if (!path) return;
    engineError = "";
    picked = null;
    try {
      const info = await api.inspectEngine(path);
      program = info.programs[0];
      name = info.name;
      picked = info;
    } catch (e) {
      engineError = errorText(e);
    }
  }

  async function addPicked() {
    if (!picked) return;
    engineError = "";
    try {
      locations = await api.addEngine(picked.dir, program, name);
      setup.download = null;
      picked = null;
    } catch (e) {
      engineError = errorText(e);
    }
  }

  async function pickArchive() {
    const defaultPath = (await api.getDownloadsDir()) ?? undefined;
    const p = await open({
      multiple: false,
      directory: false,
      defaultPath,
      title: "Select the OpenMW file you downloaded",
      filters: [
        { name: "OpenMW download", extensions: ["exe", "dmg", "zip", "gz", "tgz"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof p !== "string") return;
    await useArchive(p);
  }

  async function useArchive(p: string) {
    engineError = "";
    picked = null;
    progress = null;
    if (intoPortable) {
      checkingZip = true;
      try {
        const d = await api.inspectEngineDownload(p);
        setup.program = d.programs[0];
        setup.download = d;
      } catch (e) {
        engineError = errorText(e);
      } finally {
        checkingZip = false;
      }
      return;
    }
    // Ask for a label first.
    const fileName = p.split(/[\\/]/).pop() ?? p;
    pending = { path: p, fileName };
    importName = suggestName(fileName);
  }

  /** "OpenMW-0.51.0-Windows-x64.exe" -> "OpenMW 0.51.0". */
  function suggestName(fileName: string): string {
    const stem = fileName.replace(/( \(\d+\))?\.(tar\.gz|tgz|zip|exe|dmg)$/i, "");
    const m = stem.match(/^(.*?)[-_ .]v?(\d+\.\d+(?:\.\d+)?)/i);
    const name = m ? `${m[1].replace(/[-_]+/g, " ").trim()} ${m[2]}` : stem.replace(/[-_]+/g, " ");
    return name
      .replace(/\bopenmw\b/gi, "OpenMW")
      .replace(/^(OpenMW )+/, "OpenMW ")
      .trim()
      .slice(0, 60);
  }

  async function importPending() {
    if (!pending) return;
    const p = pending.path;
    pending = null;
    engineError = "";
    importing = true;
    try {
      locations = await api.importEngine(p, importName);
      if (foundFile?.path === p) foundFile = null;
    } catch (e) {
      engineError = errorText(e);
    } finally {
      importing = false;
      progress = null;
    }
  }

  async function saveName(id: string) {
    engineError = "";
    try {
      locations = await api.renameEngine(id, newName);
      renaming = null;
    } catch (e) {
      engineError = errorText(e);
    }
  }

  async function askDelete(id: string | null, name: string, info?: EngineDeleteInfo) {
    engineError = "";
    try {
      deleting = { ...(info ?? (await api.engineDeletePlan(id!))), id, name };
    } catch (e) {
      engineError = errorText(e);
    }
  }

  async function confirmDelete() {
    if (!deleting) return;
    engineError = "";
    deleteBusy = true;
    try {
      if (deleting.id) locations = await api.deleteEngine(deleting.id);
      else await api.deleteUnusedEngine(deleting.dir);
      deleting = null;
    } catch (e) {
      engineError = errorText(e);
    } finally {
      deleteBusy = false;
    }
    // A deleted copy's download can be offered again.
    unused = await api.unusedEngines().catch(() => unused);
    foundFile = await api.findDownloadedOpenmw().catch(() => foundFile);
  }

  async function change(action: Promise<Locations>) {
    engineError = "";
    try {
      locations = await action;
    } catch (e) {
      engineError = errorText(e);
    }
  }
</script>

{#snippet deleteBox(d: EngineDeleteInfo & { id: string | null; name: string })}
  <div class="confirm danger-box">
    {#if d.usedBy.length}
      <p>
        <strong>{d.name}</strong> can't be deleted, because {d.usedBy.length === 1 ? "this mod list uses" : "these mod lists use"}
        it: {d.usedBy.join(", ")}. Delete {d.usedBy.length === 1 ? "that list" : "those lists"} on My mod lists first,
        or keep this copy.
      </p>
      <div><button onclick={() => (deleting = null)}>Close</button></div>
    {:else}
      <p>
        Delete <strong>{d.name}</strong>? This deletes the folder below and everything in it ({formatBytes(d.bytes)}).
        It can't be undone. The file you downloaded is kept, so you can add it again.
      </p>
      <div class="mono path">{d.dir}</div>
      <div class="row">
        <button class="danger" disabled={deleteBusy} onclick={confirmDelete}>
          {deleteBusy ? "Deleting…" : "Delete for good"}
        </button>
        <button disabled={deleteBusy} onclick={() => (deleting = null)}>Cancel</button>
      </div>
    {/if}
  </div>
{/snippet}

<section class="page">
  <header>
    <h1>Locations</h1>
    <p class="muted">Tell the app where Morrowind and OpenMW are. Your existing folders are not changed.</p>
  </header>

  {#if loadError}<ErrorBox text={loadError} />{/if}

  <div class="card">
    <h2>Morrowind</h2>
    {#if locations?.morrowind}
      {@const m = locations.morrowind}
      <div class="item">
        <span class="mono path">{m.dir}</span>
        <span class="badge ok">In use</span>
      </div>
      {#each m.warnings as w}<div class="msg warn">{w}</div>{/each}
    {:else}
      <p class="muted">Not chosen yet.</p>
    {/if}
    {#each newMorrowinds as m}
      <div class="item">
        <span class="mono path">{m.dir}</span>
        <button onclick={() => useMorrowind(m.dir)}>Use this one</button>
      </div>
    {/each}
    {#if morrowindError}<ErrorBox text={morrowindError} />{/if}
    <div class="row actions">
      <button onclick={async () => useMorrowind(await pickFolder("Select your Morrowind folder"))}>
        Select folder…
      </button>
      {#if searching}<span class="muted">Searching this computer…</span>{/if}
    </div>
  </div>

  <div class="card">
    <h2>OpenMW</h2>
    <p class="muted">Use the official OpenMW. Versions of OpenMW made by other people also work.</p>

    {#if intoPortable && setup.download}
      <div class="confirm">
        <div class="row spread">
          <strong>{setup.download.fileName}</strong>
          <span class="badge ok">In use</span>
        </div>
        <div>
          Will be unpacked straight into <span class="mono path">{target()}</span> when you create it
          ({formatBytes(setup.download.totalBytes)}).
        </div>
        {#if setup.download.programs.length > 1}
          <label>
            Program that starts the game
            <select bind:value={setup.program}>
              {#each setup.download.programs as p}<option value={p}>{p}</option>{/each}
            </select>
          </label>
        {/if}
        <div><button onclick={() => (setup.download = null)}>Use a saved OpenMW instead</button></div>
      </div>
    {:else if intoPortable}
      <p>Select the file you downloaded to unpack it straight into your portable folder, or choose a folder to copy from.</p>
    {/if}
    {#if foundFile && !importing && !checkingZip && !pending && !(intoPortable && setup.download)}
      <div class="confirm">
        <div>
          Found <strong>{foundFile.fileName}</strong>
          <span class="muted">({formatBytes(foundFile.size)}, downloaded {formatAge(foundFile.modified)})</span> in your
          Downloads folder.{openmwReady ? " It hasn't been added yet." : ""}
        </div>
        <div>
          <button class:primary={!openmwReady} onclick={() => useArchive(foundFile!.path)}>
            {openmwReady ? "Add and use this file" : "Use this file"}
          </button>
        </div>
      </div>
    {/if}
    {#if checkingZip}<p class="muted">Checking the file…</p>{/if}
    {#if pending}
      <div class="confirm">
        <h3>Add this OpenMW download?</h3>
        <div class="mono path">{pending.fileName}</div>
        <label>
          Name
          <input bind:value={importName} maxlength="60" placeholder="For example: OpenMW 0.51.0, or the fork's name" />
        </label>
        <p class="muted small">
          The name is shown in this list, so you can tell copies apart, such as the official OpenMW and a fork. You can
          change it later.
        </p>
        <div class="row actions">
          <button class="primary" onclick={importPending}>Unpack and use</button>
          <button onclick={() => (pending = null)}>Cancel</button>
        </div>
      </div>
    {/if}


    {#each locations?.engines ?? [] as e (e.id)}
      <div class="item">
        <div class="grow">
          {#if renaming === e.id}
            <form class="rename" onsubmit={(ev) => { ev.preventDefault(); void saveName(e.id); }}>
              <input bind:value={newName} maxlength="60" aria-label="Name" />
              <button class="primary" type="submit">Save</button>
              <button type="button" onclick={() => (renaming = null)}>Cancel</button>
            </form>
          {:else}
            <strong>{e.name}</strong>
            <button class="link small" onclick={() => { renaming = e.id; newName = e.name; }}>Rename</button>
          {/if}
          <span class="muted small">{e.version ?? "Unknown version"} · {e.program}</span>
          <div class="mono path muted">{e.dir}</div>
        </div>
        {#if locations?.engine === e.id && !(intoPortable && setup.download)}
          <span class="badge ok">In use</span>
        {:else}
          <button onclick={() => {
            setup.download = null;
            void change(api.useEngine(e.id));
          }} disabled={importing}>Use this one</button>
        {/if}
        <button onclick={() => revealItemInDir(e.dir).catch((x) => (engineError = errorText(x)))}>
          Show folder
        </button>
        {#if e.deletable}
          <button
            class="danger"
            title="Deletes the copy the app unpacked. The file you downloaded is kept."
            onclick={() => askDelete(e.id, e.name)}
            disabled={importing || deleteBusy}
          >
            Delete…
          </button>
        {:else}
          <button
            class="danger"
            title="Takes it off this list. Your folder and its files are kept."
            onclick={() => change(api.forgetEngine(e.id))}
            disabled={importing}
          >
            Remove from list
          </button>
        {/if}
      </div>
      {#each e.warnings as w}<div class="msg warn">{w}</div>{/each}
      {#if deleting?.id === e.id}{@render deleteBox(deleting)}{/if}
    {:else}
      <p class="muted">Not chosen yet.</p>
    {/each}

    {#if unused.length}
      <h3 class="unused">Copies the app unpacked earlier that aren't on the list</h3>
      {#each unused as u (u.dir)}
        <div class="item">
          <div class="grow">
            <span class="muted small">{formatBytes(u.bytes)}</span>
            <div class="mono path muted">{u.dir}</div>
          </div>
          <button
            class="danger"
            onclick={() => askDelete(null, "this copy", u)}
            disabled={importing || deleteBusy}
          >
            Delete…
          </button>
        </div>
        {#if deleting && !deleting.id && deleting.dir === u.dir}{@render deleteBox(deleting)}{/if}
      {/each}
    {/if}

    {#each newEngines as e}
      <div class="item">
        <div class="grow">
          Found {e.name} <span class="muted small">{e.version ?? "Unknown version"}</span>
          <div class="mono path muted">{e.dir}</div>
        </div>
        <button onclick={() => checkEngine(e.dir)} disabled={importing}>Choose</button>
      </div>
    {/each}

    {#if picked}
      <div class="confirm">
        <h3>Add this copy of OpenMW?</h3>
        <div class="mono path">{picked.dir}</div>
        <label>Name <input bind:value={name} maxlength="60" /></label>
        {#if picked.programs.length > 1}
          <label>
            Program that starts the game
            <select bind:value={program}>
              {#each picked.programs as p}<option value={p}>{p}</option>{/each}
            </select>
          </label>
        {/if}
        {#each picked.warnings as w}<div class="msg warn">{w}</div>{/each}
        <div class="row actions">
          <button class="primary" onclick={addPicked}>Add and use</button>
          <button onclick={() => (picked = null)}>Cancel</button>
        </div>
      </div>
    {/if}

    {#if importing}
      <div class="confirm">
        <div class="progress"><div style="width: {pct}%"></div></div>
        <div class="row spread">
          <span class="muted small">
            {progress
              ? `Unpacking ${formatBytes(progress.doneBytes)} of ${formatBytes(progress.totalBytes)}`
              : "Checking the file…"}
          </span>
          <button onclick={() => api.cancelEngineImport()}>Cancel</button>
        </div>
      </div>
    {/if}
    {#if engineError}<ErrorBox text={engineError} />{/if}

    <div class="row actions">
      <button
        class="primary"
        disabled={importing}
        onclick={async () => checkEngine(await pickFolder("Select your OpenMW folder"))}
      >
        Select folder…
      </button>
      <button disabled={importing || checkingZip} onclick={pickArchive}>Select downloaded file…</button>
    </div>
    <p class="muted small">
      Select a folder if OpenMW is already installed. Select the file you downloaded (.exe, .dmg, .zip or .tar.gz) and the app will unpack it
      {intoPortable ? "into your portable folder" : "for you"}.
      The app doesn't run anything in the file. It only takes OpenMW out of it. Only use files from people you trust.
    </p>
  </div>

  {#if download}
    <div class="card">
      <h2>Don't have OpenMW?</h2>
      <ol>
        {#each download.steps as s}<li>{s}</li>{/each}
      </ol>
      <div class="row">
        <button onclick={() => openUrl(download!.page).catch((x) => (loadError = errorText(x)))}>
          Open download page
        </button>
        <span class="muted small">{download.page}</span>
      </div>
      <p class="muted small fork">Versions made by other people have their own download pages. Use the same buttons above to add one.</p>
    </div>
  {/if}

  {#if setup.list && target()}
    <div>
      <button class="primary" disabled={!locations?.morrowind || !openmwReady || importing} onclick={next}>
        Next: Review
      </button>
    </div>
  {/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .item {
    display: flex;
    gap: 10px;
    align-items: center;
    flex-wrap: wrap;
    justify-content: space-between;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
    min-width: 220px;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 12px;
  }
  .actions {
    margin: 12px 0 8px;
  }
  .spread {
    justify-content: space-between;
  }
  .confirm {
    background: var(--panel-2);
    border-radius: 8px;
    padding: 12px 14px;
    margin: 10px 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  label {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  input,
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 5px 8px;
    flex: 1;
    min-width: 0;
  }
  ol {
    margin: 0 0 12px;
    padding-left: 22px;
  }
  .fork {
    margin: 10px 0 0;
  }
  .danger-box {
    border: 1px solid var(--err);
  }
  .danger-box p {
    margin: 0;
  }
  .rename {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 4px;
  }
  .confirm p {
    margin: 0;
  }
  .unused {
    margin: 14px 0 4px;
    font-size: 14px;
  }
</style>
