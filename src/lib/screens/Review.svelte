<script lang="ts">
  // Step 5: review the choices and create the mod list.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import {
    api,
    errorText,
    formatBytes,
    type CopyProgress,
    type ListedInstance,
    type Locations,
    type PortablePlan,
    type StandardPlan,
  } from "../api";
  import { reset, setup, target } from "../setup.svelte";
  import OneButton from "../OneButton.svelte";
  import { progress as steps } from "../progress.svelte";

  // Copied once: these can't change while this screen is open.
  const folder = target();
  const portable = setup.mode === "portable";
  const download: [string, string] | null =
    portable && setup.download ? [setup.download.path, setup.program] : null;

  let { next }: { next: () => void } = $props();

  let locations = $state<Locations | null>(null);
  let standard = $state<StandardPlan | null>(null);
  let plan = $state<PortablePlan | null>(null);
  let ticked = $state<Record<string, boolean>>({});
  let checking = $state(true);
  let working = $state(false);
  let cancelling = $state(false);
  let progress = $state<CopyProgress | null>(null);
  let error = $state("");
  let done = $state("");
  let created = $state<ListedInstance | null>(null);

  const ready = !!setup.list && !!folder;
  let engine = $derived(locations?.engines.find((e) => e.id === locations?.engine) ?? null);
  let engineText = $derived(
    download
      ? `${setup.download!.fileName} (will be unpacked into the new folder)`
      : engine
        ? `${engine.name}${portable ? " (will be copied)" : ""}`
        : "",
  );
  let errors = $derived(plan?.errors ?? standard?.errors ?? []);
  let warnings = $derived(plan?.warnings ?? standard?.warnings ?? []);
  let free = $derived(plan?.freeBytes ?? standard?.freeBytes ?? 0);
  let needed = $derived(
    plan
      ? plan.engineFileBytes +
          plan.morrowindBytes +
          plan.toolsBytes +
          plan.folders.filter((f) => f.required || ticked[f.name]).reduce((a, f) => a + f.bytes, 0)
      : 0,
  );
  let fits = $derived(!plan || Math.max(0, needed - plan.doneBytes) + plan.spareBytes <= plan.freeBytes);
  let pct = $derived(progress?.totalBytes ? Math.min(100, (progress.doneBytes / progress.totalBytes) * 100) : 0);

  async function check() {
    checking = true;
    error = "";
    try {
      locations = await api.getLocations();
      if (portable) {
        const p = await api.planPortable(folder, download);
        ticked = Object.fromEntries(p.folders.map((f) => [f.name, setup.folders ? setup.folders.includes(f.name) : f.suggested]));
        plan = p;
      } else {
        standard = await api.planStandard(folder);
      }
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    (async () => {
      const unlisten = await api.onPortableProgress((p) => (progress = p));
      if (gone) unlisten();
      else stop = unlisten;
    })();
    if (ready) void check();
    else checking = false;
    return () => {
      gone = true;
      stop?.();
    };
  });

  async function create() {
    if (!setup.list) return;
    error = "";
    working = true;
    cancelling = false;
    progress = null;
    try {
      let made: unknown;
      if (plan) {
        const folders = plan.folders.filter((f) => f.required || ticked[f.name]).map((f) => f.name);
        made = await api.createPortable(folder, setup.name, setup.list.slug, folders, download, plan.resumes);
      } else {
        made = await api.createStandard(folder, setup.name, setup.list.slug);
      }
      done = folder;
      reset();
      const id = (made as { record?: { id?: string } } | null)?.record?.id ?? "";
      steps.instances = await api.listInstances().catch(() => steps.instances);
      created = steps.instances.find((i) => i.id === id) ?? null;
      if (created) steps.focus = created.id;
    } catch (e) {
      error = errorText(e);
      // What was copied is kept, so this is now something to continue.
      const why = error;
      await check();
      error ||= why;
    } finally {
      working = false;
      progress = null;
    }
  }
</script>

<section class="page">
  <header>
    <h1>Review and create</h1>
    <p class="muted">This sets up the folder. Mods are downloaded later, in the Install step.</p>
  </header>

  {#if done}
    <div class="msg ok">Created {done}</div>
    {#if created}<OneButton list={created} />{/if}
    <div class="row">
      <button class:primary={!created} onclick={next}>{created ? "Or do it step by step: Install" : "Next: Install"}</button>
    </div>
  {:else if !ready}
    <div class="msg warn">Choose a mod list and a folder first.</div>
  {:else}
    <div class="card">
      <table class="kv">
        <tbody>
          <tr><td>Mod list</td><td>{setup.list?.title}{setup.mods === null ? "" : ` (${setup.mods} mods)`}</td></tr>
          <tr><td>Type</td><td>{portable ? "Portable" : "Standard"}</td></tr>
          <tr><td>Folder</td><td class="path">{folder}</td></tr>
          {#if locations?.morrowind}
            <tr>
              <td>Morrowind</td>
              <td class="path">{locations.morrowind.dir}{portable ? " (will be copied)" : ""}</td>
            </tr>
          {/if}
          {#if engineText}<tr><td>OpenMW</td><td class="path">{engineText}</td></tr>{/if}
          {#if plan}<tr><td>Modding tools</td><td>{formatBytes(plan.toolsBytes)} (will be copied)</td></tr>{/if}
          {#if plan?.resumes}<tr><td>Already done</td><td>{formatBytes(plan.doneBytes)}</td></tr>{/if}
          {#if plan}<tr><td>{plan.resumes ? "Total size" : "Needed now"}</td><td>{formatBytes(needed)}</td></tr>{/if}
          {#if plan || standard}<tr><td>Free space</td><td>{formatBytes(free)}</td></tr>{/if}
        </tbody>
      </table>
      <p class="muted small">
        Mods need extra space, often tens of GB. Modding-OpenMW.com doesn't give the size, so the app can't show it yet.
      </p>
    </div>

    {#if checking}<p class="muted">Checking…</p>{/if}
    {#if plan?.resumes && !working}
      <div class="msg warn">{"This folder has a setup that wasn't finished. Continue keeps the files that are complete and copies the rest. If you chose a different OpenMW, the half-made copy of OpenMW in this folder is replaced."}</div>
    {/if}
    {#each errors as e}<div class="msg err">{e}</div>{/each}
    {#each warnings as w}<div class="msg warn">{w}</div>{/each}
    {#if !fits}<div class="msg err">There isn't enough free space on this drive.</div>{/if}

    {#if plan?.folders.length}
      <div class="card">
        <h2>OpenMW folders to copy</h2>
        <p class="muted small">Untick anything that isn't part of OpenMW, such as mods.</p>
        {#each plan.folders as f (f.name)}
          <label class="tick">
            <input
              type="checkbox"
              checked={f.required || ticked[f.name]}
              disabled={f.required || working}
              onchange={(e) => (ticked[f.name] = e.currentTarget.checked)}
            />
            <span class="grow">{f.name}{f.required ? " (needed)" : ""}</span>
            <span class="muted small">{formatBytes(f.bytes)}</span>
          </label>
        {/each}
      </div>
    {/if}

    {#if working}
      <div class="card">
        <div class="progress"><div style="width: {pct}%"></div></div>
        <div class="row spread">
          <span class="muted small">
            {progress
              ? `Finished ${formatBytes(progress.doneBytes)} of ${formatBytes(progress.totalBytes)}`
              : "Preparing…"}
          </span>
          {#if portable}
            <button
              disabled={cancelling}
              onclick={() => {
                cancelling = true;
                void api.cancelPortable();
              }}
            >
              {cancelling ? "Stopping…" : "Stop"}
            </button>
          {/if}
        </div>
      </div>
    {:else if !checking}
      <div class="row">
        <button
          class="primary"
          disabled={(!plan && !standard) || errors.length > 0 || !fits}
          onclick={create}
        >
          {plan?.resumes ? "Continue" : "Create"}
        </button>
        <button onclick={check}>Check again</button>
      </div>
    {/if}
  {/if}

  {#if error}<ErrorBox text={error} />{/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 12px;
  }
  .tick {
    display: flex;
    gap: 10px;
    padding: 3px 0;
  }
  .grow {
    flex: 1;
  }
  .spread {
    justify-content: space-between;
    margin-top: 8px;
  }
</style>
