<script lang="ts">
  // The window: the menu with its steps, the one-button banner, and the screen shown.
  import { onMount, untrack } from "svelte";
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
  import Welcome from "./lib/screens/Welcome.svelte";
  import { checkUpdates } from "./lib/updates.svelte";
  import { nextStep, progress, refreshProgress, stepStates } from "./lib/progress.svelte";
  import { closeOneButton, oneButton, running as oneRunning, stopOneButton } from "./lib/oneButtonRun.svelte";

  // Onboarding steps from docs/PLAN.md §5.
  let portable = $state(false);
  // Open with the user's lists, if there are any.
  onMount(async () => {
    let first = "tools";
    try {
      if ((await api.listInstances()).length || (await api.listUnfinished()).length) first = "home";
      // The very first start: say what is needed.
      else if (!(await api.getPackStatus()).current) first = "welcome";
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
    { id: "tools", label: "Tools Pack" },
    { id: "nexus", label: "Nexus account" },
    { id: "list", label: "Choose a mod list" },
    { id: "locations", label: "Locations" },
    { id: "review", label: "Review and create" },
    { id: "install", label: "Install" },
    { id: "configure", label: "Configure" },
    { id: "play", label: "Check and play" },
  ]);
  let active = $state("");
  // The mod list a screen should open with.
  let chosen = $state("");
  function openStep(step: string, id: string) {
    chosen = id;
    if (id) progress.focus = id;
    active = step;
  }

  // Ticks, and steps that can't be done yet.
  let states = $derived(stepStates());
  let upNext = $derived(progress.loaded ? nextStep() : "");
  let upNextLabel = $derived(steps.find((s) => s.id === upNext)?.label ?? "");
  // Ask again when the screen changes. Nexus only after its own screen, as
  // that goes online.
  let last = "";
  $effect(() => {
    const now = active;
    if (!now) return;
    const nexus = last === "nexus";
    last = now;
    void refreshProgress(nexus);
  });
  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    let was = false;
    api
      .onInstallRun((s) => {
        if (was && !s.running) void refreshProgress();
        was = s.running;
      })
      .then((u) => (gone ? u() : (stop = u)));
    return () => {
      gone = true;
      stop?.();
    };
  });

  // The one-button setup moves through the screens by itself.
  $effect(() => {
    const stage = oneButton.stage;
    const id = untrack(() => oneButton.id);
    const screen = { details: "install", install: "install", configure: "configure", done: "play" }[stage as string];
    if (screen) untrack(() => openStep(screen, id));
  });
  const oneText = $derived(
    oneButton.stage === "details"
      ? "Step 1 of 4: getting the list's details."
      : oneButton.stage === "install"
        ? "Step 2 of 4: downloading and installing the mods."
        : oneButton.stage === "configure"
          ? "Step 3 of 4: setting up OpenMW for the mods."
          : oneButton.stage === "done"
            ? "Step 4 of 4: check the results below, then click Play."
          : `It didn't finish: ${oneButton.message} You can carry on step by step from here.`,
  );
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
    {#if upNext && upNext !== active && active !== "welcome" && !oneRunning()}
      <button class="primary continue" onclick={() => openStep(upNext, "")}>Continue: {upNextLabel}</button>
    {/if}
    <nav>
      <button class:active={active === "home"} onclick={() => openStep("home", "")}>
        <span class="num">≡</span>
        My mod lists
      </button>
      {#each steps as step, i}
        {@const st = states[step.id]}
        <button
          class:active={active === step.id}
          class:done={st?.done}
          class:later={st && !st.ready}
          title={st?.why || (st?.done ? "Done" : "")}
          onclick={() => openStep(step.id, "")}
        >
          <span class="num">{st?.done ? "✓" : i + 1}</span>
          {step.label}
        </button>
      {/each}
      <!-- Not a step, so not numbered. Hidden on systems where it hasn't passed the tests in PLAN.md 4.6. -->
      {#if portable}
        <button class:active={active === "portable"} onclick={() => openStep("portable", "")}>
          <span class="num">&#8645;</span>
          Portable folders
        </button>
      {/if}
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
    {#if oneButton.stage}
      <div class="msg one {oneButton.stage === 'failed' ? 'warn' : oneButton.stage === 'done' ? 'ok' : ''}">
        <div>
          <strong>Setting up “{oneButton.name}” with one button.</strong>
          {oneText}
        </div>
        {#if oneRunning()}
          <button onclick={stopOneButton}>Stop</button>
        {:else}
          <button onclick={closeOneButton}>Close</button>
        {/if}
      </div>
    {/if}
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
      <Help {portable} welcome={() => openStep("welcome", "")} />
    {:else if active === "welcome"}
      <Welcome start={() => openStep("tools", "")} help={() => openStep("help", "")} />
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
  nav button.done .num {
    border-color: var(--ok);
    color: var(--ok);
  }
  nav button.later {
    color: var(--muted);
  }
  .continue {
    margin: 0 4px;
  }
  .one {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    margin-bottom: 20px;
    white-space: normal;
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
