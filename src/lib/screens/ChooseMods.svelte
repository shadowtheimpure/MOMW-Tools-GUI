<script lang="ts">
  // Turn mods of one list on or off.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText, type ListedInstance, type ModChoice } from "../api";

  let { id, close }: { id: string; close: () => void } = $props();

  let list = $state<ListedInstance | null>(null);
  let mods = $state<ModChoice[]>([]);
  let on = $state<Record<string, boolean>>({});
  let search = $state("");
  let onlyOff = $state(false);
  let agreed = $state(false);
  let loading = $state(true);
  let working = $state(false);
  let error = $state("");
  let done = $state("");

  let shown = $derived(
    mods.filter(
      (m) =>
        (!onlyOff || !on[m.key]) && `${m.name} ${m.category}`.toLowerCase().includes(search.trim().toLowerCase()),
    ),
  );
  let groups = $derived([...new Set(shown.map((m) => m.category))]);
  let off = $derived(mods.filter((m) => !on[m.key]));
  let turnedOff = $derived(mods.filter((m) => !m.off && !on[m.key]).length);
  let turnedOn = $derived(mods.filter((m) => m.off && on[m.key]).length);
  let changed = $derived(turnedOff + turnedOn > 0);
  const count = (n: number) => (n === 1 ? "1 mod" : `${n} mods`);

  // Folder-style names, such as "MeshReplacers".
  const words = (s: string) => s.replace(/([a-z])([A-Z])/g, "$1 $2");

  async function load() {
    try {
      list = (await api.listInstances()).find((i) => i.id === id) ?? null;
      mods = await api.getMods(id);
      on = Object.fromEntries(mods.map((m) => [m.key, !m.off]));
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }
  onMount(load);

  async function save() {
    error = done = "";
    working = true;
    try {
      await api.saveMods(
        id,
        off.map((m) => m.key),
        agreed,
      );
      const install = turnedOn > 0 || list?.next === "install";
      done = install ? "Saved. Next: run Install, then Configure." : "Saved. Next: run Configure.";
      agreed = false;
      await load();
    } catch (e) {
      error = errorText(e);
    } finally {
      working = false;
    }
  }
</script>

<section class="page">
  <header>
    <button onclick={close}>Back to My mod lists</button>
    <h1>Choose mods{list ? `: ${list.name}` : ""}</h1>
    <p class="muted">Untick the mods you don't want. You can turn them on again at any time.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}

  {#if loading}
    <p class="muted">Loading the mods from Modding-OpenMW.com…</p>
  {:else if mods.length}
    <div class="card bar">
      <input placeholder="Search" aria-label="Search mods" bind:value={search} />
      <label><input type="checkbox" bind:checked={onlyOff} /> Only show mods that are off</label>
      <span class="muted">{mods.length - off.length} on, {off.length} off</span>
      <button disabled={!off.length} onclick={() => mods.forEach((m) => (on[m.key] = true))}>Turn all on</button>
    </div>

    {#if changed}
      <div class="msg warn">
        <p>
          <strong>
            {turnedOff ? `Turning off ${count(turnedOff)}.` : ""}
            {turnedOn ? `Turning on ${count(turnedOn)}.` : ""}
          </strong>
        </p>
        <ul>
          <li>
            <strong>Saved games:</strong> changing mods could make your saved games unplayable. Copy your saves first.
          </li>
          {#if turnedOff}
            <li>
              <strong>Other mods:</strong> some may need a mod you turn off. Configure warns you about missing mod files,
              but the app can't spot every case.
            </li>
          {/if}
          {#if turnedOn}
            <li><strong>Downloads:</strong> mods you turn on may have to be downloaded again.</li>
          {/if}
        </ul>
        {#if list?.installedVersion}
          <label class="tick">
            <input type="checkbox" bind:checked={agreed} />
            <span>I understand that my saved games may stop working.</span>
          </label>
        {/if}
        <button class="primary" disabled={working || (!!list?.installedVersion && !agreed)} onclick={save}>Save</button>
      </div>
    {/if}

    {#each groups as g (g)}
      <div class="card">
        <h2>{words(g)}</h2>
        {#each shown.filter((m) => m.category === g) as m (m.key)}
          <div class="item">
            <label>
              <input type="checkbox" bind:checked={on[m.key]} />
              <span class:muted={!on[m.key]}>{m.name}</span>
            </label>
            <span class="row">
              {#if !on[m.key] && m.off && m.stillDownloaded}
                <span class="muted small">Off, but still downloaded</span>
              {/if}
              <button onclick={() => openUrl(m.page).catch((e) => (error = errorText(e)))}>About</button>
            </span>
          </div>
        {/each}
      </div>
    {:else}
      <p class="muted">No mods match.</p>
    {/each}
  {/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .msg.warn {
    white-space: normal;
    position: sticky;
    top: 0;
    z-index: 1;
  }
  .bar {
    display: flex;
    gap: 14px;
    align-items: center;
    flex-wrap: wrap;
  }
  .item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 4px 0;
    border-top: 1px solid var(--line);
  }
  .item label,
  .tick {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .tick {
    margin: 10px 0;
  }
  ul {
    margin: 6px 0;
    padding-left: 20px;
  }
  .small {
    font-size: 12px;
  }
</style>
