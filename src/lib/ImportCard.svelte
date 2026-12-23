<script module lang="ts">
  /** The chosen folders of each mod list, to continue after Stop. */
  const chosen: Record<string, { mods: string; cache: string }> = {};
</script>

<script lang="ts">
  // Brings a setup made directly with umo into a new mod list.
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import ErrorBox from "./ErrorBox.svelte";
  import { api, errorText, formatBytes, type ImportFound, type ListedInstance } from "./api";

  let { list }: { list: ListedInstance } = $props();

  // The card is made anew for each list.
  // svelte-ignore state_referenced_locally
  const before = chosen[list.id];
  let mods = $state(before?.mods ?? "");
  let cache = $state(before?.cache ?? "");
  let found = $state<ImportFound | null>(null);
  // Bound, because Svelte would otherwise close the card when it changes.
  let opened = $state(!!before);
  let looking = $state(false);
  let starting = $state(false);
  let error = $state("");

  onMount(async () => {
    if (before) return;
    try {
      cache = (await api.findUmoCache()) ?? "";
    } catch {
      // Only a suggestion; the user can choose the folder.
    }
  });

  async function choose(title: string): Promise<string | null> {
    const p = await open({ directory: true, multiple: false, title });
    if (typeof p !== "string") return null;
    found = null;
    error = "";
    return p;
  }

  async function look() {
    looking = true;
    error = "";
    found = null;
    try {
      found = await api.inspectImport(list.id, mods || null, cache || null);
    } catch (e) {
      error = errorText(e);
    } finally {
      looking = false;
    }
  }

  async function start() {
    starting = true;
    error = "";
    chosen[list.id] = { mods, cache };
    try {
      await api.startImport(list.id, mods || null, cache || null);
    } catch (e) {
      error = errorText(e);
    } finally {
      starting = false;
    }
  }
</script>

<details class="card" bind:open={opened}>
  <summary>Import an existing setup</summary>
  <p>
    If you started installing this mod list with the MOMW tools themselves, the app can copy your finished mods and
    downloads, so you don't start over. Your original folders aren't changed.
  </p>
  <p class="muted small">Close umo first. Settings, saves and customizations aren't imported.</p>

  <div class="item">
    <div class="grow">
      <strong>Mods folder</strong>
      <div class="mono path muted">{mods || "Not chosen. It's the folder you gave umo for its mods."}</div>
    </div>
    <button
      disabled={looking || starting}
      onclick={async () => (mods = (await choose("Select the folder where umo put its mods")) ?? mods)}
    >
      Choose…
    </button>
  </div>
  <div class="item">
    <div class="grow">
      <strong>umo's cache folder</strong>
      <div class="mono path muted">{cache || "Not chosen. It holds cache.db and archive-cache."}</div>
    </div>
    <button
      disabled={looking || starting}
      onclick={async () => (cache = (await choose("Select umo's cache folder")) ?? cache)}
    >
      Choose…
    </button>
  </div>

  {#if error}<ErrorBox text={error} />{/if}
  {#if found}
    <table class="kv">
      <tbody>
        <tr><td>Finished mods</td><td>{found.mods} ({formatBytes(found.modsBytes)})</td></tr>
        {#if found.unfinished}<tr><td>Mods to install again</td><td>{found.unfinished}</td></tr>{/if}
        <tr><td>Downloads</td><td>{found.downloads} ({formatBytes(found.downloadsBytes)})</td></tr>
        {#if found.doneBytes}<tr><td>Already copied</td><td>{formatBytes(found.doneBytes)}</td></tr>{/if}
        <tr><td>Space needed</td><td>{formatBytes(found.needBytes)} ({formatBytes(found.freeBytes)} free)</td></tr>
      </tbody>
    </table>
    {#if !found.hasRecords}
      <div class="msg warn">
        No umo records for this mod list were found{cache ? " in the cache folder" : ""}. Without them, umo would delete the
        mods and unpack them again, so only downloads can be imported.
      </div>
    {/if}
    {#if found.problem}<div class="msg warn">{found.problem}</div>{/if}
  {/if}

  <div class="row buttons">
    <button class:primary={!found} disabled={(!mods && !cache) || looking || starting} onclick={look}>
      {looking ? "Looking…" : "See what can be imported"}
    </button>
    {#if found && !found.problem}
      <button class="primary" disabled={looking || starting} onclick={start}>Import</button>
    {/if}
  </div>
</details>

<style>
  summary {
    cursor: pointer;
    font-weight: 600;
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
  .buttons {
    margin-top: 12px;
  }
  .path {
    overflow-wrap: anywhere;
  }
</style>
