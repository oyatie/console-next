// SPDX-License-Identifier: LicenseRef-Proprietary
import { refresh } from "@console/api";

let first: Promise<boolean> | undefined;
let taken = false;

/** Renews the session of a page being opened while its code still loads. */
export function startSession() {
  first = refresh();
  // Once it is back the session itself answers; a refusal or a fault waits for the shell, which says so.
  void first.then(ok => { if (ok) first = undefined; }, () => {});
}
/** The route guards wait for that answer, so the page's own reads can start with it. */
export const sessionStarted = () => first?.then(() => {}, () => {});
/** The shell takes the answer once; every later try asks anew. */
export function takeStart() {
  if (taken) return;
  taken = true;
  return first;
}
