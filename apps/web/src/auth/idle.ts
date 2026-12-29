// The server enforces the idle timeout. This module reports user activity and computes the warning shown by IdleGuard.
import type { QueryClient } from "@tanstack/react-query";
import { api, lastReported, lastTouch, refresh, session, touch } from "@console/api";
import { foreignEntry, ownDocument, recoveryDraftText, stampEntry, syncDraftPrincipal } from "../lib/react/draft-owner";
import { clearRecentDestinations } from "../shell/recent-destinations";
import { opened } from "../lib/chunk-guard";

export const IDLE_KEY = "auth.idle_timeout_minutes";
/** The server remains authoritative for expiry. */
export const WARN_LEAD_MS = 2 * 60_000;

/** Only trusted input triggers reports; no timer keeps an idle tab alive. */
export const ACTIVITY_REPORT_MS = 60_000;

const SHARED_KEY = "console.lastInteraction";
const SHARE_EVERY_MS = 5_000;

export function lastActive(): number | null {
  let shared = 0;
  try {
    shared = Number(localStorage.getItem(SHARED_KEY)) || 0;
  } catch {
    // Storage blocked: this tab's own input still counts.
  }
  return Math.max(lastTouch() ?? 0, shared) || null;
}

export const IDLE_EXPIRED = "session_idle_expired";

export function idleCutoff(last: number | null, timeoutMs: number | null, now: number, lead = WARN_LEAD_MS): number | "ended" | null {
  if (last === null || timeoutMs === null) return null;
  const at = last + timeoutMs;
  return now >= at ? "ended" : now >= at - lead ? at : null;
}

/** Each session reports to a route it may call: one that refuses it records nothing. */
const reportActivity = () => session.claims?.platform ? api.GET("/api/platform/users/me")
  : session.claims?.former_until ? api.GET("/api/v1/me/certificates")
  : session.handover ? api.GET("/api/v1/access/ops") : api.GET("/api/v1/users/me");

const holding = new Set<"locked" | "asking">();
const shut = new Set<HTMLElement>();
let left: Element | null = null;

/** While there is a reason to, nothing drawn beside the lock is shown or takes a key, a letter or the focus. */
export function holdPage(reason: "locked" | "asking", on: boolean) {
  const { documentElement, body } = document;
  if (on) {
    if (!holding.size) left = document.activeElement;
    holding.add(reason);
    documentElement.dataset[reason] = "";
    for (const el of body.children) if (el instanceof HTMLElement && !el.inert && !el.querySelector("[data-session-lock]")) {
      el.inert = true;
      shut.add(el);
    }
    return;
  }
  holding.delete(reason);
  delete documentElement.dataset[reason];
  if (holding.size) return;
  for (const el of shut) el.inert = false;
  shut.clear();
  const back = left;
  // The dialog gives the focus back only to what still had it when it opened.
  if (back) requestAnimationFrame(() => { if (back instanceof HTMLElement && document.activeElement === body) back.focus(); });
}

/** How long a hidden page waits before it says that no answer comes, and before the server is asked again. */
const ASK_MS = 5_000;
const swallow = (e: KeyboardEvent) => {
  if (session.lost) return;
  e.preventDefault();
  e.stopImmediatePropagation();
};
const connection = () => new Promise<void>((done) => {
  const go = () => {
    clearTimeout(timer);
    window.removeEventListener("online", go);
    done();
  };
  const timer = setTimeout(go, ASK_MS);
  window.addEventListener("online", go);
});

let silent = false;
const watchers = new Set<() => void>();
const setSilent = (now: boolean) => {
  silent = now;
  watchers.forEach((watch) => watch());
};
/** Whether a hidden page has waited in vain so far. */
export const noAnswer = { subscribe: (watch: () => void) => { watchers.add(watch); return () => void watchers.delete(watch); }, get: () => silent };

let asking: Promise<boolean> | null = null;
/** Hides the page first and asks the server whose it is, again and again while no answer comes. Only its own no ends the session. */
export const confirmSession = () => (asking ??= ask().finally(() => { asking = null; }));

async function ask(): Promise<boolean> {
  holdPage("asking", true);
  window.addEventListener("keydown", swallow, true);
  const late = setTimeout(setSilent, ASK_MS, true);
  try {
    for (;;) {
      try {
        return await refresh({ resumed: true });
      } catch {
        setSilent(true);
      }
      await connection();
      // Ended or signed out from elsewhere meanwhile.
      if (session.lost || !session.token) return false;
    }
  } finally {
    clearTimeout(late);
    setSilent(false);
    window.removeEventListener("keydown", swallow, true);
    // The lock is drawn by then.
    requestAnimationFrame(() => { holdPage("asking", false); opened(); });
  }
}

/** Only a closed company lets its people take along what they typed: a blocked person must not leave with colleagues' data. */
export const mayCopy = (reason: string | null) => reason === "tenant_inactive";
/** Nobody signs in here again. The words for it load with the sign-in page (session-recovery.ts), not with every first page. */
export const isShutOut = (reason: string | null) => reason === "session_deactivated" || mayCopy(reason);

/** Keep the same user's drafts after expiry; reload after another user signs in so cached data and recent destinations cannot cross accounts. */
export function watchSession(qc: QueryClient, signedOut: () => void, empty: (elsewhere: boolean) => void = () => undefined) {
  const channel = typeof window !== "undefined" && typeof BroadcastChannel !== "undefined" ? new BroadcastChannel("console.session") : null;
  channel?.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
    if (!data || typeof data !== "object") return;
    // The windows share one server session: it ends and comes back in all of them at once.
    if ("lost" in data) {
      if (data.lost !== session.principal || session.lost) return;
      return session.expire("reason" in data && typeof data.reason === "string" ? data.reason : null);
    }
    if ("resumed" in data) return void (data.resumed === session.principal && session.lost && refresh({ resumed: true }).catch(() => undefined));
    if (!("previous" in data) || !("principal" in data)) return;
    if (data.principal === null && data.previous === session.principal)
      session.expire("reason" in data && typeof data.reason === "string" ? data.reason : "session_signed_out_elsewhere");
    else if (typeof data.principal === "string" && session.principal !== null && data.principal !== session.principal) {
      emptied = true;
      empty(true);
      session.set(null);
    }
  });
  let shared = 0;
  const onInput = (e: Event) => {
    if (!e.isTrusted) return;
    const now = Date.now();
    touch(now);
    if (session.token && session.stage === "app" && !session.lost && now - lastReported() >= ACTIVITY_REPORT_MS)
      void reportActivity().catch(() => undefined);
    if (now - shared < SHARE_EVERY_MS) return;
    shared = now;
    try {
      localStorage.setItem(SHARED_KEY, String(now));
    } catch {
      // Storage blocked: only cross-tab warnings are affected.
    }
  };
  for (const type of ["pointerdown", "keydown", "touchstart"]) document.addEventListener(type, onInput, { capture: true, passive: true });

  let principal: string | null = null;
  let wasLost = false;
  // Whether this window's session reaches the app: one that may only register a passkey opens no other window.
  let open = false;
  let emptied = false;
  // The browser may keep a document for Back while its person leaves or another takes over: hidden, then asked about.
  globalThis.window?.addEventListener("pagehide", () => { if (session.token) document.documentElement.dataset.asking = ""; });
  globalThis.window?.addEventListener("pageshow", (e) => {
    if (!e.persisted) return;
    if (emptied) location.reload();
    else if (session.principal) void confirmSession();
  });
  session.subscribe(() => {
    // Shut out for good: nothing of the screen stays, except where typed text can still be copied (auth/ReAuth.tsx).
    if (session.lost && isShutOut(session.ended) && !(mayCopy(session.ended) && recoveryDraftText())) return session.leave();
    if (session.lost) {
      open = false;
      if (!wasLost && session.principal) channel?.postMessage({ lost: session.principal, reason: session.ended });
      return void (wasLost = true);
    }
    const next = session.token ? session.principal : null;
    const replaced = principal !== null && next !== null && next !== principal;
    // Before anything else: what a form still writes as it goes is forgotten with the rest.
    if (replaced) {
      emptied = true;
      empty(false);
    }
    // A cold refused refresh has not identified anyone; only a known account or its explicit sign-out decides ownership.
    if (next !== null || principal !== null) syncDraftPrincipal(next);
    const resumed = wasLost;
    wasLost = false;
    if (next !== principal) {
      channel?.postMessage({ previous: principal, principal: next, reason: next ? null : session.ended });
      principal = next;
      qc.clear();
      // The palette's recent screens can name another person's records; they end with the account.
      clearRecentDestinations();
      // A sign-in after a sign-out goes on to its own page, which asks for the new document (lib/react/session.ts).
      const own = next === null || ownDocument(next);
      if (replaced) return location.assign(session.claims?.platform ? "/platform" : "/");
      if (next && own) {
        if (foreignEntry(next)) return location.replace(location.pathname);
        // A page loaded anew ran its guard before anybody was known.
        stampEntry(next);
      }
      if (!next) signedOut();
    } else if (resumed && next) void qc.invalidateQueries();
    const opens = next !== null && session.stage === "app";
    if (opens && !open) channel?.postMessage({ resumed: next });
    open = opens;
  });
}
