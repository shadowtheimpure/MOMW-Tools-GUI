<script lang="ts">
  // Step 2: sign in to Nexus Mods.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText, type NexusStatus } from "../api";

  let status = $state<NexusStatus | null>(null);
  let loading = $state(true);
  let waiting = $state(false);
  let saving = $state(false);
  let page = $state("");
  let pasted = $state("");
  let error = $state("");

  let busy = $derived(waiting || saving);

  async function refresh(again = false) {
    loading = true;
    error = "";
    try {
      status = await api.nexusStatus(again);
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    (async () => {
      const unlisten = await api.onNexusPage((url) => (page = url));
      if (gone) unlisten();
      else stop = unlisten;
    })();
    void refresh();
    return () => {
      gone = true;
      stop?.();
      // Don't leave a sign-in waiting behind a screen that's gone.
      if (waiting) void api.nexusCancel();
    };
  });

  async function signIn() {
    error = "";
    page = "";
    waiting = true;
    try {
      status = await api.nexusSignIn();
    } catch (e) {
      error = errorText(e);
    } finally {
      waiting = false;
    }
  }

  async function useKey() {
    error = "";
    saving = true;
    const key = pasted;
    pasted = "";
    try {
      status = await api.nexusUseKey(key);
    } catch (e) {
      error = errorText(e);
    } finally {
      saving = false;
    }
  }

  async function signOut() {
    error = "";
    saving = true;
    try {
      status = await api.nexusSignOut();
    } catch (e) {
      error = errorText(e);
    } finally {
      saving = false;
    }
  }

  const go = (url: string) => openUrl(url).catch((e) => (error = errorText(e)));
</script>

<section class="page">
  <header>
    <h1>Nexus account</h1>
    <p class="muted">Most mods are downloaded from Nexus Mods, so you need an account there. It can be free.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}

  {#if loading}
    <p class="muted">Checking… If your password storage asks for its password, enter it there.</p>
  {:else if status?.signedIn}
    <div class="card">
      <div class="row spread">
        <div class="row">
          <h2>{status.account?.name ?? "Signed in"}</h2>
          {#if status.account}
            <span class="badge" class:ok={status.account.premium}>
              {status.account.premium ? "Premium" : "Free"}
            </span>
          {/if}
        </div>
        <div class="row">
          {#if status.problem}<button disabled={busy} onclick={() => refresh(true)}>Try again</button>{/if}
          <button disabled={busy} onclick={signOut}>Sign out</button>
        </div>
      </div>
      {#if status.problem}<div class="msg warn">{status.problem}</div>{/if}
      {#if status.account}
        <p>
          {status.account.premium
            ? "Mods will download by themselves."
            : "You'll click “Slow download” on a Nexus page for each mod. Premium accounts skip this."}
        </p>
      {/if}
      {#if !status.remembered}
        <div class="msg warn">Your computer's password storage didn't work, so you'll need to sign in again next time.</div>
      {/if}
      <p class="muted small">
        Your Nexus key is kept in your computer's password storage, not in any modlist folder. Signing out removes it
        from this computer. To cancel the key itself, use
        <button class="link" onclick={() => go(status!.apiKeysPage)}>your Nexus key page</button>.
      </p>
    </div>
  {:else}
    {#if status?.problem}
      <div class="msg warn">
        <p>{status.problem}</p>
        <button disabled={busy} onclick={() => refresh(true)}>Try again</button>
      </div>
    {/if}
    <div class="card">
      <h2>Sign in on the Nexus website</h2>
      {#if waiting}
        <p>Your browser should be open on Nexus. Approve “umo” there, then come back here.</p>
        <p class="muted small">umo is the tool in the Tools Pack that downloads the mods.</p>
        <div class="row">
          <button onclick={() => api.nexusCancel()}>Cancel</button>
          {#if page}<button onclick={() => go(page)}>Open the page again</button>{/if}
          <span class="muted">Waiting for Nexus…</span>
        </div>
      {:else}
        <p class="muted">Opens Nexus in your browser. This app never sees your password.</p>
        <button class="primary" disabled={busy} onclick={signIn}>Sign in with Nexus</button>
      {/if}
    </div>

    {#if !waiting}
      <details class="card">
        <summary>That didn't work? Use a key instead</summary>
        <ol>
          <li>
            Open <button class="link" onclick={() => go(status?.apiKeysPage ?? "https://next.nexusmods.com/settings/api-keys")}>your Nexus key page</button>.
          </li>
          <li>Find “umo” and select “Request API Key”.</li>
          <li>Copy the key and paste it here.</li>
        </ol>
        <form
          class="row"
          onsubmit={(e) => {
            e.preventDefault();
            void useKey();
          }}
        >
          <input
            type="password"
            aria-label="Nexus key"
            placeholder="Nexus key"
            autocomplete="off"
            spellcheck="false"
            bind:value={pasted}
            disabled={busy}
          />
          <button type="submit" disabled={busy || !pasted.trim()}>{saving ? "Checking…" : "Use this key"}</button>
        </form>
      </details>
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
  .spread {
    justify-content: space-between;
  }
  .small {
    font-size: 12px;
  }
  summary {
    cursor: pointer;
  }
  input {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 5px 8px;
    flex: 1;
    min-width: 0;
  }
  .link {
    font: inherit;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
  }
</style>
