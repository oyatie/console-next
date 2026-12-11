// SPDX-License-Identifier: LicenseRef-Proprietary
// Release toggles: a feature can ship dark in one deploy and be released by configuration in another.
// The server lists what is released (CONSOLE_RELEASE_TOGGLES) at GET /api/v1/release-toggles; unknown names
// never appear there. Read once on first import; Plain fetch keeps it unauthenticated and schema-free.
import { useSyncExternalStore } from "react";
import { requestDeadline } from "@console/api";

const none: ReadonlySet<string> = new Set();
let enabled: ReadonlySet<string> | undefined;
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/** Resolves once the list is read; on any failure every toggle stays off (the safe side of a release toggle). */
export const releaseTogglesRead: Promise<void> = (async () => {
  try {
    const res = await fetch("/api/v1/release-toggles", { credentials: "omit", signal: requestDeadline() });
    const body: unknown = res.ok ? await res.json() : null;
    const names = (body as { enabled?: unknown } | null)?.enabled;
    enabled = new Set(Array.isArray(names) ? names.filter((n): n is string => typeof n === "string") : []);
  } catch {
    enabled = new Set();
  }
  for (const listener of listeners) listener();
})();

/** True once the initial release-toggle request has settled (succeeded or failed closed): the list is then a set. */
export const releaseTogglesReady = () => enabled !== undefined;

/** Reactive readiness flag so gated routes wait for the toggle list instead of flashing a refusal. */
export function useReleaseTogglesReady(): boolean {
  return useSyncExternalStore(subscribe, releaseTogglesReady, () => false);
}

/** Is this feature released? False until the list is read and whenever it could not be. */
export const released = (name: string) => enabled?.has(name) ?? false;

/** Every released name, for a list that filters by toggle; undefined until the list is read, so it can wait. */
export function useReleasedToggles(): ReadonlySet<string> | undefined {
  return useSyncExternalStore(subscribe, () => enabled, () => none);
}

/** Reactive release-toggle hook backed by GET /api/v1/release-toggles (off by default). */
export function useReleaseToggle(name: string): boolean {
  return useSyncExternalStore(
    subscribe,
    () => released(name),
    () => false,
  );
}
