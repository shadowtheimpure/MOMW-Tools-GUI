// How far the user has got, for the steps in the sidebar.
import { api, type ListedInstance, type NexusStatus } from "./api";
import { setup, target } from "./setup.svelte";

export const progress = $state({
  pack: false,
  nexus: null as NexusStatus | null,
  instances: [] as ListedInstance[],
  /** Morrowind and OpenMW are chosen for a new list. */
  locations: false,
  /** The mod list the last three steps are about. */
  focus: "",
  loaded: false,
});

/** Asks again. `nexus` also asks Nexus, which goes online. */
export async function refreshProgress(nexus = false) {
  const tasks: Promise<unknown>[] = [
    api.getPackStatus().then((s) => (progress.pack = !!s.current)),
    api.listInstances().then((l) => (progress.instances = l)),
    api.getLocations().then(
      (l) => (progress.locations = !!l.morrowind && (!!l.engine || (setup.mode === "portable" && !!setup.download))),
    ),
  ];
  if (nexus || !progress.nexus) tasks.push(api.nexusStatus().then((n) => (progress.nexus = n)));
  await Promise.allSettled(tasks);
  progress.loaded = true;
}

export function focused(): ListedInstance | null {
  const all = progress.instances;
  return all.find((i) => i.id === progress.focus) ?? all.at(-1) ?? null;
}

export type StepState = { done: boolean; ready: boolean; why: string };

/** Done, and whether it can be done yet, for each step. */
export function stepStates(): Record<string, StepState> {
  const signedIn = !!progress.nexus?.signedIn;
  const listChosen = !!setup.list && !!target();
  const f = focused();
  const s = (done: boolean, why = ""): StepState => ({ done, ready: !why, why });
  return {
    tools: s(progress.pack),
    nexus: s(signedIn),
    list: s(listChosen),
    locations: s(listChosen && progress.locations, listChosen ? "" : "Choose a mod list first."),
    review: s(false, !listChosen ? "Choose a mod list first." : !progress.locations ? "Choose Morrowind and OpenMW first." : ""),
    install: s(
      !!f && f.next !== "install",
      !progress.pack
        ? "Add the Tools Pack first."
        : !signedIn
          ? "Sign in to Nexus first."
          : !f
            ? "Create a mod list first."
            : "",
    ),
    configure: s(f?.next === "play", !f ? "Create a mod list first." : f.next === "install" ? "Install the mods first." : ""),
    play: s(false, !f ? "Create a mod list first." : f.next !== "play" ? "Configure the list first." : ""),
  };
}

/** The step to do next. */
export function nextStep(): string {
  if (!progress.pack) return "tools";
  if (!progress.nexus?.signedIn) return "nexus";
  if (setup.list) return !target() ? "list" : !progress.locations ? "locations" : "review";
  const f = focused();
  return f ? f.next : "list";
}
