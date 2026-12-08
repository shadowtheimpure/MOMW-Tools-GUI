<script lang="ts">
  // Step 3: choose a mod list, Standard or Portable, and where its files go.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText, type ModList } from "../api";
  import { reset, setup, target } from "../setup.svelte";
  import Unfinished from "./Unfinished.svelte";

  let {
    next,
    open: openStep,
  }: { next: () => void; open: (step: "install" | "configure", id: string) => void } = $props();

  let lists = $state<ModList[]>([]);
  let loading = $state(true);
  let error = $state("");
  // Portable is hidden on systems where it hasn't been tested.
  let portable = $state(false);
  onMount(async () => {
    try {
      portable = (await api.getPlatform()).portable;
    } catch (e) {
      error = errorText(e);
    }
  });

  /** The place from Settings, unless another one was chosen. */
  async function fillFolder() {
    try {
      const s = await api.getSettings();
      if (!setup.parent && !setup.root) setup.parent = s.defaultFolder ?? "";
    } catch {
      // The user can still choose a place.
    }
  }
  onMount(fillFolder);

  async function load() {
    loading = true;
    error = "";
    try {
      lists = await api.getModLists();
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }
  onMount(load);

  async function choose(slug: string) {
    const list = lists.find((l) => l.slug === slug) ?? null;
    // Keep a name the user typed themself.
    if (list && (!setup.name || setup.name === setup.list?.title)) setup.name = list.title;
    setup.list = list;
    setup.mods = null;
    if (!list) return;
    try {
      const n = await api.countMods(list.slug);
      if (setup.list?.slug === slug) setup.mods = n;
    } catch {
      // Only the count is missing; the list can still be used.
    }
  }

  async function pickParent() {
    const p = await open({ directory: true, multiple: false, title: "Where should the new folder go?" });
    if (typeof p === "string") setup.parent = p;
  }
</script>

<section class="page">
  <header>
    <h1>Choose a mod list</h1>
    <p class="muted">Nothing is downloaded or created on this screen.</p>
  </header>

  <Unfinished setupNext={next} open={openStep} />

  {#if error}
    <ErrorBox text={error} />
    <div><button onclick={load}>Try again</button></div>
  {/if}

  <div class="card">
    <h2>Mod list</h2>
    {#if loading}
      <p class="muted">Loading the lists from Modding-OpenMW.com…</p>
    {:else if lists.length}
      <select
        aria-label="Mod list"
        value={setup.list?.slug ?? ""}
        onchange={(e) => choose(e.currentTarget.value)}
      >
        <option value="" disabled>Choose…</option>
        {#each lists as l (l.slug)}
          <option value={l.slug}>{l.title}{l.unfinished ? " (unfinished)" : ""}</option>
        {/each}
      </select>
      {#if setup.list}
        <div class="row info">
          <span class="muted">{setup.mods === null ? "" : `${setup.mods} mods`}</span>
          <button onclick={() => openUrl(setup.list!.page).catch((e) => (error = errorText(e)))}>
            About this list
          </button>
        </div>
        {#if setup.list.unfinished}
          <div class="msg warn">This list is still being worked on and may have problems.</div>
        {/if}
      {/if}
    {/if}
  </div>

  {#if portable}
    <div class="card">
      <h2>Type</h2>
      <label class="choice">
        <input type="radio" name="mode" value="standard" disabled={!!setup.root} bind:group={setup.mode} />
        <span>
          <strong>Standard</strong><br />
          <span class="muted">Uses the OpenMW and Morrowind already on this computer.</span>
        </span>
      </label>
      <label class="choice">
        <input type="radio" name="mode" value="portable" disabled={!!setup.root} bind:group={setup.mode} />
        <span>
          <strong>Portable</strong> <span class="recommended">(recommended)</span><br />
          <span class="muted">Puts OpenMW, Morrowind and the mods in one folder you can move.</span>
        </span>
      </label>
    </div>
  {/if}

  <div class="card">
    <h2>Folder</h2>
    <p class="muted">
      {setup.mode === "portable"
        ? "Everything goes in this new folder."
        : "Mods and downloads go in this folder."}
    </p>
    <label class="name">Name <input bind:value={setup.name} maxlength="60" /></label>
    <div class="row">
      {#if setup.root}
        <button onclick={() => (reset(), void fillFolder())}>Start a new one instead</button>
      {:else}
        <button onclick={pickParent}>Choose where…</button>
      {/if}
      <span class="mono path">{target() || "No place chosen yet"}</span>
    </div>
  </div>

  <div>
    <button class="primary" disabled={!setup.list || !target()} onclick={next}>Next: Locations</button>
  </div>
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  select,
  .name input {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 8px;
    min-width: 0;
  }
  select {
    width: 100%;
  }
  .info {
    margin-top: 10px;
    justify-content: space-between;
  }
  .choice,
  .name {
    display: flex;
    gap: 10px;
    padding: 6px 0;
  }
  .name {
    align-items: center;
    margin-bottom: 10px;
  }
  .name input {
    flex: 1;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .recommended {
    color: var(--err);
    font-weight: 600;
  }
</style>
