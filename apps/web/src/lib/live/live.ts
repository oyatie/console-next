// The shell's one event stream (decision #27, spec §5.2): opened when a principal signs in, before any screen's
// loader, and closed when the principal changes. Frames only invalidate reads (topics.ts); nothing here writes the
// cache, and nothing here re-reads on a timer.
import { notifyManager, type QueryClient } from "@tanstack/react-query";
import { ApiError, refresh, session } from "@console/api";
import { openEventStream, type EventStream, type StreamFrame, type StreamOptions, type StreamSnapshot } from "@console/api/events";
import { askLine, lineAway } from "../chunk-guard";
import { invalidateWhere, shownWhere } from "../query";
import { INVALIDATE_DEBOUNCE_MS, OWN_ECHO_MS, REALTIME, RESET_JITTER_MAX_MS } from "../freshness";
import { ALL, matchChange, matchRecord, touches, type Match } from "./topics";

/**
 * A record on screen changed, and not by this tab's own write: `at` is the server's emit time (else arrival); `held`
 * when a notice holds re-reads, so the screen does not show the change yet.
 */
export type RecordChange = { type: string; id: string; at: string; held: boolean };

const IDLE: StreamSnapshot = { state: "offline", since: 0, lastEventAt: null, partial: [] };
let stream: EventStream | null = null;
let stop: (() => void) | null = null;
let retryQueries: (() => Promise<void>) | null = null;
const statusListeners = new Set<() => void>();
const changeListeners = new Set<(c: RecordChange) => void>();

/** Forces an immediate reconnect attempt on the active stream (no-op when closed). */
export const reconnectLive = () => stream?.reconnect();

/** Reconnects the live stream and refetches active errored or invalidated queries. */
export const retryLive = () => {
  stream?.reconnect();
  return retryQueries?.() ?? Promise.resolve();
};

/** The stream's state for the shell, as a `useSyncExternalStore` source. */
export const liveStatus = {
  get: (): StreamSnapshot => stream?.get() ?? IDLE,
  subscribe(l: () => void) {
    statusListeners.add(l);
    return () => void statusListeners.delete(l);
  },
};

/** Calls `l` for every change to a record a screen is showing (ui/live ChangeNotice). */
export function onRecordChange(l: (c: RecordChange) => void) {
  changeListeners.add(l);
  return () => void changeListeners.delete(l);
}

/**
 * Holds (decision #27 amendment): a change from elsewhere never moves a screen nobody touched. While a sheet or dialog
 * is open, or a dashboard (Home) is mounted, the reads a frame names are only marked stale; a sheet applies them when
 * the last one closes, a dashboard when its user presses the held notice (`live.list.new_rows`).
 */
let holds = 0;
let noticeHolds = 0;
let held = 0;
let applying = false;
let applyHeld: (() => Promise<void>) | null = null;
const heldListeners = new Set<() => void>();
const emitHeld = () => heldListeners.forEach((l) => l());

/** How many changes a dashboard holds back (0 when nothing is held or no dashboard is mounted), for the notice. */
export const liveHeld = {
  get: () => (noticeHolds ? held : 0),
  subscribe(l: () => void) {
    heldListeners.add(l);
    return () => void heldListeners.delete(l);
  },
};

/** Whether the user-requested held refresh is replacing the dashboard's snapshot. */
export const liveApplying = { get: () => applying, subscribe: liveHeld.subscribe };

/** Re-reads every shown read a held change named (the notice's press, or the last sheet closing). */
export async function showHeld() {
  if (applying) return;
  applying = true;
  held = 0;
  emitHeld();
  try {
    await applyHeld?.();
    // Screens hear their reads a notify tick after the cache: clearing first remounts them on the old data for a frame.
    await new Promise<void>((done) => notifyManager.schedule(done));
  } finally {
    applying = false;
    emitHeld();
  }
}

/** Holds live re-reads until the returned release runs; `notice` (a dashboard) applies only on the notice's press. */
export function holdLive(notice = false) {
  holds++;
  if (notice) noticeHolds++;
  emitHeld();
  let released = false;
  return () => {
    if (released) return;
    released = true;
    holds--;
    if (notice) noticeHolds--;
    if (!holds && held) showHeld();
    else emitHeld();
  };
}

const NETWORK = ["offline", "online"] as const;
const jitter = (max: number) => Math.random() * max;
const str = (v: unknown) => (typeof v === "string" ? v : null);

/**
 * This tab wrote within the echo window (or is writing) something this topic tells of: such a frame is its own echo, not
 * "someone else". A press on anything else says nothing about the frame, which has no actor.
 */
const ownWrite = (qc: QueryClient, type: string) =>
  qc.getMutationCache().getAll().some((m) => (m.state.status === "pending" || Date.now() - m.state.submittedAt < OWN_ECHO_MS)
    && touches(type, m.meta?.invalidates as readonly string[] | undefined));

/**
 * The transport behind the shell's stream: anything that turns `StreamOptions` into an `EventStream`. Today that is
 * SSE (`GET /api/v1/events`), the one-way channel decision #27 assigns to invalidations. A WebSocket source over the
 * same hub (`/api/v1/ws`: React Native fallback, or a two-way feature that also wants these frames) plugs in here.
 */
export type LiveSource = (o: StreamOptions) => EventStream;

/** Opens the stream for the signed-in principal (closing any previous one). */
export function openLive(qc: QueryClient, url = `${location.origin}/api/v1/events`, source: LiveSource = openEventStream) {
  closeLive();
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const later = (f: () => void, ms: number) => {
    const t = setTimeout(() => (timers.delete(t), f()), ms);
    timers.add(t);
  };
  // Invalidations collect for the debounce window and land as one; under a hold they only mark reads stale.
  let pending: Match[] = [];
  const queue = (m: Match) => {
    if (!pending.length) later(() => {
      const ms = pending;
      pending = [];
      // A change to nothing on the screen (a finished command, say) is not news there.
      const news = holds ? ms.filter((x) => shownWhere(qc, x)).length : 0;
      if (news) {
        held += news;
        emitHeld();
      }
      void invalidateWhere(qc, (path, params) => ms.some((x) => x(path, params)), !holds);
    }, INVALIDATE_DEBOUNCE_MS);
    pending.push(m);
  };
  applyHeld = () => qc.refetchQueries({ type: "active", predicate: (q) => q.state.isInvalidated });
  // What a hold keeps back stays back: read now, it would change the page under an open form.
  retryQueries = () => qc.refetchQueries({ type: "active", predicate: (q) => q.state.status === "error" || (!holds && q.state.isInvalidated) });

  let policyQueued = false;
  const refreshGrants = () => {
    if (policyQueued) return;
    policyQueued = true;
    later(() => {
      policyQueued = false;
      void invalidateWhere(qc, path => path === "/api/v1/me/authz", true);
    }, INVALIDATE_DEBOUNCE_MS);
  };
  const onFrame = ({ event, data }: StreamFrame) => {
    if (event === "privacy_consent") {
      if ((data as { accepted?: unknown } | null)?.accepted === false) session.setConsentAccepted(false);
      return;
    }
    const d = (data ?? {}) as { type?: unknown; id?: unknown; at?: unknown; wide?: unknown };
    if (event === "reset") return later(() => {
      if (!holds) return queue(ALL);
      // Rollback and access changes take effect even on a held dashboard.
      const shellPolicy = (path: string) => path === "/api/v1/me/workspace" || path === "/api/v1/settings" || path === "/api/v1/me/authz";
      void invalidateWhere(qc, shellPolicy, true);
      queue(path => !shellPolicy(path));
    }, jitter(RESET_JITTER_MAX_MS));
    if (event !== "change" || typeof d.type !== "string") return;
    if (d.type === "tenant_settings" || d.type === "support_session" || d.type === "console_rollout" || d.type === "workspace") {
      void invalidateWhere(qc, matchChange(d.type, str(d.id)), true);
      return;
    }
    const policyChange = d.type === "role" || d.type === "user";
    if (policyChange) refreshGrants();
    // These have other actors, so nothing is left out; but beside this tab's own press it is shown at once, not offered as news.
    if ((d.type === "leave" || d.type === "identifier_correction") && ownWrite(qc, d.type)) {
      void invalidateWhere(qc, matchChange(d.type, str(d.id)), true);
      return;
    }
    // Imports and bulk jobs keep running, recovery and the erasure of a customer have other actors: a recent write cannot suppress their next step.
    if (d.type !== "import_run" && d.type !== "bulk_job" && d.type !== "bulk_job_own" && d.type !== "ops_recovery" && d.type !== "tenant_erase" && ownWrite(qc, d.type)) {
      const changed = matchChange(d.type, str(d.id));
      // An approver can decide before the drafter's submit leaves its echo window.
      if (d.type === "org_change") queue((path, params) => path !== "/api/v1/me/action-inbox" && changed(path, params));
      void invalidateWhere(qc, (path, params) => path === "/api/v1/me/action-inbox" && changed(path, params), true);
      return;
    }
    const id = str(d.id);
    const record = matchRecord(d.type, id);
    if (record && id && shownWhere(qc, record)) {
      const c = { type: d.type, id, at: str(d.at) ?? new Date().toISOString(), held: noticeHolds > 0 };
      changeListeners.forEach((l) => l(c));
    }
    const changed = matchChange(d.type, id);
    const m: Match = policyChange ? (path, params) => path !== "/api/v1/me/authz" && changed(path, params) : changed;
    if (d.wide === true) later(() => queue(m), jitter(RESET_JITTER_MAX_MS));
    else queue(m);
  };

  const s = source({ url, token: () => session.token, refresh, onFrame, tune: REALTIME, fetch: async (input, init) => {
    const principal = session.principal;
    // Firefox otherwise serializes identical open-ended requests across tabs through its cache.
    const response = await fetch(input, { cache: "no-store", headers: init.headers, signal: init.signal as AbortSignal });
    if (response.status === 403) await ApiError.from(ApiError.withRequestKey(response.clone(), undefined, principal));
    return response;
  } });
  // A reconnect that could not resume (no cursor to send) may have missed changes: everything shown re-reads
  // once. A reconnect that sends `Last-Event-ID` is caught up by the server's replay, or told `reset`.
  // the first connection does not re-read reads that landed before it registered (a change in that
  // gap of milliseconds shows on the next change); add the spec F8.2 `hello` check if the gap is ever seen.
  let prev = s.get().state;
  let wasLive = false;
  let cursor = "";
  const unsubscribe = s.subscribe(() => {
    const { state } = s.get();
    if (state !== prev) {
      if (state === "connecting") cursor = s.lastEventId;
      if (state === "live" && wasLive && !cursor) queue(ALL);
      if (state === "live") wasLive = true;
      if (prev === "live") askLine();
      prev = state;
    }
    statusListeners.forEach((l) => l());
  });
  // The browser knows the network went away before a silent stream's heartbeat check does (2 x 25 s), and knows when
  // it is back before the backoff ends: either way, reconnect now, so the outage shows and ends when it happens.
  const kick = () => s.reconnect();
  for (const type of NETWORK) globalThis.addEventListener?.(type, kick);
  // A read that got no answer asks whether there is a line at all. Once there is, what failed without it is read again.
  const offReads = qc.getQueryCache().subscribe(event => {
    if (event.type === "updated" && "error" in event.action && event.action.error instanceof TypeError) askLine();
  });
  let away = lineAway.get();
  const offLine = lineAway.subscribe(() => {
    const back = away && !lineAway.get();
    away = lineAway.get();
    if (back) void retryLive();
  });
  // A renewed access token (packages/api session.ts renews it before expiry) reopens the stream at once, before the
  // server closes the old one at its expiry: the reconnect never presents an expired token (no 401).
  let opened = session.token;
  const offSession = session.subscribe(() => {
    if (!session.token || session.token === opened) return;
    opened = session.token;
    s.reconnect();
  });
  stream = s;
  stop = () => {
    applyHeld = null;
    retryQueries = null;
    held = 0;
    applying = false;
    emitHeld();
    for (const type of NETWORK) globalThis.removeEventListener?.(type, kick);
    offSession();
    offReads();
    offLine();
    unsubscribe();
    timers.forEach(clearTimeout);
    s.close();
  };
  statusListeners.forEach((l) => l());
}

/** Closes the stream (sign-out, or before another principal's stream opens). */
export function closeLive() {
  stop?.();
  stop = null;
  stream = null;
  statusListeners.forEach((l) => l());
}
