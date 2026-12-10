// SPDX-License-Identifier: LicenseRef-Proprietary

type RecentDestination = { path: string; label: string };

const cleanPath = (raw: string) => {
  const path = (raw.split(/[?#]/)[0] ?? "").trim().replace(/\/{2,}/g, "/");
  if (!path.startsWith("/")) return null;
  const p = path.length > 1 ? path.replace(/\/+$/, "") || "/" : "/";
  return /^\/(?:login|setup-passkey|platform|_gallery|_review)(?:\/|$)/.test(p) ? null : p;
};

let destinations: RecentDestination[] = [];

/** Reads in-memory recent destinations (never written to browser storage). */
export function readRecentDestinations(): RecentDestination[] {
  return destinations.slice();
}

/** Records a visited destination in memory with a generic route label, capped at 5 entries. */
export function recordRecentDestination(rawPath: string, rawLabel: string): void {
  const path = cleanPath(rawPath);
  const label = rawLabel.trim().slice(0, 60);
  if (!path || !label) return;
  destinations = [{ path, label }, ...destinations.filter(x => x.path !== path)].slice(0, 5);
}

/** Clears in-memory recent destinations: on sign-out, when another account signs in, and in tests. */
export function clearRecentDestinations(): void {
  destinations = [];
}
