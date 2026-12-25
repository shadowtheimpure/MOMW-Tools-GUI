<script lang="ts">
  // Step 7: set up OpenMW for a list with MOMW Configurator, and put back earlier settings.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    api,
    errorText,
    formatAge,
    type ConfigureState,
    type InstallSnapshot,
    type ListedInstance,
  } from "../api";
  import { hasUpdate, updates } from "../updates.svelte";

  let { next, startWith = "" }: { next: (id: string) => void; startWith?: string } = $props();

  let instances = $state<ListedInstance[]>([]);
  let chosen = $state("");
  let snap = $state<InstallSnapshot | null>(null);
  let info = $state<ConfigureState | null>(null);
  let error = $state("");
  let done = $state("");
  let navmesh = $state(false);
  let agreed = $state(false);
  let working = $state(false);
  let restoring = $state("");

  let current = $derived(instances.find((i) => i.id === chosen) ?? null);
  let running = $derived(!!snap?.running);
  let mine = $derived(snap && snap.instance === chosen && snap.kind === "configure" ? snap : null);
  let report = $derived(info?.report ?? null);
  let clean = $derived(
    !!report && !report.inactive && !report.leaks.length && !report.missingFolders.length && !report.missingFiles.length && !report.needs.length,
  );

  let other = $derived(instances.find((i) => i.active && i.id !== chosen) ?? null);

  async function load() {
    const id = chosen;
    info = null;
    if (!id || current?.problem) return;
    try {
      const i = await api.getConfigure(id);
      if (id === chosen) info = i;
    } catch (e) {
      error = errorText(e);
    }
  }

  async function refresh() {
    try {
      instances = await api.listInstances();
    } catch (e) {
      error = errorText(e);
    }
    await load();
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    (async () => {
      const unlisten = await api.onInstallRun((s) => {
        const ended = snap?.running && !s.running;
        snap = s;
        if (ended) void refresh();
      });
      if (gone) unlisten();
      else stop = unlisten;
      try {
        instances = await api.listInstances();
        snap = await api.getInstall();
        const has = (id?: string) => instances.some((i) => i.id === id);
        chosen = has(startWith)
          ? startWith
          : has(snap?.instance)
            ? snap!.instance
            : (instances[instances.length - 1]?.id ?? "");
      } catch (e) {
        error = errorText(e);
      }
      await load();
    })();
    return () => {
      gone = true;
      stop?.();
    };
  });

  function pick() {
    error = done = restoring = "";
    agreed = false;
    void load();
  }

  async function start() {
    error = done = "";
    try {
      await api.startConfigure(chosen, navmesh, agreed);
    } catch (e) {
      error = errorText(e);
    }
  }

  async function change(action: () => Promise<ConfigureState>, message: string) {
    error = done = "";
    working = true;
    try {
      info = await action();
      done = message;
      instances = await api.listInstances();
      // The result of the last run no longer applies.
      snap = await api.getInstall();
    } catch (e) {
      error = errorText(e);
    } finally {
      working = false;
      restoring = "";
    }
  }
</script>

<section class="page">
  <header>
    <h1>Configure</h1>
    <p class="muted">Sets up OpenMW to use the mods: their order, settings and patches.</p>
  </header>

  {#if error}<ErrorBox text={error} lines />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}

  <div class="card">
    <h2>Mod list</h2>
    {#if instances.length}
      <select aria-label="Mod list" bind:value={chosen} onchange={pick} disabled={running || working}>
        {#each instances as i (i.id)}
          <option value={i.id}>{i.name}{i.mode === "portable" ? " (portable)" : i.active ? " (active)" : ""}</option>
        {/each}
      </select>
      {#if current?.root}<div class="mono path muted">{current.root}</div>{/if}
      {#if current?.problem}<div class="msg warn">{current.problem}</div>{/if}
    {:else}
      <p class="muted">None yet. Create one on the “Review and create” screen.</p>
    {/if}
  </div>

  {#if current && !current.problem}
    {#if running}
      <div class="card">
        <div class="row spread">
          <h2>
            {mine ? (mine.preparing ?? "Configuring…") : "The app is busy with another task."}
          </h2>
          {#if mine}
            <button disabled={mine.stopping} onclick={() => api.stopInstall()}>
              {mine.stopping ? "Stopping…" : "Stop"}
            </button>
          {/if}
        </div>
      </div>
    {:else}
      <div class="card">
        <h2>Set up OpenMW for this list</h2>
        {#if current.next === "install"}
          <div class="msg warn">Some mods aren't installed yet. Finish the Install step first.</div>
        {/if}
        {#if info?.listVersion}
          <p class="muted">
            Uses version {info.listVersion} of the list, which fits the mods you installed.
            {#if hasUpdate(current)}Version {updates.found[current.id].latest} is out, but you don't have to update.{/if}
          </p>
        {:else if info && current.next !== "install" && hasUpdate(current)}
          <div class="msg warn">
            You have version {current.installedVersion}, but the app has no saved copy of its settings. Configure would use
            the newest version, {updates.found[current.id].latest}, which may need mods you don't have. Update the list on
            the Install screen first.
          </div>
        {/if}
        <p class="muted">Your current settings are copied first, so you can go back.</p>
        <label class="tick">
          <input type="checkbox" bind:checked={navmesh} />
          <span>
            Prepare walking paths now (optional)<br />
            <span class="muted small">
              Helps characters find their way with less stutter. This can take a long time. Without it, the game
              prepares them as you play.
            </span>
          </span>
        </label>
        {#if current.mode === "standard" && info}
          <label class="tick">
            <input type="checkbox" bind:checked={agreed} />
            <span>
              Change my normal OpenMW settings in <span class="mono path">{info.configDir}</span>
            </span>
          </label>
        {/if}
        <button
          class="primary"
          disabled={working || (current.mode === "standard" && !agreed)}
          onclick={start}
        >
          {current.next === "play" ? "Configure again" : "Configure"}
        </button>
      </div>
    {/if}

    {#if mine?.outcome && !running && !done}
      {#if mine.outcome.ok}
        <div class="msg lines ok">{mine.outcome.message}</div>
      {:else}
        <ErrorBox text={mine.outcome.message} kind="warn" lines />
      {/if}
    {/if}

    {#if current.next === "play" && !running}
      <div><button class="primary" onclick={() => next(chosen)}>Next: Play</button></div>
    {/if}

    {#if mine?.log.length}
      <details class="card" open={running}>
        <summary>Technical details</summary>
        <pre>{mine.log.slice(-200).join("\n")}</pre>
      </details>
    {/if}

    <!-- Wraithguard's export writes these. What they add comes back on every Configure. -->
    {#each (info?.customizations ?? []).filter((c) => c.applies || c.problems.length) as c (c.path)}
      {#if !running}
        <div class="card">
          <h2>Customizations</h2>
          <p>
            Configure also applies <span class="mono path">{c.path}</span>. Wraithguard writes this file when you export a
            load order. {c.adds ? `It adds or replaces ${c.adds} ${c.adds === 1 ? "line" : "lines"}` : "It adds nothing"}
            and removes {c.removes}.
          </p>
          <p class="muted small">
            Mods it adds or removes come back on every Configure, even after you change them in this app. Mods you add
            with My own mods are already placed by the app, so they don't need to be in this file.
          </p>
          {#if c.problems.length}
            <div class="msg warn">
              Some of what it adds isn't there, so Configure or the game may fail. Edit the file, or change the load
              order in Wraithguard and export again. Then run Configure.
            </div>
            {#each c.problems as p}<div class="item">{p}</div>{/each}
          {/if}
          <div class="row">
            <button onclick={() => revealItemInDir(c.path).catch((e) => (error = errorText(e)))}>Show file</button>
          </div>
        </div>
      {/if}
    {/each}

    {#if report && !running}
      <div class="card">
        <h2>Check</h2>
        {#if report.inactive}
          <div class="msg warn">
            OpenMW is set up for {other ? `“${other.name}”` : "something else"} now. Run Configure to switch to this
            mod list.
          </div>
        {/if}
        {#if clean}
          <div class="msg ok">
            {current.mode === "portable"
              ? "All files are there. OpenMW, Morrowind, mods, saves and settings all stay inside this folder."
              : "All files are there."}
          </div>
        {/if}
        {#if report.leaks.length}
          <div class="msg warn">These lead outside the portable folder:</div>
          {#each report.leaks as l}<div class="item mono path">{l}</div>{/each}
        {/if}
        {#if report.missingFolders.length}
          <div class="msg warn">These folders are missing. Run Install again, then Configure.</div>
          {#each report.missingFolders as f}<div class="item mono path">{f}</div>{/each}
        {/if}
        {#if report.missingFiles.length}
          <div class="msg warn">{"These files are missing, so the game won't start. First run Install again, then Configure. If they are still missing, you can leave them out. Other mods may need them."}</div>
          {#each report.missingFiles as f}<div class="item mono path">{f.slice(f.indexOf("=") + 1)}</div>{/each}
          <button
            disabled={working}
            onclick={() => change(() => api.leaveOutMissing(chosen), "The missing files were left out.")}
          >
            Leave out missing files
          </button>
          <p class="muted small">Configuring again brings them back into the list.</p>
        {/if}
        {#if report.needs.length}
          <div class="msg warn">
            These mod files need another one that is missing or loads too late, so the game won't start. On My mod lists, use
            Choose mods or My own mods to add, turn on or move the needed mod, or turn off the mod or plugin that needs it.
          </div>
          {#each report.needs as n}<div class="item">{n}</div>{/each}
        {/if}
        {#each report.notes as n}<p class="muted small">{n}</p>{/each}
      </div>
    {/if}

    {#if info && !running && info.backups.length}
      <div class="card">
        <h2>Earlier settings</h2>
        {#if current.mode === "standard" && other}
          <div class="msg warn">
            OpenMW is set up for “{other.name}” now. Going back replaces those settings. They are copied first.
          </div>
        {/if}
        {#each info.backups.slice(0, 10) as b (b.id)}
          <div class="item">
            <span>{formatAge(b.madeAt)}{b.files.length ? "" : " (no settings yet)"}</span>
            {#if restoring === b.id}
              <span class="row">
                <button
                  class="primary"
                  disabled={working}
                  onclick={() =>
                    change(() => api.restoreSettings(chosen, b.id), "Earlier settings were put back.")}
                >
                  Replace current settings
                </button>
                <button onclick={() => (restoring = "")}>Cancel</button>
              </span>
            {:else}
              <button disabled={working} onclick={() => (restoring = b.id)}>Go back to this</button>
            {/if}
          </div>
        {/each}
        {#if info.hasSettings}
          <button
            onclick={() =>
              revealItemInDir(info!.configDir).catch((e) => (error = errorText(e)))}>Show settings folder</button
          >
        {/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .msg.warn:not(.lines) {
    white-space: normal;
  }
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  select {
    font: inherit;
    width: 100%;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 8px;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 12px;
  }
  .spread {
    justify-content: space-between;
  }
  .lines {
    white-space: pre-line;
  }
  .tick {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    margin: 10px 0;
  }
  .item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
    margin-bottom: 4px;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 12px;
    max-height: 340px;
    overflow: auto;
  }
  summary {
    cursor: pointer;
  }
</style>
