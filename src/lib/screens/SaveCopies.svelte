<script lang="ts">
  // Copies of one mod list's saved games, and putting one back.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, formatAge, formatBytes, type ListedInstance, type SaveCopy } from "../api";

  let { list, busy, close }: { list: ListedInstance; busy: boolean; close: () => void } = $props();

  let copies = $state<SaveCopy[] | null>(null);
  let error = $state("");
  let done = $state("");
  let asking = $state("");
  let working = $state(false);

  async function load() {
    try {
      copies = await api.listSaveCopies(list.id);
    } catch (e) {
      error = errorText(e);
    }
  }
  onMount(load);

  async function putBack(id: string) {
    error = done = "";
    working = true;
    try {
      await api.restoreSaveCopy(list.id, id);
      done = "The saved games were put back. The ones you had before are kept as a copy too.";
    } catch (e) {
      error = errorText(e);
    }
    asking = "";
    working = false;
    await load();
  }
</script>

<div class="box">
  <p class="muted">
    Before an update or Configure, the app copies your saved games. The newest three copies are kept.
    {list.mode === "standard" ? "Standard lists share OpenMW's saved games, so a copy may include saves from other lists." : ""}
  </p>
  {#if error}<ErrorBox text={error} />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}
  {#if copies === null && !error}
    <p class="muted">Looking for copies…</p>
  {:else if copies?.length === 0}
    <p class="muted">There are no copies yet.</p>
  {:else if copies}
    {#each copies as c (c.id)}
      <div class="item">
        <span>
          {formatAge(c.madeAt)}{c.reason ? `, before ${c.reason === "Update" ? "an update" : c.reason === "Configure" ? "Configure" : "putting back a copy"}` : ""}
          <span class="muted small">· {c.files} {c.files === 1 ? "file" : "files"}, {formatBytes(c.bytes)}</span>
        </span>
        {#if asking === c.id}
          <span class="row">
            <button class="primary" disabled={working || busy} onclick={() => putBack(c.id)}>
              {working ? "Putting back…" : "Put these back"}
            </button>
            <button disabled={working} onclick={() => (asking = "")}>Cancel</button>
          </span>
        {:else}
          <button disabled={working || busy} onclick={() => (asking = c.id)}>Put back…</button>
        {/if}
      </div>
      {#if asking === c.id}
        <p class="muted small">
          Saves with the same name are replaced by the copy. Saves made later are kept. Your saves as they are now are
          copied first, so you can change your mind.
        </p>
      {/if}
    {/each}
  {/if}
  <div class="row">
    {#if list.saves}
      <button onclick={() => revealItemInDir(list.saves!).catch((e) => (error = errorText(e)))}>Show my saves</button>
    {/if}
    <button onclick={close}>Close</button>
  </div>
</div>

<style>
  .box {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .box p {
    margin: 0;
  }
  .item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }
  .small {
    font-size: 12px;
  }
</style>
