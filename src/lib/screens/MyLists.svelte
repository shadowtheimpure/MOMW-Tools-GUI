<script lang="ts">
  import { onMount } from "svelte";
  import { open as pick } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, type InstallSnapshot, type ListedInstance, type PlaySnapshot } from "../api";
  import { checkUpdates, hasUpdate, updates } from "../updates.svelte";
  import StorageBox from "./Storage.svelte";
  import Unfinished from "./Unfinished.svelte";

  type Step = ListedInstance["next"];
  let {
    portable,
    setupNext,
    open,
    add,
    chooseMods,
    ownMods,
  }: {
    portable: boolean;
    setupNext: () => void;
    open: (step: Step, id: string) => void;
    add: () => void;
    chooseMods: (id: string) => void;
    ownMods: (id: string) => void;
  } = $props();

  let instances = $state<ListedInstance[]>([]);
  let job = $state<InstallSnapshot | null>(null);
  let game = $state<PlaySnapshot | null>(null);
  let loaded = $state(false);
  let error = $state("");
  let done = $state("");
  let removing = $state("");
  let storage = $state("");
  let working = $state(false);
  let checking = $state(false);

  const labels: Record<Step, string> = { install: "Install", configure: "Configure", play: "Play" };

  async function refresh() {
    try {
      instances = await api.listInstances();
    } catch (e) {
      error = errorText(e);
    } finally {
      loaded = true;
    }
  }

  onMount(() => {
    const stops: (() => void)[] = [];
    let gone = false;
    const keep = (stop: () => void) => (gone ? stop() : stops.push(stop));
    (async () => {
      try {
        keep(
          await api.onInstallRun((s) => {
            const ended = job?.running && !s.running;
            job = s;
            if (ended) void refresh();
          }),
        );
        keep(await api.onPlay((s) => (game = s)));
        job = await api.getInstall();
        game = await api.getPlay();
      } catch (e) {
        error = errorText(e);
      }
      await refresh();
    })();
    return () => {
      gone = true;
      stops.forEach((s) => s());
    };
  });

  const jobHere = (id: string) => !!job?.running && job.instance === id;
  const playingHere = (id: string) => !!game?.running && game.instance === id;

  function status(i: ListedInstance): string {
    if (playingHere(i.id)) return "The game is running";
    if (jobHere(i.id)) return job?.kind === "configure" ? "Configuring now" : "Installing now";
    if (i.next === "install") return "Mods not fully installed";
    if (i.next === "play") return "Ready to play";
    return i.mode === "standard" ? "OpenMW isn't set up for this list right now" : "Not configured yet";
  }

  /** The screen that shows what is going on, or the next step. */
  function step(i: ListedInstance): Step {
    if (playingHere(i.id)) return "play";
    if (jobHere(i.id)) return job?.kind === "configure" ? "configure" : "install";
    return i.next;
  }

  async function remove(i: ListedInstance) {
    error = done = "";
    working = true;
    try {
      await api.forgetInstance(i.id);
      done = `“${i.name}” was removed from the app. No files were deleted.`;
    } catch (e) {
      error = errorText(e);
    } finally {
      working = false;
      removing = "";
      await refresh();
    }
  }

  async function check() {
    error = done = "";
    checking = true;
    try {
      await checkUpdates();
      await refresh();
      const n = instances.filter(hasUpdate).length;
      const compared = instances.filter((i) => ["current", "available"].includes(updates.found[i.id]?.status));
      if (n) done = n === 1 ? "1 mod list has an update." : `${n} mod lists have updates.`;
      else if (compared.length) done = "No updates found.";
      else done = "There are no installed mod lists that can be checked.";
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  async function openPortable() {
    error = done = "";
    try {
      const p = await pick({ directory: true, multiple: false, title: "Select the portable folder" });
      if (typeof p !== "string") return;
      await api.openPortable(p);
    } catch (e) {
      error = errorText(e);
    }
    await refresh();
  }
</script>

<section class="page">
  <header>
    <h1>My mod lists</h1>
    <p class="muted">Everything you have set up with this app.</p>
  </header>

  {#if instances.length}
    <div><button disabled={checking} onclick={check}>{checking ? "Checking…" : "Check for updates"}</button></div>
  {/if}

  {#if error}<div class="msg err">{error}</div>{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}

  <Unfinished {setupNext} {open} setupsOnly />

  {#each instances as i (i.id)}
    <div class="card">
      <div class="top">
        <div class="grow">
          <h2>{i.name}</h2>
          <div class="tags">
            <span class="tag">{i.mode === "portable" ? "Portable" : "Standard"}</span>
            {#if hasUpdate(i)}<span class="tag on">Update available</span>{/if}
            {#if i.active}<span class="tag on">Active</span>{/if}
            {#if !i.problem}<span class="muted">{status(i)}</span>{/if}
          </div>
        </div>
        {#if !i.problem}
          <button class="primary" onclick={() => open(step(i), i.id)}>
            {jobHere(i.id) || playingHere(i.id) ? "Show" : labels[i.next]}
          </button>
        {:else if portable}
          <button class="primary" onclick={openPortable}>Find the folder…</button>
        {/if}
      </div>
      {#if i.folder}<div class="mono path muted">{i.folder}</div>{/if}
      {#if i.problem}
        <div class="msg warn">
          {i.problem}{i.mode === "portable" ? " If you moved it, find its folder. If it's gone, remove it." : ""}
        </div>
      {/if}

      {#if i.installedVersion}<div class="muted">Version {i.installedVersion}</div>{/if}
      {#if hasUpdate(i)}
        <div class="msg warn">
          <p><strong>Updating could make your saved games unplayable.</strong></p>
          <p>
            Version {updates.found[i.id].latest} is out. All lists share one version number, so it may not change this
            list. You don't have to update.
          </p>
          <button disabled={!!job?.running || playingHere(i.id)} onclick={() => open("install", i.id)}>Update…</button>
        </div>
      {:else if updates.found[i.id]?.status === "gone"}
        <div class="msg warn">This list is no longer on Modding-OpenMW.com, so it can't be updated.</div>
      {:else if updates.found[i.id]?.status === "unknown"}
        <div class="msg warn">The app couldn't tell if this list has an update.</div>
      {/if}

      {#if removing === i.id}
        <div class="ask">
          <p>
            <strong>Remove “{i.name}” from the app?</strong> No files are deleted.
            {#if i.mode === "portable"}
              If you have its folder, you can add it back with “Open a portable folder…”.
            {:else}
              The app forgets which mods it installed here and its copies of your earlier settings, so it can't simply
              be added back. A new setup in the same folder may download mods again.
              {#if i.active}OpenMW stays set up for this list. To change that, use Earlier settings on the Configure
                screen first.{/if}
            {/if}
          </p>
          <div class="row">
            <button class="danger" disabled={working} onclick={() => remove(i)}>Remove from the app</button>
            <button onclick={() => (removing = "")}>Cancel</button>
          </div>
        </div>
      {:else if storage === i.id}
        <StorageBox list={i} busy={!!job?.running} close={() => (storage = "")} />
      {:else}
        <div class="row actions">
          {#if i.folder && !i.problem}
            <button onclick={() => revealItemInDir(i.folder!).catch((x) => (error = errorText(x)))}>
              Show folder
            </button>
          {/if}
          {#if !i.problem}
            <button disabled={jobHere(i.id) || playingHere(i.id)} onclick={() => chooseMods(i.id)}>Choose mods…</button>
            <button disabled={jobHere(i.id) || playingHere(i.id)} onclick={() => ownMods(i.id)}>My own mods…</button>
            <button disabled={!!job?.running} onclick={() => (storage = i.id)}>Storage…</button>
          {/if}
          <button
            disabled={jobHere(i.id) || playingHere(i.id)}
            onclick={() => {
              done = error = "";
              removing = i.id;
            }}
          >
            Remove…
          </button>
        </div>
      {/if}
    </div>
  {:else}
    {#if loaded}<div class="card"><p class="muted">No mod lists yet.</p></div>{/if}
  {/each}

  <div class="row">
    <button onclick={add}>Set up a new mod list</button>
    {#if portable}<button onclick={openPortable}>Open a portable folder…</button>{/if}
  </div>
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
  .top {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .grow {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .tags {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
    margin: 4px 0 8px;
  }
  .tag {
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 1px 8px;
    font-size: 12px;
  }
  .tag.on {
    border-color: var(--accent);
    color: var(--accent);
  }
  .path {
    overflow-wrap: anywhere;
  }
  .actions,
  .ask {
    margin-top: 10px;
  }
</style>
