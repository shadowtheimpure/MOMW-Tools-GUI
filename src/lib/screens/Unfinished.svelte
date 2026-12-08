<script lang="ts">
  // Setups and mod lists that aren't finished, shown on the first setup screen.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { api, errorText, type ListedInstance, type UnfinishedSetup } from "../api";
  import { continueSetup } from "../setup.svelte";

  let {
    setupNext,
    open,
    setupsOnly = false,
  }: {
    setupNext: () => void;
    open: (step: "install" | "configure", id: string) => void;
    setupsOnly?: boolean;
  } = $props();

  let setups = $state<UnfinishedSetup[]>([]);
  let todo = $state<ListedInstance[]>([]);
  let error = $state("");
  let deleting = $state("");
  let working = $state(false);

  async function load() {
    try {
      // Setups first: one that turns out to be finished joins the normal list.
      setups = await api.listUnfinished();
      if (!setupsOnly) todo = (await api.listInstances()).filter((i) => !i.problem && i.next !== "play");
    } catch (e) {
      error = errorText(e);
    }
  }
  onMount(load);

  async function resume(u: UnfinishedSetup) {
    error = "";
    working = true;
    try {
      const problem = await continueSetup(u);
      if (problem) error = problem;
      setupNext();
    } catch (e) {
      error = errorText(e);
    } finally {
      working = false;
    }
  }

  async function remove(root: string) {
    error = "";
    working = true;
    try {
      await api.deleteUnfinished(root);
    } catch (e) {
      error = errorText(e);
    } finally {
      working = false;
      deleting = "";
      await load();
    }
  }
</script>

{#if error}<ErrorBox text={error} />{/if}
{#if setups.length || todo.length}
  <div class="card">
    <h2>Continue where you left off</h2>
    {#each setups as u (u.root)}
      <div class="item">
        <div class="grow">
          <strong>{u.setup.name}</strong> <span class="muted small">Folder not finished</span>
          <div class="mono path muted">{u.root}</div>
        </div>
        {#if deleting === u.root}
          <div class="ask">
            <span>Delete the half-made OpenMW, Morrowind, mods and settings in this folder? This can't be undone.</span>
            <div class="row">
              <button class="danger" disabled={working} onclick={() => remove(u.root)}>Delete for good</button>
              <button onclick={() => (deleting = "")}>Cancel</button>
            </div>
          </div>
        {:else}
          <button class="primary" disabled={working} onclick={() => resume(u)}>Continue</button>
          <button class="danger" disabled={working} onclick={() => (deleting = u.root)}>Delete</button>
        {/if}
      </div>
    {/each}
    {#each todo as i (i.id)}
      <div class="item">
        <div class="grow">
          <strong>{i.name}</strong>
          <span class="muted small">
            {i.next === "install"
              ? "Mods not fully installed"
              : i.mode === "standard"
                ? "OpenMW isn't set up for this list right now"
                : "Not configured yet"}
          </span>
          {#if i.root}<div class="mono path muted">{i.root}</div>{/if}
        </div>
        <button onclick={() => open(i.next === "install" ? "install" : "configure", i.id)}>Continue</button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .item {
    display: flex;
    gap: 10px;
    align-items: center;
    flex-wrap: wrap;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
    min-width: 220px;
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 360px;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 12px;
  }
</style>
