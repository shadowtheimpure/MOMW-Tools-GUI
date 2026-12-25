<script lang="ts">
  // Step 6: install or update a list's mods, with progress.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { hasUpdate, updates } from "../updates.svelte";
  import ImportCard from "../ImportCard.svelte";
  import OneButton from "../OneButton.svelte";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    api,
    errorText,
    formatBytes,
    formatSpeed,
    type Downloads,
  type InstallSnapshot,
    type ListedInstance,
    type DownloadRow,
  type ModRow,
    type NexusStatus,
  } from "../api";
  import { progress } from "../progress.svelte";

  let { next, startWith = "" }: { next: (id: string) => void; startWith?: string } = $props();

  let instances = $state<ListedInstance[]>([]);
  let chosen = $state("");
  // The last known account shows at once; asking Nexus again can take a while.
  let nexus = $state<NexusStatus | null>(progress.nexus);
  let ready = $derived(!!nexus?.signedIn);
  let snap = $state<InstallSnapshot | null>(null);
  let error = $state("");
  let showAll = $state(false);
  let agreed = $state(false);

  // What is on disk, when nothing is running.
  let idle = $state<{ id: string; found: Downloads | null } | null>(null);
  // Lists with a download started; only those get the Count button.
  let begun = $state<Record<string, boolean>>({});
  let looking = $state(false);
  let filter = $state<"all" | "done" | "downloading" | "left">("all");

  let running = $derived(!!snap?.running);
  // Results belong to one mod list; don't show them for another.
  let mine = $derived(snap && snap.instance === chosen && ["details", "install", "import"].includes(snap.kind ?? "") ? snap : null);
  let tracked = $derived(
    mine?.kind === "install" && mine.downloads ? mine.downloads : idle?.id === chosen && !running ? idle.found : null,
  );
  let shownRows = $derived(
    (tracked?.rows ?? []).filter(
      (r) => filter === "all" || (filter === "left" ? r.state === "waiting" || r.state === "started" : r.state === filter),
    ),
  );
  const rowText = (r: DownloadRow) =>
    r.state === "done"
      ? r.before
        ? "Downloaded before"
        : "Downloaded now"
      : r.state === "waiting"
        ? "Waiting"
        : `${formatBytes(r.doneBytes)} of ${formatBytes(r.totalBytes)}${r.state === "started" ? ", not running" : ""}`;

  async function look() {
    const id = chosen;
    looking = true;
    error = "";
    try {
      const found = await api.getDownloads(id);
      idle = { id, found };
      // Newer than what the last run ended with.
      if (snap && !snap.running) snap.downloads = null;
    } catch (e) {
      error = errorText(e);
    } finally {
      looking = false;
    }
  }
  let current = $derived(instances.find((i) => i.id === chosen) ?? null);
  const started = (d: Downloads | null) => !!d && (d.doneBytes > 0 || d.rows.some((r) => r.state !== "waiting"));
  // Looks quietly whether a download has started, for each list and after each run.
  $effect(() => {
    const id = chosen;
    if (!id || running) return;
    api.getDownloads(id).then(
      (d) => (begun[id] = started(d)),
      () => (begun[id] = false),
    );
  });
  let failed = $derived((mine?.mods ?? []).filter((m) => m.error));
  let busyRows = $derived(
    (mine?.mods ?? []).filter((m) => ["downloading", "extracting", "settingUp"].includes(m.stage) && !m.error),
  );
  // The tracker shows downloads better, if there is one.
  let otherRows = $derived(busyRows.filter((m) => !(mine?.downloads && m.stage === "downloading")));
  let pct = $derived(mine?.progress.total ? Math.min(100, (mine.progress.done / mine.progress.total) * 100) : 0);

  const phases: Record<string, string> = {
    starting: "Starting…",
    details: "Getting the list's details",
    downloading: "Downloading mods",
    extracting: "Unpacking mods",
    settingUp: "Setting up mods",
  };
  const stages: Record<ModRow["stage"], string> = {
    details: "Waiting",
    downloading: "Downloading",
    downloaded: "Downloaded",
    extracting: "Unpacking",
    extracted: "Unpacked",
    settingUp: "Setting up",
    done: "Done",
  };
  const amount = (m: ModRow) =>
    m.stage === "downloading" && m.totalBytes
      ? `${formatBytes(m.doneBytes)} of ${formatBytes(m.totalBytes)}`
      : stages[m.stage];

  let checking = $state(false);
  // Not awaited: the steps don't wait for Nexus, or the password storage, to answer.
  function checkNexus(again = false) {
    checking = true;
    api
      .nexusStatus(again)
      .then(
        (n) => {
          nexus = n;
          progress.nexus = n;
        },
        (e) => (error = errorText(e)),
      )
      .finally(() => (checking = false));
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    checkNexus();
    (async () => {
      const unlisten = await api.onInstallRun((s) => {
        const ended = snap?.running && !s.running;
        snap = s;
        if (ended) {
          agreed = false;
          api.listInstances().then((l) => (instances = l), (e) => (error = errorText(e)));
        }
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
    })();
    return () => {
      gone = true;
      stop?.();
    };
  });

  async function start(kind: "details" | "install") {
    error = "";
    showAll = false;
    try {
      await api.startInstall(chosen, kind, agreed);
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<section class="page">
  <header>
    <h1>Install</h1>
    <p class="muted">Downloads and installs the mods. You can stop at any time and continue later. Files that are already downloaded are kept.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}
  {#if nexus && !nexus.signedIn}
    <div class="msg warn">
      {#if nexus.problem}
        <p>{nexus.problem}</p>
        <button disabled={checking} onclick={() => checkNexus(true)}>{checking ? "Checking…" : "Try again"}</button>
      {:else}
        Sign in on the “Nexus account” screen first.
      {/if}
    </div>
  {:else if !nexus}
    <p class="muted">Checking your Nexus account… If your password storage asks for its password, enter it there.</p>
  {/if}

  <div class="card">
    <h2>Mod list</h2>
    {#if instances.length}
      <select aria-label="Mod list" bind:value={chosen} disabled={running} onchange={() => (agreed = false)}>
        {#each instances as i (i.id)}
          <option value={i.id}>
            {i.name}{i.mode === "portable" ? " (portable)" : ""}
          </option>
        {/each}
      </select>
      {#if current?.root}<div class="mono path muted">{current.root}</div>{/if}
      {#if current?.problem}<div class="msg warn">{current.problem}</div>{/if}
    {:else}
      <p class="muted">None yet. Create one on the “Review and create” screen.</p>
    {/if}
  </div>

  {#if current && !current.problem}
    {#if !running}
      {#if hasUpdate(current)}
        <div class="msg warn">
          Version {updates.found[current.id].latest} is available. You have {current.installedVersion}. Get the details
          first, then install, then run Configure.
          {#if updates.found[current.id].saved}You can also keep your version: Configure still works with it.{/if}
        </div>
      {/if}
      {#if !current.installedVersion && current.next === "install" && !(mine?.kind === "import" && mine.outcome?.ok)}
        {#key current.id}<ImportCard list={current} />{/key}
      {/if}
      {#if ready && !current.installedVersion && current.next === "install"}
        {#key current.id}<OneButton list={current} />{/key}
        <p class="muted">Or do it step by step:</p>
      {/if}
      <div class="card">
        <h2>1. Get the list's details</h2>
        <p class="muted">Finds the files and sizes. Do this again later to look for updates.</p>
        {#if mine?.sizes}
          <table class="kv">
            <tbody>
              <tr><td>Downloads (estimate)</td><td>{formatBytes(mine.sizes.downloadBytes)}</td></tr>
              <tr><td>Installed mods (estimate)</td><td>{formatBytes(mine.sizes.modsBytes)}</td></tr>
            </tbody>
          </table>
        {/if}
        <button class:primary={!mine?.sizes} disabled={!ready} onclick={() => start("details")}>Get details</button>
      </div>

      <div class="card">
        <h2>2. Install</h2>
        {#if nexus?.account && !nexus.account.premium}
          <p>
            You have a Free Nexus account. Pages will open in your browser one at a time. On each, click
            <strong>Slow download</strong>.
          </p>
          <p class="muted small">
            During the install, this app opens Nexus download links. Your own setting is put back when it ends.
          </p>
        {/if}
        {#if current.installedVersion}
          <div class="msg warn">
            <p><strong>Updating this mod list could make your saved games unplayable.</strong></p>
            <p>
              The app copies your saves first, and you can put them back with Saved games… on My mod lists. But a
              copy may not work with the updated mods either, and the app can't go back to the older mods. Finishing
              your current game first is safest.
            </p>
            {#if current.saves}
              <button onclick={() => revealItemInDir(current!.saves!).catch((e) => (error = errorText(e)))}>
                Show my saves
              </button>
            {/if}
            <label class="tick">
              <input type="checkbox" bind:checked={agreed} />
              <span>I understand that my saved games may stop working.</span>
            </label>
          </div>
        {/if}
        <button
          class:primary={!!mine?.sizes}
          disabled={!ready || (!!current.installedVersion && !agreed)}
          onclick={() => start("install")}
        >
          {failed.length ? "Install again (retries failed mods)" : "Install or continue"}
        </button>
      </div>
    {/if}
  {/if}

  {#if running && !mine}
    <div class="msg warn">The app is busy with another task. Wait for it to finish.</div>
  {/if}

  {#if running && mine}
    <div class="card">
      <div class="row spread">
        <h2>{mine.preparing ?? (mine.kind === "install" && mine.progress.phase === "starting" ? "Checking what is already here…" : phases[mine.progress.phase])}</h2>
        <button disabled={mine.stopping} onclick={() => api.stopInstall()}>
          {mine.stopping ? "Stopping…" : "Stop"}
        </button>
      </div>
      {#if mine.copy?.totalBytes}
        <div class="progress"><div style="width: {Math.min(100, (mine.copy.doneBytes / mine.copy.totalBytes) * 100)}%"></div></div>
        <span class="muted small">{formatBytes(mine.copy.doneBytes)} of {formatBytes(mine.copy.totalBytes)}</span>
      {/if}
      {#if mine.progress.total}
        <div class="progress"><div style="width: {pct}%"></div></div>
        <span class="muted small">
          {mine.progress.phase === "details" && !mine.mods.length
            ? `${Math.round(pct)}%`
            : `${mine.progress.done} of ${mine.progress.total} mods`}
        </span>
      {/if}
    </div>

    {#if mine.page}
      <div class="card waiting">
        <h2>Your turn: click “Slow download”</h2>
        <p>{mine.page.name ?? "The Nexus page that just opened"}</p>
        <button onclick={() => openUrl(mine!.page!.url).catch((e) => (error = errorText(e)))}>
          Open the page again
        </button>
      </div>
    {/if}

    {#if tracked?.active.length}
      <div class="card">
        <h2>Downloading now</h2>
        {#each tracked.active as a}
          <div class="item">
            <div class="grow">
              <div class="file"><span>{a.name}{a.file ? ` (${a.file})` : ""}</span><strong>{formatSpeed(a.bytesPerSecond)}</strong></div>
              {#if a.totalBytes}
                <div class="progress"><div style="width: {Math.min(100, (a.doneBytes / a.totalBytes) * 100)}%"></div></div>
              {/if}
              <span class="muted small">{formatBytes(a.doneBytes)}{a.totalBytes ? ` of ${formatBytes(a.totalBytes)}` : ""}</span>
            </div>
          </div>
        {/each}
      </div>
    {/if}

    {#if otherRows.length}
      <div class="card">
        <h2>Now</h2>
        {#each otherRows.slice(0, 15) as m (m.name)}
          <div class="item"><span>{m.name}</span><span class="muted small">{amount(m)}</span></div>
        {/each}
      </div>
    {/if}
  {/if}

  {#if mine?.outcome && !running}
    {#if mine.outcome.ok}
      <div class="msg ok">{mine.outcome.message}</div>
    {:else}
      <ErrorBox text={mine.outcome.message} kind="warn" />
    {/if}
    {#if mine.outcome.ok && mine.kind === "install"}
      <div><button class="primary" onclick={() => next(chosen)}>Next: Configure</button></div>
    {/if}
    {#if !mine.outcome.ok && mine.outcome.details}
      <details class="card">
        <summary>Technical details</summary>
        <pre>{mine.outcome.details}</pre>
      </details>
    {/if}
  {/if}

  {#if tracked}
    <div class="card">
      <div class="row spread">
        <h2>{tracked.modsDone} of {tracked.modsTotal} mods downloaded</h2>
        {#if running && tracked.bytesPerSecond !== null}
          <span class="muted">{formatSpeed(tracked.bytesPerSecond)} in total</span>
        {/if}
      </div>
      <div class="progress">
        <div style="width: {tracked.totalBytes ? Math.min(100, (tracked.doneBytes / tracked.totalBytes) * 100) : 0}%"></div>
      </div>
      <p class="muted small">
        {formatBytes(tracked.doneBytes)} of {formatBytes(tracked.totalBytes)}.
        {running || mine?.downloads
          ? `Kept from before: ${tracked.modsBefore} finished ${tracked.modsBefore === 1 ? "mod" : "mods"} and ${tracked.partsBefore} half-finished ${tracked.partsBefore === 1 ? "file" : "files"} (${formatBytes(tracked.bytesBefore)}).`
          : ""}
        Counted from the files on your disk.
      </p>
      {#if tracked.restarted.length}
        <div class="msg warn">
          Started over ({tracked.restarted.length}): {tracked.restarted.slice(0, 10).join(", ")}{tracked.restarted.length > 10 ? "…" : ""}
        </div>
      {:else if running || mine?.downloads}
        <p class="small">No download has started over in this run.</p>
      {/if}
      <div class="row">
        <select class="pick" aria-label="Which mods to show" bind:value={filter}>
          <option value="all">All mods ({tracked.rows.length})</option>
          <option value="done">Downloaded ({tracked.modsDone})</option>
          <option value="downloading">Downloading ({tracked.rows.filter((r) => r.state === "downloading").length})</option>
          <option value="left">
            Not downloading yet ({tracked.rows.filter((r) => r.state === "waiting" || r.state === "started").length})
          </option>
        </select>
        {#if !running}<button disabled={looking} onclick={look}>{looking ? "Counting…" : "Count again"}</button>{/if}
      </div>
      <div class="list">
        {#each shownRows as r}
          <div class="item">
            <span class:muted={r.state === "waiting"}>{r.state === "done" ? "✓ " : ""}{r.name}</span>
            <span class="muted small">{rowText(r)}</span>
          </div>
        {:else}
          <p class="muted small">None.</p>
        {/each}
      </div>
    </div>
  {:else if current && !current.problem && !running && begun[chosen]}
    <div>
      <button disabled={looking} onclick={look}>{looking ? "Counting…" : "Count finished downloads"}</button>
    </div>
  {/if}

  {#if failed.length}
    <div class="card">
      <h2>Failed ({failed.length})</h2>
      {#each failed as m (m.name)}
        <div class="item"><span>{m.name}</span><span class="muted small why">{m.error}</span></div>
      {/each}
    </div>
  {/if}

  {#if mine?.mods.length}
    <div>
      <button onclick={() => (showAll = !showAll)}>
        {showAll ? "Hide all mods" : `Show all mods (${mine.mods.length})`}
      </button>
    </div>
    {#if showAll}
      <div class="card">
        {#each mine.mods as m (m.name)}
          <div class="item">
            <span>{m.name}</span>
            <span class="muted small">{m.error ? "Failed" : amount(m)}</span>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</section>

<style>
  .msg.warn {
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
    margin-top: 8px;
  }
  .tick {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    margin-top: 10px;
  }
  .list {
    max-height: 320px;
    overflow: auto;
    margin-top: 10px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .file {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 6px;
  }
  .file strong {
    white-space: nowrap;
  }
  .pick {
    width: auto;
  }
  .small {
    font-size: 12px;
  }
  .spread {
    justify-content: space-between;
  }
  .waiting {
    border-color: var(--accent);
  }
  .item {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }
  .why {
    overflow-wrap: anywhere;
    text-align: right;
    max-width: 60%;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 12px;
  }
  summary {
    cursor: pointer;
  }
</style>
