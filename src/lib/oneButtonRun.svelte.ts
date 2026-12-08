// One-button setup: the list's details, Install, then Configure, then the
// check on the Play screen. Only offered with a Premium Nexus account, because a Free account
// needs a click on a Nexus page for every mod.
import { api, errorText, type InstallSnapshot } from "./api";

export const oneButton = $state({
  id: "",
  name: "",
  stage: "" as "" | "details" | "install" | "configure" | "done" | "failed",
  /** Standard lists: the user agreed to change OpenMW's own settings. */
  agreed: false,
  message: "",
});

let listening: Promise<unknown> | null = null;

function listen() {
  listening ??= api.onInstallRun(ended);
  return listening;
}

function fail(message: string) {
  oneButton.stage = "failed";
  oneButton.message = message;
}

function ended(s: InstallSnapshot) {
  const { stage, id } = oneButton;
  if (s.running || s.instance !== id || !s.outcome) return;
  if (stage === "details" && s.kind === "details") {
    // umo can only install once it has the details.
    if (!s.outcome.ok) return fail(s.outcome.message);
    oneButton.stage = "install";
    api.startInstall(id, "install", false).catch((e) => fail(errorText(e)));
  } else if (stage === "install" && s.kind === "install") {
    if (!s.outcome.ok) return fail(s.outcome.message);
    oneButton.stage = "configure";
    api.startConfigure(id, false, oneButton.agreed).catch((e) => fail(errorText(e)));
  } else if (stage === "configure" && s.kind === "configure") {
    if (!s.outcome.ok) return fail(s.outcome.message);
    oneButton.stage = "done";
  }
}

export async function startOneButton(id: string, name: string, agreed: boolean) {
  await listen();
  Object.assign(oneButton, { id, name, agreed, stage: "details", message: "" });
  try {
    await api.startInstall(id, "details", false);
  } catch (e) {
    fail(errorText(e));
  }
}

export function stopOneButton() {
  void api.stopInstall();
}

export function closeOneButton() {
  Object.assign(oneButton, { id: "", name: "", stage: "", agreed: false, message: "" });
}

export const running = () => ["details", "install", "configure"].includes(oneButton.stage);
