<script lang="ts">
  // The app's own settings. Each change is saved at once.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, formatBytes, type AppInfo, type Settings, type SharedDownloads } from "../api";
  import { checkAppUpdate } from "../newVersion.svelte";

  let settings = $state<Settings | null>(null);
  let info = $state<AppInfo | null>(null);
  let pack = $state("");
  let error = $state("");
  let done = $state("");

  onMount(async () => {
    try {
      settings = await api.getSettings();
      info = await api.getAppInfo();
      pack = (await api.getPackStatus()).current?.version ?? "Not added yet";
    } catch (e) {
      error = errorText(e);
    }
    await loadShared();
  });

  let shared = $state<SharedDownloads | null>(null);
  let sharing = $state("");
  let askingUnused = $state(false);

  async function loadShared() {
    try {
      shared = await api.getSharedDownloads();
    } catch (e) {
      error ||= errorText(e);
    }
  }

  async function pickShared() {
    try {
      const p = await open({ directory: true, multiple: false, title: "Where should shared downloads go?" });
      if (typeof p === "string") await change({ sharedDownloads: p });
    } catch (e) {
      error = errorText(e);
    }
    await loadShared();
  }

  async function shareNow() {
    error = done = "";
    sharing = "Sharing downloads… This can take a while.";
    try {
      const g = await api.shareDownloadsNow();
      const files = (n: number) => (n === 1 ? "1 download" : `${n} downloads`);
      done = `${files(g.added)} added to the shared folder. ${files(g.merged)} replaced by links, ${formatBytes(g.freed)} freed.`;
      if (g.elsewhere)
        done += ` ${files(g.elsewhere)} couldn't be shared because their mod list is on another drive than the shared folder.`;
    } catch (e) {
      error = errorText(e);
    }
    sharing = "";
    await loadShared();
  }

  async function removeUnused() {
    error = done = "";
    sharing = "Deleting…";
    try {
      const d = await api.deleteUnusedShared();
      done = `${formatBytes(d.bytes)} freed.`;
      if (d.failed) error = `${d.failed} files couldn't be deleted. Another program may be using them.`;
    } catch (e) {
      error = errorText(e);
    }
    askingUnused = false;
    sharing = "";
    await loadShared();
  }

  async function change(part: Partial<Settings>) {
    error = done = "";
    const wanted = { ...settings!, ...part };
    try {
      await api.saveSettings(wanted);
      done = "Saved.";
    } catch (e) {
      error = errorText(e);
    }
    // Show what is really saved.
    try {
      settings = await api.getSettings();
    } catch (e) {
      error ||= errorText(e);
    }
  }

  let checking = $state(false);
  async function checkNow() {
    error = done = "";
    checking = true;
    try {
      if (!(await checkAppUpdate(true))) done = "You have the newest version of this app.";
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  async function pickFolder() {
    try {
      const p = await open({ directory: true, multiple: false, title: "Where should new mod lists go?" });
      if (typeof p === "string") await change({ defaultFolder: p });
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<section class="page">
  <header>
    <h1>Settings</h1>
    <p class="muted">Changes are saved right away.</p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}
  {#if done}<div class="msg ok">{done}</div>{/if}

  {#if settings}
    <div class="card">
      <h2>Folder for new mod lists</h2>
      <p class="muted">Filled in for you when you set up a new list. Lists you already have stay where they are.</p>
      <div class="mono path">{settings.defaultFolder ?? "None"}</div>
      <div class="row gap">
        <button onclick={pickFolder}>Choose folder…</button>
        {#if settings.defaultFolder}
          <button onclick={() => change({ defaultFolder: null })}>Clear</button>
        {/if}
      </div>
    </div>

    <div class="card">
      <h2>Shared downloads <span class="badge warn">Experimental</span></h2>
      <div class="msg warn">
        This is new and still being tested. If something goes wrong, turn it off: your lists keep their downloads.
      </div>
      <p class="muted">
        Mod lists often use the same mods. With this on, each download is kept once in a shared folder, and every list
        that needs it gets a link to it, which takes no extra space. A list then gets those mods without downloading
        them again, and without a Nexus page for each one. Links only work on one drive: put the shared folder on the
        same drive as your mod lists. A list on another drive gets a copy instead.
      </p>
      <div class="mono path">{settings.sharedDownloads ?? "Off"}</div>
      <div class="row gap">
        <button disabled={!!sharing} onclick={pickShared}>
          {settings.sharedDownloads ? "Choose another folder…" : "Turn on and choose folder…"}
        </button>
        {#if settings.sharedDownloads}
          <button disabled={!!sharing} onclick={() => change({ sharedDownloads: null }).then(loadShared)}>
            Turn off
          </button>
        {/if}
      </div>
      {#if settings.sharedDownloads}
        <p class="muted">
          Turning it off keeps the folder and the files your lists already have. Each list keeps a whole copy of its
          downloads.
        </p>
      {/if}
      <label class="tick gap">
        <input
          type="checkbox"
          checked={settings.sharePortable}
          disabled={!!sharing}
          onchange={(e) => change({ sharePortable: e.currentTarget.checked }).then(loadShared)}
        />
        <span>Portable mod lists share too</span>
      </label>
      <p class="muted">A portable folder still holds whole files, so it can be moved or copied as before.</p>
      {#if shared}
        <table class="kv gap">
          <tbody>
            {#if shared.store}
              <tr>
                <td>In the shared folder</td>
                <td>{formatBytes(shared.store.bytes)} ({shared.store.files} files)</td>
              </tr>
              <tr><td>Used by no mod list</td><td>{formatBytes(shared.store.unusedBytes)}</td></tr>
            {/if}
            <tr><td>Space taken by copies of the same download</td><td>{formatBytes(shared.duplicates)}</td></tr>
          </tbody>
        </table>
      {/if}
      {#if sharing}<p class="muted">{sharing}</p>{/if}
      {#if settings.sharedDownloads}
        {#if askingUnused}
          <div class="msg warn gap">
            <p>
              <strong>
                Delete {formatBytes(shared?.store?.unusedBytes ?? 0)} of downloads no mod list uses? This can't be undone.
              </strong>
            </p>
            <p>A list that needs one of them later downloads it again. Some older files may no longer be available.</p>
            <div class="row">
              <button class="danger" disabled={!!sharing} onclick={removeUnused}>Delete for good</button>
              <button disabled={!!sharing} onclick={() => (askingUnused = false)}>Cancel</button>
            </div>
          </div>
        {:else}
          <div class="row gap">
            <button disabled={!!sharing} onclick={shareNow}>Share existing downloads now</button>
            {#if shared?.store?.unusedFiles}
              <button disabled={!!sharing} onclick={() => ((done = error = ""), (askingUnused = true))}>
                Delete unused downloads…
              </button>
            {/if}
          </div>
          <p class="muted">
            New downloads are shared after each Install. "Share existing downloads now" adds the downloads your lists
            already have, and replaces separate copies of the same file with links.
          </p>
        {/if}
      {/if}
    </div>

    <div class="card">
      <h2>Mod list updates</h2>
      <label class="tick">
        <input
          type="checkbox"
          checked={settings.checkOnStart}
          onchange={(e) => change({ checkOnStart: e.currentTarget.checked })}
        />
        <span>Check for mod list updates when the app opens</span>
      </label>
      <p class="muted">The app only looks. It never installs an update by itself.</p>
    </div>

    <div class="card">
      <h2>This app</h2>
      <label class="tick">
        <input
          type="checkbox"
          checked={settings.checkAppOnStart}
          onchange={(e) => change({ checkAppOnStart: e.currentTarget.checked })}
        />
        <span>Check for a new version of this app when it opens</span>
      </label>
      <p class="muted">
        The app looks on GitHub, and asks before it downloads anything. New versions are test versions for now.
      </p>
      <button disabled={checking} onclick={checkNow}>{checking ? "Checking…" : "Check now"}</button>
    </div>
  {/if}

  {#if info}
    <div class="card">
      <h2>App data</h2>
      <p class="muted">
        Holds this app's settings and the Tools Pack. Look here if something goes wrong. Don't change files in it while
        the app is open.
      </p>
      <div class="mono path">{info.dataDir}</div>
      <button class="gap" onclick={() => revealItemInDir(info!.dataDir).catch((e) => (error = errorText(e)))}>
        Show the folder
      </button>
    </div>

    <div class="card">
      <h2>About</h2>
      <table class="kv">
        <tbody>
          <tr><td>MOMW Tools GUI</td><td>{info.version}</td></tr>
          <tr><td>MOMW Tools Pack</td><td>{pack}</td></tr>
        </tbody>
      </table>
      <p class="muted">This app is not affiliated with Modding-OpenMW.com.</p>
      <button onclick={() => openUrl("https://modding-openmw.com/").catch((e) => (error = errorText(e)))}>
        Open Modding-OpenMW.com
      </button>
    </div>
  {/if}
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
  .gap {
    margin-top: 10px;
  }
  .tick {
    display: flex;
    gap: 10px;
    align-items: center;
  }
</style>
