<script lang="ts">
  // Add the user's own mods to one list, and choose where they load.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type ListedInstance, type ModChoice, type OwnMod } from "../api";

  let { id, close }: { id: string; close: () => void } = $props();

  let list = $state<ListedInstance | null>(null);
  let mods = $state<OwnMod[]>([]);
  let saved = $state("");
  let listMods = $state<ModChoice[]>([]);
  let agreed = $state(false);
  let loading = $state(true);
  let working = $state("");
  let error = $state("");
  let done = $state("");
  let problems = $state<{ name: string; why: string }[]>([]);
  let removing = $state("");
  // Mods whose parts are shown. With a few mods, all are.
  let openIds = $state<Record<string, boolean>>({});
  let finding = $state<Record<string, string>>({});
  let dragging = $state("");
  let cards: HTMLElement[] = $state([]);

  let changed = $derived(!loading && JSON.stringify(mods) !== saved);
  let ready = $derived((!list?.installedVersion || agreed) && !working);
  let categories = $derived([...new Set(listMods.map((m) => m.category))]);

  const words = (s: string) => s.replace(/([a-z])([A-Z])/g, "$1 $2");
  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const isArchive = (f: string) => /\.(bsa|ba2)$/i.test(f);
  const isScript = (f: string) => /\.omwscripts$/i.test(f);
  let next = $derived(list?.next === "install" ? "Next: run Install, then Configure." : "Next: run Configure.");

  // Folders with plugins in them, when none of the ticked folders has one. Mods
  // often keep their plugins only in choices such as "01 …", and the app ticks
  // just the main folder.
  function choices(m: OwnMod): string[] {
    const used = m.folders.some((f) => f.on && f.plugins.some((p) => p.use !== "off"));
    if (used) return [];
    return m.folders.filter((f) => !f.on && f.plugins.length > 0).map((f) => f.path || "Main files");
  }

  async function refresh() {
    list = (await api.listInstances()).find((i) => i.id === id) ?? null;
    mods = await api.getOwn(id);
    saved = JSON.stringify(mods);
  }

  onMount(async () => {
    try {
      await refresh();
      listMods = await api.getMods(id);
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  });

  async function add(folders: boolean) {
    error = done = "";
    problems = [];
    try {
      const picked = await open({
        multiple: true,
        directory: folders,
        title: folders ? "Select one or more mod folders" : "Select one or more mod files",
        filters: folders ? undefined : [{ name: "Mods", extensions: ["zip", "7z", "rar", "gz", "tgz"] }],
      });
      const all = picked === null ? [] : Array.isArray(picked) ? picked : [picked];
      let added = 0;
      for (const [i, path] of all.entries()) {
        working = `Adding ${i + 1} of ${all.length}: ${fileName(path)}`;
        // One bad file doesn't stop the others.
        try {
          await api.addOwn(id, path, agreed);
          added++;
        } catch (e) {
          problems.push({ name: fileName(path), why: errorText(e) });
        }
      }
      if (all.length) await refresh();
      if (added) done = `${added === 1 ? "1 mod" : `${added} mods`} added. ${next}`;
    } catch (e) {
      error = errorText(e);
    } finally {
      working = "";
    }
  }

  async function save() {
    error = done = "";
    working = "Saving…";
    try {
      await api.saveOwn(id, $state.snapshot(mods) as OwnMod[], agreed);
      await refresh();
      done = `Saved. ${next}`;
    } catch (e) {
      error = errorText(e);
    } finally {
      working = "";
    }
  }

  async function remove(m: OwnMod) {
    error = done = "";
    working = "Deleting…";
    try {
      await api.removeOwn(id, m.id, agreed);
      await refresh();
      done = `${m.name} was removed. ${next}`;
    } catch (e) {
      error = errorText(e);
    } finally {
      working = "";
      removing = "";
    }
  }

  function moveTo(from: number, to: number) {
    to = Math.max(0, Math.min(mods.length - 1, to));
    if (to === from) return;
    const [m] = mods.splice(from, 1);
    mods.splice(to, 0, m);
  }

  const isOpen = (m: OwnMod) => openIds[m.id] ?? (mods.length <= 3 || choices(m).length > 0);
  const nameOf = (key: string) => listMods.find((l) => l.key === key)?.name ?? key;
  function where(m: OwnMod): string {
    if (!m.on) return "Not used";
    return m.place.at === "end" ? "After the whole list" : `${m.place.at === "before" ? "Before" : "After"} ${nameOf(m.place.key)}`;
  }

  // The list's mods that match what was typed, and the chosen one.
  function shown(m: OwnMod): ModChoice[] {
    const q = (finding[m.id] ?? "").trim().toLowerCase();
    return q ? listMods.filter((l) => l.key === m.place.key || l.name.toLowerCase().includes(q)) : listMods;
  }
  function find(m: OwnMod, text: string) {
    finding[m.id] = text;
    const q = text.trim().toLowerCase();
    const first = q && listMods.find((l) => l.name.toLowerCase().includes(q));
    if (first) m.place.key = first.key;
  }

  // Dragging by the handle, with the mouse or a finger.
  function grab(e: PointerEvent, m: OwnMod) {
    if (e.button !== 0) return;
    dragging = m.id;
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    // preventDefault stops the click from focusing it, so the arrow keys would scroll the page.
    e.preventDefault();
    handle.focus({ preventScroll: true });
  }
  function drag(e: PointerEvent) {
    if (!dragging) return;
    const from = mods.findIndex((m) => m.id === dragging);
    // The first card whose middle is below the pointer.
    let to = cards.findIndex((c) => {
      const r = c?.getBoundingClientRect();
      return r && e.clientY < r.top + r.height / 2;
    });
    if (to === -1) to = mods.length - 1;
    else if (to > from) to -= 1;
    moveTo(from, to);
  }
  function drop() {
    dragging = "";
  }
  function keys(e: KeyboardEvent, i: number) {
    const to = { ArrowUp: i - 1, ArrowDown: i + 1, Home: 0, End: mods.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    moveTo(i, to);
    // Keep the handle focused where the mod went.
    queueMicrotask(() => cards[Math.max(0, Math.min(mods.length - 1, to))]?.querySelector<HTMLElement>(".handle")?.focus());
  }
</script>

<section class="page">
  <header>
    <button onclick={close}>Back to My mod lists</button>
    <h1>My own mods{list ? `: ${list.name}` : ""}</h1>
    <p class="muted">Add mods that aren't part of the list. The app makes its own copy, so your files stay as they are.
      It opens .zip, .7z and .rar files.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}
  {#if working}<div class="msg">{working}</div>{/if}
  {#if problems.length}
    <div class="msg err flow">
      <strong>These weren't added:</strong>
      <ul>
        {#each problems as p}<li><strong>{p.name}:</strong> {p.why}</li>{/each}
      </ul>
    </div>
  {/if}

  {#if loading}
    <p class="muted">Loading…</p>
  {:else}
    <div class="msg warn flow">
      <ul>
        <li>
          <strong>Saved games:</strong> adding, moving or removing mods could make your saved games unplayable. Copy your
          saves first.
        </li>
        <li>
          <strong>Other mods:</strong> your mods may not work with the list. Configure warns you about missing mod files, but
          the app can't spot every problem.
        </li>
      </ul>
      {#if list?.installedVersion}
        <label class="tick">
          <input type="checkbox" bind:checked={agreed} />
          <span>I understand that my saved games may stop working.</span>
        </label>
      {/if}
      <div class="row">
        <button class="primary" disabled={!ready || changed} onclick={() => add(false)}>Add mod files…</button>
        <button disabled={!ready || changed} onclick={() => add(true)}>Add folders…</button>
        <button class="primary" disabled={!ready || !changed} onclick={save}>Save changes</button>
        {#if changed}
          <button disabled={!!working} onclick={() => (mods = JSON.parse(saved))}>Undo changes</button>
        {/if}
      </div>
    </div>

    {#if mods.length > 3}
      <div class="row">
        <button onclick={() => (openIds = Object.fromEntries(mods.map((m) => [m.id, true])))}>Show all parts</button>
        <button onclick={() => (openIds = Object.fromEntries(mods.map((m) => [m.id, false])))}>Hide all parts</button>
      </div>
    {/if}

    {#each mods as m, i (m.id)}
      <div class="card" class:slim={!isOpen(m)} class:lifted={dragging === m.id} bind:this={cards[i]}>
        <div class="top">
          <span class="name">
            {#if mods.length > 1}
              <button
                class="handle"
                title="Drag to move, or use the arrow keys"
                aria-label="Move {m.name}: drag, or use the arrow keys, Home and End"
                onpointerdown={(e) => grab(e, m)}
                onpointermove={drag}
                onpointerup={drop}
                onpointercancel={drop}
                onkeydown={(e) => keys(e, i)}>⠿</button
              >
            {/if}
            <label class="tick">
              <input type="checkbox" bind:checked={m.on} />
              <strong class:muted={!m.on}>{m.name}</strong>
            </label>
          </span>
          <span class="row">
            <button disabled={i === 0} onclick={() => moveTo(i, 0)} aria-label="Move {m.name} to the top">Top</button>
            <button disabled={i === 0} onclick={() => moveTo(i, i - 1)} aria-label="Move {m.name} up">Up</button>
            <button disabled={i === mods.length - 1} onclick={() => moveTo(i, i + 1)} aria-label="Move {m.name} down">Down</button>
            <button disabled={i === mods.length - 1} onclick={() => moveTo(i, mods.length - 1)} aria-label="Move {m.name} to the bottom">Bottom</button>
            <button disabled={!ready || changed} onclick={() => (removing = m.id)}>Remove…</button>
          </span>
        </div>
        {#if !isOpen(m)}
          <div class="line muted small">
            <span>{where(m)}</span>
            <button class="link" onclick={() => (openIds[m.id] = true)}>Show parts and where it loads</button>
          </div>
        {/if}

        {#if removing === m.id}
          <div class="msg warn flow">
            <p><strong>Delete the app's copy of {m.name}? This can't be undone.</strong></p>
            <p>The file or folder you added it from is not deleted.</p>
            <div class="row">
              <button class="danger" disabled={!ready} onclick={() => remove(m)}>Delete for good</button>
              <button disabled={!!working} onclick={() => (removing = "")}>Cancel</button>
            </div>
          </div>
        {/if}

        {#if m.on && isOpen(m)}
          {#if mods.length > 3}
            <button class="link small" onclick={() => (openIds[m.id] = false)}>Hide parts</button>
          {/if}
          <div class="line">
            <span>Loads</span>
            <select
              aria-label="Where {m.name} loads"
              bind:value={m.place.at}
              onchange={() => {
                if (m.place.at === "end") m.place.key = "";
                else m.place.key ||= listMods[0]?.key ?? "";
              }}
            >
              <option value="end">after the whole list</option>
              <option value="before" disabled={!listMods.length}>before</option>
              <option value="after" disabled={!listMods.length}>after</option>
            </select>
            {#if m.place.at !== "end"}
              <input
                class="find"
                type="search"
                placeholder="Find a mod"
                aria-label="Find the mod to place {m.name} next to"
                value={finding[m.id] ?? ""}
                oninput={(e) => find(m, e.currentTarget.value)}
              />
              <select class="wide" aria-label="Mod to place {m.name} next to" bind:value={m.place.key}>
                {#if !listMods.some((l) => l.key === m.place.key)}
                  <option value={m.place.key}>{m.place.key} (not on the list now)</option>
                {/if}
                {#each categories as c (c)}
                  <optgroup label={words(c)}>
                    {#each shown(m).filter((l) => l.category === c) as l (l.key)}
                      <option value={l.key}>{l.name}{l.off ? " (off)" : ""}</option>
                    {/each}
                  </optgroup>
                {/each}
              </select>
            {/if}
          </div>

          {#if m.folders.length > 1}
            <p class="muted small">This mod has several parts. Tick the ones you want. Its readme may say which.</p>
          {/if}
          {@const unticked = choices(m)}
          {#if unticked.length > 0}
            <div class="msg warn">
              None of the parts you ticked has a plugin, so this mod's plugins won't load. {unticked.length > 1
                ? "Tick one of these parts. They are usually choices, so its readme says which one to use: "
                : "Tick this part to use it: "}{unticked.join(", ")}.
            </div>
          {/if}
          {#each m.folders as f (f.path)}
            <div class="part">
              {#if m.folders.length > 1}
                <label class="tick">
                  <input type="checkbox" bind:checked={f.on} />
                  <span>{f.path || "Main files"}</span>
                </label>
              {/if}
              {#if f.on || m.folders.length === 1}
                {#each f.plugins as p (p.file)}
                  <div class="line">
                    <select aria-label="Use {p.file}" bind:value={p.use}>
                      <option value="on">Use</option>
                      {#if !isArchive(p.file) && !isScript(p.file)}<option value="grass">Use as grass</option>{/if}
                      <option value="off">Don't use</option>
                    </select>
                    <span class:muted={p.use === "off"}>{p.file}</span>
                  </div>
                {/each}
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    {:else}
      <p class="muted">You haven't added any mods to this list.</p>
    {/each}
    {#if mods.length > 1}
      <p class="muted small">
        If two mods load in the same place, the lower one wins. Drag a mod by its handle, or use Top, Up, Down and Bottom, to
        change that. Then save.
      </p>
    {/if}
  {/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .flow {
    white-space: normal;
  }
  .top,
  .line,
  .tick {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .top {
    justify-content: space-between;
  }
  .name {
    display: flex;
    gap: 8px;
    align-items: center;
    min-width: 0;
  }
  .handle {
    cursor: grab;
    touch-action: none;
    padding: 2px 8px;
    font-size: 16px;
    line-height: 1;
  }
  .slim {
    padding-top: 8px;
    padding-bottom: 8px;
  }
  .slim .line {
    margin: 2px 0 0;
  }
  .lifted {
    outline: 2px solid var(--accent, #d9a441);
  }
  .lifted .handle {
    cursor: grabbing;
  }
  .find {
    width: 140px;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--accent, #d9a441);
    text-decoration: underline;
    cursor: pointer;
  }
  .line {
    margin: 6px 0;
  }
  .tick {
    margin: 6px 0;
  }
  .wide {
    min-width: 0;
    max-width: 420px;
  }
  .part {
    margin-left: 4px;
  }
  ul {
    margin: 4px 0;
    padding-left: 20px;
  }
  .small {
    font-size: 12px;
  }
</style>
