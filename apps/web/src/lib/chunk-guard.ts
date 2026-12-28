// The bundle's side of the chunk guard. public/chunk-guard.js (loaded before the entry) owns the decision: reload
// once per build with a cache-busting navigation, then an error screen. This file routes lazy chunks through it.
import type { AnyRouter } from "@tanstack/react-router";

type ChunkGuard = { away?(): boolean; line?(): Promise<void>; missing?(): boolean; tells?(on: boolean): void; moving?(on: boolean): void; handled?(error: unknown): void; recover(): boolean; opened?(): void; reload(): void; loaded(): void; fail(): void; start(statusOrigin?: string): void };
const guard = (): ChunkGuard | undefined => (globalThis as { consoleChunkGuard?: ChunkGuard }).consoleChunkGuard;

// Chromium, Firefox, Safari, and Vite's CSS preload. TanStack's lazyRouteComponent reloads on the first three itself.
const MISSING = /^(Failed to fetch dynamically imported module|error loading dynamically imported module|Importing a module script failed|Unable to preload CSS)/;
export const isChunkError = (e: unknown) => e instanceof Error && MISSING.test(e.message);

/**
 * A dynamic import whose chunk may be out of reach. Given as a function it is asked for again once the server answers,
 * so a lost line leaves the page as it is and the part opens when the line is back. A chunk that is gone after a deploy
 * reloads the page on the way to it once, or is offered by the window somebody works in (the promise never settles
 * meanwhile); after that it rejects with an error TanStack's own plain `location.reload()` ignores (its test is the message prefix), so the route's error screen shows and the guard
 * alone decides about reloads.
 */
export function chunk<M>(load: Promise<M> | (() => Promise<M>)): Promise<M> {
  const gone = (e: unknown) => {
    if (!isChunkError(e)) throw e;
    if (guard()?.recover()) return new Promise<M>(() => {});
    throw new Error(`Chunk still missing after a reload: ${(e as Error).message}`, { cause: e });
  };
  if (typeof load !== "function") return load.catch(gone);
  return load().catch((e: unknown) => {
    const line = guard()?.line;
    if (!isChunkError(e) || !line) return gone(e);
    guard()!.handled?.(e);
    return line().then(load).catch(gone);
  });
}

/** Whether the server was last found out of reach, as a `useSyncExternalStore` source. */
export const lineAway = {
  get: () => guard()?.away?.() ?? false,
  subscribe(on: () => void) {
    globalThis.addEventListener?.("console:line", on);
    return () => globalThis.removeEventListener?.("console:line", on);
  },
};
/**
 * Whether a part of the page in view is out of reach for good, as a `useSyncExternalStore` source for the one place
 * that says so. While there is one, a page somebody works in is not loaded anew under their hands.
 */
export const partMissing = {
  get: () => guard()?.missing?.() ?? false,
  subscribe(on: () => void) {
    guard()?.tells?.(true);
    const off = lineAway.subscribe(on);
    return () => { off(); guard()?.tells?.(false); };
  },
};
/**
 * Tells the guard that a move to another page began, or ended where it began: a page nobody has worked in yet may load
 * the new files by itself. The page in view loaded again (its session restored) is no move.
 */
export function followMoves(router: Pick<AnyRouter, "subscribe">) {
  let going = false;
  router.subscribe("onBeforeNavigate", ({ pathChanged }) => { if (pathChanged || going) guard()?.moving?.(going = pathChanged); });
  router.subscribe("onResolved", () => { going = false; });
}
/** Asks whether the server answers; `lineAway` tells while it does not. */
export const askLine = () => void guard()?.line?.();

/** A local boundary keeps the surrounding form; claim Vite's preload failure before its global recovery runs. */
export function localChunk<M>(load: Promise<M>): Promise<M> {
  return load.catch((error: unknown) => { guard()?.handled?.(error); throw error; });
}

/** Fetches a script before it is asked for. One that is gone is no reason to reload the page somebody works in: the press that asks for it sees to that. */
export const ahead = (load: () => Promise<unknown>): Promise<void> => localChunk(load()).then(() => {}, () => {});

/** The error screen's button: a reload that fetches index.html afresh (a plain reload may revalidate a stale one). */
export const reloadPage = () => (guard() ? guard()!.reload() : location.reload());
/** The page is shown again after its lock: a chunk that failed meanwhile may reload it now. */
export const opened = () => guard()?.opened?.();
/** The entry ran: its static imports are in, so failed scripts from here on are lazy chunks. */
export const started = (statusOrigin?: string) => guard()?.start(statusOrigin);
/** The first screen rendered with its catalog: a later deploy may reload once again. */
export const loaded = () => guard()?.loaded();
/** A fatal failure replaces the React UI with the static recovery screen. */
export const crashed = () => {
  const root = globalThis.document?.getElementById("root");
  if (root) root.hidden = true;
  guard()?.fail();
};
