<script lang="ts">
  // Asks whether to update this app.
  import { onMount } from "svelte";
  import ErrorBox from "./ErrorBox.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "./api";
  import { appUpdate } from "./newVersion.svelte";

  let offer = $derived(appUpdate.offer!);
  let box: HTMLDialogElement;
  let working = $state(false);
  let stopping = $state(false);
  let done = $state(0);
  let total = $state(0);
  let error = $state("");

  const mb = (n: number) => `${(n / 1_000_000).toFixed(1)} MB`;

  onMount(() => {
    box.showModal();
    const off = listen<[number, number]>("app-update-progress", (e) => ([done, total] = e.payload));
    return () => void off.then((f) => f());
  });

  function close() {
    appUpdate.offer = null;
  }

  async function update() {
    error = "";
    working = true;
    stopping = false;
    done = total = 0;
    try {
      // The app closes and opens again if this works.
      await api.installAppUpdate(offer.version);
    } catch (e) {
      error = errorText(e);
      working = false;
    }
  }

  async function never() {
    try {
      await api.skipAppUpdate(offer.version);
      close();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function stop() {
    stopping = true;
    await api.stopAppUpdate().catch((e) => (error = errorText(e)));
  }

  async function page() {
    await openUrl(offer.page).catch((e) => (error = errorText(e)));
  }
</script>

<dialog
  bind:this={box}
  aria-labelledby="app-update-title"
  oncancel={(e) => {
    e.preventDefault();
    if (!working) close();
  }}
  onclose={() => {
    // A second Esc closes it whatever we say.
    if (working) box.showModal();
    else close();
  }}
>
  <h2 id="app-update-title">Version {offer.version} is available</h2>
  <p>You have version {offer.current} of MOMW Tools GUI.</p>
  {#if error}<ErrorBox text={error} />{/if}

  {#if working}
    {#if total && done === total}
      <p>Checking the download. The app will then close and open again.</p>
    {:else}
      <p>Downloading{total ? `: ${mb(done)} of ${mb(total)}` : "…"}</p>
    {/if}
    <progress value={done} max={total || 1}></progress>
    <div class="buttons">
      <button disabled={stopping} onclick={stop}>{stopping ? "Stopping…" : "Stop"}</button>
    </div>
  {:else}
    {#if offer.byHand}
      <p>The app can't update itself here. {offer.byHand} You can download the new version from its page.</p>
    {:else}
      <p class="muted">
        The download is {mb(offer.bytes)}. The app closes and opens again when it is done. Your mod lists and settings
        stay as they are.
      </p>
    {/if}
    <button class="link" onclick={page}>See what's new</button>
    <div class="buttons">
      <button onclick={never}>Don't remind me about {offer.version}</button>
      <button onclick={close}>Not now</button>
      {#if offer.byHand}
        <button class="primary" onclick={page}>Open the download page</button>
      {:else}
        <button class="primary" onclick={update}>Update and restart</button>
      {/if}
    </div>
  {/if}
</dialog>

<style>
  dialog {
    margin: auto;
    width: 520px;
    max-width: calc(100vw - 40px);
    padding: 22px 24px;
    color: inherit;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 60%);
  }
  h2 {
    margin-top: 0;
  }
  progress {
    width: 100%;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    text-decoration: underline;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 18px;
  }
</style>
