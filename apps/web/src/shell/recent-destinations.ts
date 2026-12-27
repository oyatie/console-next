// SPDX-License-Identifier: LicenseRef-Proprietary
import { canonicalViewTarget, splitHref } from "./console/tab-href";

type RecentDestination = { path: string; label: string };

/** The page and which of its views: /people and /people?view=accounts are two places. Filters and records are left out. */
const cleanPath = (raw: string) => {
  const href = raw.trim();
  if (!href.startsWith("/") || /^\/(?:login|setup-passkey|platform|_gallery|_review)(?:\/|$)/.test(splitHref(href).path)) return null;
  return canonicalViewTarget(href);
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
