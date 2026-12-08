<script lang="ts">
  // Offers the one-button setup for a mod list that isn't installed yet.
  import { onMount } from "svelte";
  import ErrorBox from "./ErrorBox.svelte";
  import { api, errorText, type ListedInstance, type NexusStatus } from "./api";
  import { startOneButton } from "./oneButtonRun.svelte";

  let { list, busy = false }: { list: ListedInstance; busy?: boolean } = $props();

  let nexus = $state<NexusStatus | null>(null);
  let configDir = $state("");
  let agreed = $state(false);
  let error = $state("");
  let premium = $derived(!!nexus?.account?.premium);
  let standard = $derived(list.mode === "standard");

  onMount(async () => {
    try {
      nexus = await api.nexusStatus();
      if (standard) configDir = (await api.getConfigure(list.id)).configDir;
    } catch (e) {
      error = errorText(e);
    }
  });
</script>

<div class="card one">
  <div class="head">
    <h2>Set up everything with one button</h2>
    <span class="badge premium">Premium Nexus accounts only</span>
  </div>
  <p>
    Gets the list's details, downloads and installs all the mods, sets up OpenMW for them, then checks the list. You don't need to do anything
    while it runs. Large lists can take hours, depending on your connection.
  </p>
  {#if error}<ErrorBox text={error} />{/if}
  {#if nexus && !premium}
    <div class="msg warn">
      <p>
        <strong>This needs a Premium Nexus account.</strong>
        {nexus.signedIn ? (nexus.account ? "Your account is Free." : "The app couldn't check your account.") : "You aren't signed in to Nexus."}
      </p>
      <p>
        With a Free account, do the steps one at a time: Install, then Configure, then Check and play. During Install,
        you'll click “Slow download” on a Nexus page for each mod.
      </p>
    </div>
  {:else if premium}
    {#if standard && configDir}
      <label class="tick">
        <input type="checkbox" bind:checked={agreed} />
        <span>Change my normal OpenMW settings in <span class="mono path">{configDir}</span></span>
      </label>
    {/if}
    <p class="muted small">
      Walking paths for characters aren't prepared now. The game prepares them as you play, or you can prepare them later
      on the Configure screen.
    </p>
  {/if}
  <button
    class="primary"
    disabled={!premium || busy || (standard && !agreed)}
    onclick={() => startOneButton(list.id, list.name, agreed)}
  >
    Set up everything
  </button>
</div>

<style>
  .one {
    border-color: var(--accent);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    margin-bottom: 8px;
  }
  .head h2 {
    margin: 0;
  }
  .premium {
    color: var(--accent);
    border-color: var(--accent);
  }
  .tick {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    margin: 10px 0;
  }
  .path {
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 12px;
  }
  p {
    margin: 0 0 10px;
  }
  .msg p:last-child {
    margin-bottom: 0;
  }
</style>
