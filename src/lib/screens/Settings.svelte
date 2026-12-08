<script lang="ts">
  // The app's own settings. Each change is saved at once.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, type AppInfo, type Settings } from "../api";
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
  });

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
