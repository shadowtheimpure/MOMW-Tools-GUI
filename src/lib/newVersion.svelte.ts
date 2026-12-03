// A newer version of this app, while the user is being asked about it.
import { api, type AppOffer } from "./api";

export const appUpdate = $state<{ offer: AppOffer | null }>({ offer: null });

/** `asked`: the user asked, so also a version they didn't want to hear about. */
export async function checkAppUpdate(asked: boolean): Promise<boolean> {
  appUpdate.offer = await api.checkAppUpdate(asked);
  return appUpdate.offer !== null;
}
