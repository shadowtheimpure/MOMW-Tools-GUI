<script lang="ts">
  // Shown on the first start: what people need before they begin.
  import { onMount } from "svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "../api";

  let { start, help }: { start: () => void; help: () => void } = $props();

  let openmwPage = $state("https://openmw.org/downloads/");
  let error = $state("");
  onMount(async () => {
    try {
      openmwPage = (await api.getOpenmwDownload()).page;
    } catch {
      // The usual page is fine.
    }
  });
  const go = (url: string) => openUrl(url).catch((e) => (error = errorText(e)));
</script>

<section class="page">
  <header>
    <h1>Welcome</h1>
    <p>
      This app sets up mod lists from Modding-OpenMW.com for you. It downloads the mods, puts them in the right order and
      starts the game. You don't need to type any commands.
    </p>
  </header>

  {#if error}<ErrorBox text={error} />{/if}

  <div class="card">
    <h2>Before you start, you need:</h2>
    <ol class="needs">
      <li>
        <strong>Morrowind</strong>, your own copy, installed, with both expansions (Tribunal and Bloodmoon).
        <span class="muted">
          The Game of the Year edition from GOG or Steam has them. Start it once with its own launcher, then close it. The
          app looks for it for you.
        </span>
        <div class="row">
          <button onclick={() => go("https://www.gog.com/en/game/the_elder_scrolls_iii_morrowind_goty_edition")}>GOG</button>
          <button onclick={() => go("https://store.steampowered.com/app/22320/")}>Steam</button>
        </div>
      </li>
      <li>
        <strong>OpenMW</strong>, the free program that runs Morrowind with mods.
        <span class="muted">Just download it. You don't need to install it: the app can take it straight from the downloaded file.</span>
        <div class="row"><button onclick={() => go(openmwPage)}>OpenMW downloads</button></div>
      </li>
      <li>
        <strong>A Nexus Mods account</strong>, where most mods come from. A free account works.
        <span class="muted">
          With Premium, mods download by themselves and you can set up a list with one button. With a free account, you
          click a button on a Nexus page for each mod.
        </span>
        <div class="row"><button onclick={() => go("https://www.nexusmods.com/")}>Nexus Mods</button></div>
      </li>
      <li>
        <strong>Free disk space.</strong>
        <span class="muted">A mod list often needs tens of GB.</span>
      </li>
    </ol>
    <p class="muted">The modding tools are a separate download too. The next screen shows you where to get them.</p>
  </div>

  <div class="row">
    <button class="primary" onclick={start}>Get started</button>
    <button onclick={help}>Read the help</button>
  </div>
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .needs {
    padding-left: 20px;
    margin: 0;
  }
  .needs li {
    margin-bottom: 14px;
  }
  .needs .muted {
    display: block;
    margin-top: 2px;
  }
  .needs .row {
    margin-top: 8px;
  }
</style>
