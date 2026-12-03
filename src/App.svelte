<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./lib/api";
  import AppUpdate from "./lib/AppUpdate.svelte";
  import { appUpdate, checkAppUpdate } from "./lib/newVersion.svelte";
  import ChooseList from "./lib/screens/ChooseList.svelte";
  import ChooseMods from "./lib/screens/ChooseMods.svelte";
  import Configure from "./lib/screens/Configure.svelte";
  import GetTools from "./lib/screens/GetTools.svelte";
  import Help from "./lib/screens/Help.svelte";
  import Install from "./lib/screens/Install.svelte";
  import Locations from "./lib/screens/Locations.svelte";
  import MyLists from "./lib/screens/MyLists.svelte";
  import NexusAccount from "./lib/screens/NexusAccount.svelte";
  import OwnMods from "./lib/screens/OwnMods.svelte";
  import Play from "./lib/screens/Play.svelte";
  import Portable from "./lib/screens/Portable.svelte";
  import Review from "./lib/screens/Review.svelte";
  import Settings from "./lib/screens/Settings.svelte";
  import { checkUpdates } from "./lib/updates.svelte";

  // Onboarding steps from docs/PLAN.md §5. Steps marked ready exist so far;
  // the rest are placeholders so the shape of the app is visible.
  let portable = $state(false);
  // Open with the user's lists, if there are any.
  onMount(async () => {
    let first = "tools";
    try {
      if ((await api.listInstances()).length || (await api.listUnfinished()).length) first = "home";
    } catch {
      // Set up as if there were none.
    }
    active ||= first;
  });
  onMount(async () => {
    try {
      portable = (await api.getPlatform()).portable;
    } catch {
      // The first screen shows the problem.
    }
  });
  onMount(async () => {
    try {
      if ((await api.getSettings()).checkOnStart) await checkUpdates();
    } catch {
      // Not online, for example. The user can check on My mod lists.
    }
  });
  let version = $state("");
  onMount(async () => {
    try {
      version = (await api.getAppInfo()).version;
      if ((await api.getSettings()).checkAppOnStart) await checkAppUpdate(false);
    } catch {
      // Not online, for example. The user can check in Settings.
    }
  });
  let steps = $derived([
    { id: "tools", label: "Tools Pack", ready: true },
    { id: "nexus", label: "Nexus account", ready: true },
    { id: "list", label: "Choose a mod list", ready: true },
    { id: "locations", label: "Locations", ready: true },
    { id: "review", label: "Review and create", ready: true },
    { id: "install", label: "Install", ready: true },
    { id: "configure", label: "Configure", ready: true },
    { id: "play", label: "Check and play", ready: true },
    // Hidden on systems where it hasn't passed the tests in PLAN.md 4.6.
    ...(portable ? [{ id: "portable", label: "Portable folders", ready: true }] : []),
  ]);
  let active = $state("");
  // The mod list a screen should open with.
  let chosen = $state("");
  function openStep(step: string, id: string) {
    chosen = id;
    active = step;
  }
</script>

<div class="shell">
  <aside>
    <div class="brand">
      <div class="logo">M</div>
      <div>
        <div class="name">MOMW Tools GUI</div>
        <div class="muted small">for Modding-OpenMW.com lists</div>
      </div>
    </div>
    <nav>
      <button class:active={active === "home"} onclick={() => openStep("home", "")}>
        <span class="num">≡</span>
        My mod lists
      </button>
      {#each steps as step, i}
        <button
          class:active={active === step.id}
          disabled={!step.ready}
          onclick={() => openStep(step.id, "")}
          title={step.ready ? "" : "Coming in a later milestone"}
        >
          <span class="num">{i + 1}</span>
          {step.label}
        </button>
      {/each}
      <button class:active={active === "settings"} onclick={() => openStep("settings", "")}>
        <span class="num">&#9881;</span>
        Settings
      </button>
      <button class:active={active === "help"} onclick={() => openStep("help", "")}>
        <span class="num">?</span>
        Help
      </button>
    </nav>
    <div class="foot muted small">{version ? `v${version} · ` : ""}not affiliated with Modding-OpenMW.com</div>
  </aside>

  <main>
    {#if active === "home"}
      <MyLists {portable} setupNext={() => openStep("locations", "")} open={openStep} add={() => openStep("list", "")} chooseMods={(id) => openStep("mods", id)} ownMods={(id) => openStep("own", id)} />
    {:else if active === "own"}
      <OwnMods id={chosen} close={() => openStep("home", "")} />
    {:else if active === "mods"}
      <ChooseMods id={chosen} close={() => openStep("home", "")} />
    {:else if active === "tools"}
      <GetTools />
    {:else if active === "nexus"}
      <NexusAccount />
    {:else if active === "locations"}
      <Locations next={() => (active = "review")} />
    {:else if active === "review"}
      <Review next={() => openStep("install", "")} />
    {:else if active === "install"}
      <Install startWith={chosen} next={(id) => openStep("configure", id)} />
    {:else if active === "configure"}
      <Configure startWith={chosen} next={(id) => openStep("play", id)} />
    {:else if active === "play"}
      <Play startWith={chosen} fix={(id) => openStep("configure", id)} />
    {:else if active === "list"}
      <ChooseList next={() => (active = "locations")} open={openStep} />
    {:else if active === "settings"}
      <Settings />
    {:else if active === "help"}
      <Help {portable} />
    {:else if active === "portable"}
      <Portable />
    {/if}
  </main>
</div>
{#if appUpdate.offer}<AppUpdate />{/if}

<style>
  .shell {
    display: grid;
    grid-template-columns: 230px 1fr;
    height: 100%;
  }
  aside {
    background: #121418;
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    padding: 18px 12px;
    gap: 18px;
  }
  .brand {
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 0 6px;
  }
  .logo {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    display: grid;
    place-items: center;
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 800;
  }
  .name {
    font-weight: 600;
  }
  .small {
    font-size: 11.5px;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  nav button {
    text-align: left;
    border: none;
    background: none;
    padding: 8px 10px;
    display: flex;
    gap: 10px;
    align-items: center;
  }
  nav button.active {
    background: var(--panel-2);
  }
  .num {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--line);
    display: grid;
    place-items: center;
    font-size: 11px;
    color: var(--muted);
  }
  nav button.active .num {
    border-color: var(--accent);
    color: var(--accent);
  }
  .foot {
    margin-top: auto;
    padding: 0 6px;
  }
  main {
    overflow: auto;
    padding: 28px 32px;
  }
</style>
