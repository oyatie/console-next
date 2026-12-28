// SPDX-License-Identifier: LicenseRef-Proprietary
import { session } from "@console/api";

const DRAFT_PREFIX = "console.draft:";
const OWNER = "console.draft.principal";
/** Settings of this screen and what the sign-in page needs. Every other key is somebody's, listed or not, and goes when
 * another person takes over. */
export const DEVICE_KEYS: ReadonlySet<string> = new Set([
  "console.theme", "console.locale", "console.experience", "console.experience.source", "console.singleKeys", "console.hidePay",
  "console.roster.columns", "console.roster.density", "console.signIn.domains", "console.signIn.autofillPaused",
  "console.lastInteraction", "console.clock.server-ahead", "console.signOut.owed",
]);
/** That this build was already loaded anew (public/chunk-guard.js), not the form's step beside it: forgotten, a missing part would load the page once more. */
const RELOADED = /^console\.chunk-reload:(?!state$)/;
// shortcut: purge owner-less attendance keys for one release after deployment, then remove the legacy path.
export const LEGACY_ATTENDANCE_PREFIX = "console.attendance.drafts:";
export const draftKey = (principal: string, route: string, record: string, form: string) => DRAFT_PREFIX + JSON.stringify([principal, route, record, form]);
/** Forms and custom stores share one recovery clipboard registry. */
/** `text`: what a closed account may still take along; a form about somebody else's health, pay or leaving gives none. */
type ActiveDraft = { principal: string; text?: () => string };
export const activeDrafts = new Map<string, ActiveDraft>();

export function registerDraft(key: string, draft: ActiveDraft) {
  activeDrafts.set(key, draft);
  return () => { if (activeDrafts.get(key) === draft) activeDrafts.delete(key); };
}

/** Only drafts owned by the current account can contribute to the recovery clipboard. */
export function recoveryDraftText() {
  return [...activeDrafts.values()].filter((d) => d.principal === session.principal).map((d) => d.text?.()).filter(Boolean).join("\n\n");
}

/** Called before the new account's screen can render; an ended session still owns its drafts. */
export function syncDraftPrincipal(principal: string | null) {
  for (const [key, draft] of activeDrafts) if (draft.principal !== principal) activeDrafts.delete(key);
  // What stays in the browser waits for its person over a sign-out; this tab's own keys do not.
  if (principal) browserHandsOver(principal);
  try {
    for (const key of Object.keys(sessionStorage)) if (key.startsWith(LEGACY_ATTENDANCE_PREFIX)) sessionStorage.removeItem(key);
    const before = sessionStorage.getItem(OWNER);
    replaced ||= principal !== null && before !== null && before !== principal;
    handOver(sessionStorage, principal);
    return null;
  } catch {
    // Storage may be blocked; account-scoped keys and the live principal still prevent disclosure.
    return "unavailable" as const;
  }
}

let replaced = false;
/** Whether this tab was somebody else's when this document opened: the address it stood on may carry what they typed. */
export const ownerReplaced = () => replaced;
/** Apart from this tab's own keys: a browser that blocks the one may still hold the other. */
function browserHandsOver(principal: string) {
  try {
    handOver(localStorage, principal);
  } catch {
    return; // Blocked: nothing was kept either.
  }
}

function handOver(store: Storage, principal: string | null) {
  if (principal !== null && store.getItem(OWNER) === principal) return;
  for (const key of Object.keys(store)) if (!DEVICE_KEYS.has(key) && !RELOADED.test(key) && !(principal && key.includes(principal))) store.removeItem(key);
  if (principal) store.setItem(OWNER, principal);
}

let documentOf: string | null = null;
/** This document may hold in memory what its first person typed, so another person's screens need a new one. */
export const ownDocument = (principal: string) => (documentOf ??= principal) === principal;

const personOf = (state: unknown) => state && typeof state === "object" && "person" in state ? state.person : undefined;
/** An address can hold what was typed into a search, so each history entry carries whose it is. */
export function stampEntry(principal: string) {
  // Past the router's own replaceState, which would load the page again.
  if (typeof History !== "undefined" && personOf(history.state) !== principal) History.prototype.replaceState.call(history, { ...history.state, person: principal }, "");
}
export const foreignEntry = (principal: string, state: unknown = globalThis.history?.state) => (personOf(state) ?? principal) !== principal;
