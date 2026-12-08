<script lang="ts">
  // Portable folders: check them, and find one again after it was moved.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, type CheckReport, type ListedInstance } from "../api";

  let instances = $state<ListedInstance[]>([]);
  let error = $state("");
  let reports = $state<Record<string, CheckReport>>({});

  async function refresh() {
    try {
      instances = (await api.listInstances()).filter((i) => i.mode === "portable");
    } catch (e) {
      error = errorText(e);
    }
  }
  onMount(refresh);

  async function openMoved() {
    const p = await open({ directory: true, multiple: false, title: "Select the portable folder" });
    if (typeof p !== "string") return;
    error = "";
    try {
      await api.openPortable(p);
      reports = {};
      await refresh();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function check(id: string) {
    error = "";
    try {
      reports[id] = await api.checkInstance(id);
    } catch (e) {
      error = errorText(e);
    }
  }

  const problems = (r: CheckReport) => [
    ...r.leaks,
    ...r.needs,
    ...r.missingFolders.map((m) => `Missing folder: ${m}`),
    ...r.missingFiles.map((m) => `Missing file: ${m}`),
  ];
</script>

<section class="page">
  <header>
    <h1>Portable folders</h1>
    <p class="muted">To make a new one, start on the “Choose a mod list” screen.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}

  <div class="card">
    {#each instances as i (i.id)}
      <div class="item">
        <div class="grow">
          <strong>{i.name}</strong>
          <div class="mono path muted">{i.root}</div>
        </div>
        {#if !i.problem}
          <button onclick={() => check(i.id)}>Check</button>
          <button onclick={() => revealItemInDir(i.root!).catch((x) => (error = errorText(x)))}>Show folder</button>
        {/if}
      </div>
      {#if i.problem}<div class="msg warn">{i.problem} If you moved it, use the button below.</div>{/if}
      {#if reports[i.id]}
        {#each reports[i.id].notes as n}<div class="msg warn">{n}</div>{/each}
        {#each problems(reports[i.id]) as p}
          <div class="msg warn">{p}</div>
        {:else}
          {#if !reports[i.id].notes.length}<div class="msg ok">Everything it uses is inside this folder, including saves and settings.</div>{/if}
        {/each}
      {/if}
    {:else}
      <p class="muted">None yet.</p>
    {/each}
    <button class="open" onclick={openMoved}>Open a moved folder…</button>
  </div>
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .grow {
    flex: 1;
    min-width: 200px;
  }
  .item {
    display: flex;
    gap: 10px;
    align-items: center;
    flex-wrap: wrap;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .path {
    overflow-wrap: anywhere;
  }
  .open {
    margin-top: 12px;
  }
</style>
