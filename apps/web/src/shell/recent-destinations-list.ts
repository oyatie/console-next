// SPDX-License-Identifier: LicenseRef-Proprietary

export type RecentDestination = { path: string; label: string };

/** Kept apart from recording: signing out clears it, and that code loads before any page. */
export const destinations: RecentDestination[] = [];

/** Clears in-memory recent destinations: on sign-out, when another account signs in, and in tests. */
export function clearRecentDestinations(): void {
  destinations.length = 0;
}
