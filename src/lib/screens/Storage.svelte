<script lang="ts">
  // Space used by one mod list, and deleting its downloads.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { api, errorText, formatBytes, type ListedInstance, type Storage } from "../api";

  let { list, busy, close }: { list: ListedInstance; busy: boolean; close: () => void } = $props();

  let info = $state<Storage | null>(null);
  let error = $state("");
  let done = $state("");
  let asking = $state<"" | "old" | "all">("");
  let working = $state(false);

  let finished = $derived(list.next !== "install");
  let bytes = $derived(asking === "old" ? (info?.oldBytes ?? 0) : (info?.downloadsBytes ?? 0));

  async function load() {
    try {
      info = await api.getStorage(list.id);
    } catch (e) {
      error = errorText(e);
    }
  }
  onMount(load);

  async function remove() {
    error = done = "";
    working = true;
    try {
      const d = await api.deleteDownloads(list.id, asking === "old");
      done = `${formatBytes(d.bytes)} freed.`;
      if (d.shared) done += ` ${formatBytes(d.shared)} of shared downloads are still kept in the shared folder.`;
      if (d.failed) error = `${d.failed} files couldn't be deleted. Another program may be using them.`;
    } catch (e) {
      error = errorText(e);
    }
    asking = "";
    await load();
    working = false;
  }
</script>

<div class="box">
  {#if error}<ErrorBox text={error} />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}
  {#if info}
    <table class="kv">
      <tbody>
        <tr><td>Installed mods</td><td>{formatBytes(info.modsBytes)}</td></tr>
        <tr><td>Downloads</td><td>{formatBytes(info.downloadsBytes)}</td></tr>
        {#if info.oldBytes !== null}
          <tr><td>Old downloads</td><td>{formatBytes(info.oldBytes)}</td></tr>
        {/if}
        {#if info.sharedBytes}
          <tr><td>Shared downloads</td><td>{formatBytes(info.sharedBytes)}</td></tr>
        {/if}
      </tbody>
    </table>
    {#if info.oldBytes === null && info.downloadsBytes}
      <p class="muted">The app can't tell which downloads are old. Get the list's details on the Install screen first.</p>
    {/if}
  {:else if !error}
    <p class="muted">Adding up the space…</p>
  {/if}

  {#if asking}
    <div class="msg warn ask">
      <p>
        <strong>
          Delete {formatBytes(bytes)} of {asking === "old" ? "old downloads" : "downloads"}? This can't be undone.
        </strong>
      </p>
      <p>
        If you change this mod list later, for example by customizing, repairing or updating it, the app may have to
        download the deleted files again. Some older files may no longer be available.
      </p>
      <p>Your installed mods, saves and settings are not deleted.</p>
      {#if info?.sharedBytes}
        <p>
          Shared downloads are only removed from this list. They stay in the shared folder, so deleting them frees no
          space. Remove unused ones on Settings.
        </p>
      {/if}
      <div class="row">
        <button class="danger" disabled={working || busy} onclick={remove}>
          {working ? "Deleting…" : "Delete for good"}
        </button>
        <button disabled={working} onclick={() => (asking = "")}>Cancel</button>
      </div>
    </div>
  {:else}
    {#if !finished && info}
      <div class="msg warn">Finish installing this list first. Its downloads are still needed.</div>
    {/if}
    <div class="row">
      {#if info?.oldBytes}
        <button disabled={!finished || busy} onclick={() => ((done = error = ""), (asking = "old"))}>
          Delete old downloads…
        </button>
      {/if}
      {#if info?.downloadsBytes}
        <button disabled={!finished || busy} onclick={() => ((done = error = ""), (asking = "all"))}>
          Delete all downloads…
        </button>
      {/if}
      <button onclick={close}>Close</button>
    </div>
  {/if}
</div>

<style>
  .box {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .ask {
    white-space: normal;
  }
</style>
