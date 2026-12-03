// The mod list being set up. Shared by the setup screens, and forgotten when
// the app closes.
import { api, errorText, type EngineDownload, type ModList, type UnfinishedSetup } from "./api";

export const setup = $state({
  list: null as ModList | null,
  mods: null as number | null,
  mode: "standard" as "standard" | "portable",
  name: "",
  parent: "",
  // Portable only: an OpenMW download to extract into the portable folder.
  download: null as EngineDownload | null,
  program: "",
  // The exact folder of an earlier attempt being continued.
  root: "",
  // OpenMW folders ticked in that attempt.
  folders: null as string[] | null,
});

export function folderName(): string {
  return setup.name.trim().replace(/[<>:"/\\|?*\u0000-\u001f]/g, "").replace(/[. ]+$/, "");
}

/** The mod list's own folder, inside the folder they picked. */
export function target(): string {
  if (setup.root) return setup.root;
  const n = folderName();
  if (!setup.parent || !n) return "";
  const sep = setup.parent.includes("\\") ? "\\" : "/";
  return setup.parent.replace(/[\\/]+$/, "") + sep + n;
}

export function reset() {
  Object.assign(setup, { list: null, mods: null, mode: "standard", name: "", parent: "", download: null, program: "", root: "", folders: null });
}

/** Fill in the choices of an earlier attempt. Returns a problem to show, if any. */
export async function continueSetup(u: UnfinishedSetup): Promise<string> {
  const { engine } = u.setup;
  const list = (await api.getModLists()).find((l) => l.slug === u.setup.modList) ?? null;
  reset();
  Object.assign(setup, { list, name: u.setup.name, mode: "portable", root: u.root });
  const problems: string[] = [];
  const attempt = async (what: string, action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (e) {
      problems.push(`${what}: ${errorText(e)}`);
    }
  };
  const saved = await api.getLocations();
  if (saved.morrowind?.dir !== u.setup.morrowind) {
    await attempt("Morrowind", () => api.setMorrowind(u.setup.morrowind));
  }
  if (engine.kind === "download") {
    await attempt("OpenMW", async () => {
      setup.download = await api.inspectEngineDownload(engine.file);
      setup.program = engine.program;
    });
  } else {
    setup.folders = engine.folders;
    const same = saved.engines.find((e) => e.dir === engine.dir && e.program === engine.program);
    await attempt("OpenMW", () =>
      same ? api.useEngine(same.id) : api.addEngine(engine.dir, engine.program, engine.program),
    );
  }
  if (!list) problems.push("This mod list isn't on Modding-OpenMW.com any more.");
  return problems.join("\n");
}
