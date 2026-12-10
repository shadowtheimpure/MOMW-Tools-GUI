<script lang="ts">
  // Turn mods of one list on or off, or single plugins of a mod, such as one
  // patch among the many in MOMW Patches.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText, type ListedInstance, type ModChoice } from "../api";

  let { id, close }: { id: string; close: () => void } = $props();

  let list = $state<ListedInstance | null>(null);
  let mods = $state<ModChoice[]>([]);
  let on = $state<Record<string, boolean>>({});
  // By `key:file`, as the app saves them.
  let plugOn = $state<Record<string, boolean>>({});
  let open = $state<Record<string, boolean>>({});
  let search = $state("");
  let onlyOff = $state(false);
  let agreed = $state(false);
  let loading = $state(true);
  let working = $state(false);
  let error = $state("");
  let done = $state("");

  const pk = (m: ModChoice, file: string) => `${m.key}:${file}`;
  const plugins = (m: ModChoice) => m.plugins.map((p) => ({ ...p, key: pk(m, p.file) }));
  let query = $derived(search.trim().toLowerCase());
  const pluginMatch = (m: ModChoice) => !!query && m.plugins.some((p) => p.file.toLowerCase().includes(query));
  const someOff = (m: ModChoice) => m.plugins.some((p) => !plugOn[pk(m, p.file)]);

  let shown = $derived(
    mods.filter(
      (m) =>
        (!onlyOff || !on[m.key] || someOff(m)) &&
        (`${m.name} ${m.category}`.toLowerCase().includes(query) || pluginMatch(m)),
    ),
  );
  let groups = $derived([...new Set(shown.map((m) => m.category))]);
  let off = $derived(mods.filter((m) => !on[m.key]));
  let allPlugins = $derived(mods.flatMap(plugins));
  let turnedOff = $derived(mods.filter((m) => !m.off && !on[m.key]).length);
  let turnedOn = $derived(mods.filter((m) => m.off && on[m.key]).length);
  let plugsOff = $derived(allPlugins.filter((p) => !p.off && !plugOn[p.key]).length);
  let plugsOn = $derived(allPlugins.filter((p) => p.off && plugOn[p.key]).length);
  let changed = $derived(turnedOff + turnedOn + plugsOff + plugsOn > 0);
  const count = (n: number) => (n === 1 ? "1 mod" : `${n} mods`);
  const countP = (n: number) => (n === 1 ? "1 plugin" : `${n} plugins`);

  // Plugins that will load but need a list plugin that won't. Configure
  // stops at these.
  let broken = $derived.by(() => {
    const listed = new Set(allPlugins.map((p) => p.file.toLowerCase()));
    const loads = new Set(
      mods.filter((m) => on[m.key]).flatMap((m) => plugins(m).filter((p) => plugOn[p.key]).map((p) => p.file.toLowerCase())),
    );
    return mods
      .filter((m) => on[m.key])
      .flatMap((m) =>
        plugins(m)
          .filter((p) => plugOn[p.key])
          .map((p) => ({
            mod: m.name,
            file: p.file,
            key: p.key,
            missing: p.needs.filter((n) => listed.has(n.toLowerCase()) && !loads.has(n.toLowerCase())),
          }))
          .filter((p) => p.missing.length > 0),
      );
  });

  // Each one turned off may leave another without what it needs.
  function turnOffBroken() {
    for (let i = 0; i < 20 && broken.length > 0; i++) {
      for (const b of broken) plugOn[b.key] = false;
    }
  }

  // Folder-style names, such as "MeshReplacers".
  const words = (s: string) => s.replace(/([a-z])([A-Z])/g, "$1 $2");

  async function load() {
    try {
      list = (await api.listInstances()).find((i) => i.id === id) ?? null;
      mods = await api.getMods(id);
      on = Object.fromEntries(mods.map((m) => [m.key, !m.off]));
      plugOn = Object.fromEntries(mods.flatMap((m) => m.plugins.map((p) => [pk(m, p.file), !p.off])));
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
        [...off.map((m) => m.key), ...allPlugins.filter((p) => !plugOn[p.key]).map((p) => p.key)],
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
    <p class="muted">
      Untick the mods you don't want. Click Plugins to turn off single plugins of a mod, such as one patch. You can turn
      them on again at any time.
    </p>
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
            {plugsOff ? `Turning off ${countP(plugsOff)}.` : ""}
            {plugsOn ? `Turning on ${countP(plugsOn)}.` : ""}
          </strong>
        </p>
        <ul>
          <li>
            <strong>Saved games:</strong> changing mods could make your saved games unplayable. Copy your saves first.
          </li>
          {#if turnedOff || plugsOff}
            <li>
              <strong>Other mods:</strong> some may need a mod or plugin you turn off. Configure warns you about missing
              mod files, but the app can't spot every case.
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

    {#if broken.length}
      <div class="msg err needs">
        <p>
          <strong>These plugins need a plugin that is turned off.</strong> Configure stops until you turn them off too, or
          turn the needed mod on again.
        </p>
        <ul>
          {#each broken as b}
            <li><span class="mono">{b.file}</span> in {b.mod} needs <span class="mono">{b.missing.join(", ")}</span></li>
          {/each}
        </ul>
        <button onclick={turnOffBroken}>Turn these plugins off</button>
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
              {#if on[m.key] && someOff(m)}
                <span class="muted small">
                  {m.plugins.filter((p) => !plugOn[pk(m, p.file)]).length} of {m.plugins.length} plugins off
                </span>
              {/if}
              {#if on[m.key] && (m.plugins.length > 1 || someOff(m))}
                <button aria-expanded={!!open[m.key]} onclick={() => (open[m.key] = !open[m.key])}>Plugins</button>
              {/if}
              <button onclick={() => openUrl(m.page).catch((e) => (error = errorText(e)))}>About</button>
            </span>
          </div>
          {#if on[m.key] && (open[m.key] || pluginMatch(m))}
            <div class="plugins">
              <!-- Searching shows only the plugins that match, unless the list is open. -->
              {#each open[m.key] ? m.plugins : m.plugins.filter((p) => p.file.toLowerCase().includes(query)) as p}
                <label class:hit={!!query && p.file.toLowerCase().includes(query)}>
                  <input type="checkbox" bind:checked={plugOn[pk(m, p.file)]} />
                  <span class="mono" class:muted={!plugOn[pk(m, p.file)]}>{p.file}</span>
                </label>
              {/each}
            </div>
          {/if}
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
  .needs {
    white-space: normal;
  }
  .plugins {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 2px 0 8px 28px;
  }
  .plugins label {
    display: flex;
    gap: 10px;
    align-items: center;
    font-size: 13px;
  }
  .plugins .hit {
    color: var(--accent);
  }
</style>
