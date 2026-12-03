// What the last "Check for updates" found. Kept until the app closes.
import { api, type ListedInstance, type UpdateInfo } from "./api";

export const updates = $state<{ checked: boolean; found: Record<string, UpdateInfo> }>({
  checked: false,
  found: {},
});

export async function checkUpdates() {
  const all = await api.checkUpdates();
  updates.found = Object.fromEntries(all.map((u) => [u.id, u]));
  updates.checked = true;
}

/** False again once that version is installed. */
export function hasUpdate(i: ListedInstance): boolean {
  const u = updates.found[i.id];
  return u?.status === "available" && u.latest !== i.installedVersion;
}
