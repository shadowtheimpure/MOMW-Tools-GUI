<script lang="ts">
  // Step 8: check a list and start the game.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, type ConfigureState, type Found, type ListedInstance, type PlaySnapshot } from "../api";

  let { startWith = "", fix }: { startWith?: string; fix: (id: string) => void } = $props();

  let instances = $state<ListedInstance[]>([]);
  let chosen = $state("");
  let game = $state<PlaySnapshot | null>(null);
  let info = $state<ConfigureState | null>(null);
  let checking = $state(false);
  let starting = $state(false);
  let error = $state("");
  let found = $state<Found | null>(null);
  let validating = $state(false);

  let current = $derived(instances.find((i) => i.id === chosen) ?? null);
  let portable = $derived(current?.mode === "portable");
  let result = $derived(game && game.instance === chosen && !game.running ? game.result : null);
  let problems = $derived(
    info?.report
      ? [
          ...info.report.leaks,
          ...info.report.missingFolders.map((f) => `Missing folder: ${f.slice(f.indexOf("=") + 1)}`),
          ...info.report.needs,
          ...info.report.missingFiles.map((f) => `Missing file: ${f.slice(f.indexOf("=") + 1)}`),
        ]
      : [],
  );

  let inactive = $derived(!!info?.report?.inactive);
  let other = $derived(instances.find((i) => i.active && i.id !== chosen) ?? null);

  async function check() {
    const id = chosen;
    info = null;
    if (!id || current?.problem) return;
    checking = true;
    try {
      const i = await api.getConfigure(id);
      if (id === chosen) info = i;
    } catch (e) {
      if (id === chosen) error = errorText(e);
    } finally {
      if (id === chosen) checking = false;
    }
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    (async () => {
      const unlisten = await api.onPlay((s) => (game = s));
      if (gone) unlisten();
      else stop = unlisten;
      try {
        instances = await api.listInstances();
        game = await api.getPlay();
        const ids = [startWith, game.instance];
        const ready = instances.filter((i) => i.next === "play");
        chosen =
          ids.find((id) => instances.some((i) => i.id === id)) ?? [...instances, ...ready].at(-1)?.id ?? "";
      } catch (e) {
        error = errorText(e);
      }
      await check();
    })();
    return () => {
      gone = true;
      stop?.();
    };
  });

  async function play(anyway: boolean) {
    error = "";
    starting = true;
    try {
      await api.startPlay(chosen, anyway);
    } catch (e) {
      error = errorText(e);
    } finally {
      starting = false;
    }
  }

  async function validate() {
    const id = chosen;
    error = "";
    found = null;
    validating = true;
    try {
      const f = await api.validate(id);
      if (id === chosen) found = f;
    } catch (e) {
      if (id === chosen) error = errorText(e);
    } finally {
      validating = false;
    }
  }

  const show = (path: string) => revealItemInDir(path).catch((e) => (error = errorText(e)));
</script>

<section class="page">
  <header>
    <h1>Check and play</h1>
    <p class="muted">Checks that everything is there, then starts the game.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}

  <div class="card">
    <h2>Mod list</h2>
    {#if instances.length}
      <select
        aria-label="Mod list"
        bind:value={chosen}
        onchange={() => {
          error = "";
          found = null;
          void check();
        }}
        disabled={starting}
      >
        {#each instances as i (i.id)}
          <option value={i.id}>{i.name}{i.mode === "portable" ? " (portable)" : i.active ? " (active)" : ""}</option>
        {/each}
      </select>
      {#if current?.root}<div class="mono path muted">{current.root}</div>{/if}
      {#if current?.problem}<div class="msg warn">{current.problem}</div>{/if}
    {:else}
      <p class="muted">None yet. Create one on the “Review and create” screen.</p>
    {/if}
  </div>

  {#if current && !current.problem}
    <div class="card">
      <h2>Check</h2>
      {#if checking}
        <p class="muted">Checking…</p>
      {:else if !info?.report}
        <div class="msg warn">There are no settings to check yet. Run Configure first.</div>
        <button onclick={() => fix(chosen)}>Go to Configure</button>
      {:else if inactive}
        <div class="msg warn">
          OpenMW is set up for {other ? `“${other.name}”` : "something else"} now. Configure this mod list again before
          you play it.
        </div>
        <button onclick={() => fix(chosen)}>Go to Configure</button>
      {:else if problems.length}
        <div class="msg warn">Fix these first. The game may not start.</div>
        {#each problems.slice(0, 20) as p}<div class="item mono path">{p}</div>{/each}
        {#if problems.length > 20}<p class="muted">And {problems.length - 20} more.</p>{/if}
        <button onclick={() => fix(chosen)}>Go to Configure</button>
      {:else}
        <div class="msg ok">
          {portable ? "All files are there, and everything stays inside this folder." : "All files are there."}
        </div>
        {#if current.next === "configure"}
          <div class="msg warn">Configure hasn't finished for this mod list.</div>
        {:else if current.next === "install"}
          <div class="msg warn">Some mods aren't installed yet.</div>
        {/if}
      {/if}
      <button disabled={checking} onclick={check}>Check again</button>
    </div>

    {#if info?.report && !inactive}
      <div class="card">
        <h2>Full check</h2>
        <p class="muted">
          Looks at every file of every mod. It changes nothing. A big list can take a minute.
        </p>
        {#if found}
          {#if found.groups.some((g) => !g.minor)}
            <div class="msg warn">Problems were found. The game may not start.</div>
          {:else}
            <div class="msg ok">No problems were found.</div>
          {/if}
          <p class="muted">
            Checked {found.files.toLocaleString()} files.
          </p>
          {#each found.groups as g (g.title)}
            <h3>{g.title}{g.minor ? " (harmless)" : ""}</h3>
            {#each g.items.slice(0, 20) as p}<div class="item mono path">{p}</div>{/each}
            {#if g.items.length > 20}<p class="muted">And {g.items.length - 20} more.</p>{/if}
          {/each}
        {/if}
        <button disabled={validating || checking} onclick={validate}>
          {validating ? "Checking…" : found ? "Run the full check again" : "Run the full check"}
        </button>
      </div>
    {/if}

    <div class="card">
      <h2>Play</h2>
      {#if game?.running}
        <p>{game.instance === chosen ? "The game is running." : "Another mod list's game is running."}</p>
      {:else if problems.length}
        <button disabled={starting || checking} onclick={() => play(true)}>Play anyway</button>
      {:else}
        <button class="primary" disabled={starting || checking || inactive || !info?.report} onclick={() => play(false)}>
          {starting ? "Starting…" : "Play"}
        </button>
      {/if}
    </div>

    {#if result}
      <div class="card">
        <h2>Last time you played</h2>
        <div class="msg {result.ok ? 'ok' : 'warn'}">{result.message}</div>
        {#each result.problems as p}<div class="item mono path">{p}</div>{/each}
        {#if portable}
          {#if result.outside.length}
            <div class="msg warn">
              {"These are outside the portable folder. Another OpenMW running at the same time can also cause this."}
            </div>
            {#each result.outside as o}<div class="item mono path">{o}</div>{/each}
          {:else if result.checked}
            <div class="msg ok">
              Settings and saves stayed inside the portable folder.{result.saves
                ? ` Saves made: ${result.saves}.`
                : ""}
            </div>
          {:else}
            <div class="msg warn">The game wrote no log, so the app can't tell where its settings and saves went.</div>
          {/if}
        {/if}
        {#if result.log}<button onclick={() => show(result!.log!)}>Show the game's log</button>{/if}
      </div>
    {/if}

    {#if portable && info?.launcher}
      <div class="card">
        <h2>Play without this app</h2>
        <p class="muted">{info.launcher.endsWith(".sh")
            ? "Run this file to start the game. If it opens as text, right-click it and choose to run it as a program. It still works after you move the folder."
            : "Open this file to start the game. It still works after you move the folder."}</p>
        <div class="mono path">{info.launcher}</div>
        <button class="gap" onclick={() => show(info!.launcher!)}>Show the file</button>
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
  }
  .item {
    padding: 6px 0;
    border-top: 1px solid var(--line);
    margin-bottom: 4px;
  }
  .gap {
    margin-top: 10px;
  }
</style>