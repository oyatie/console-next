// SPDX-License-Identifier: LicenseRef-Proprietary

/** Kept apart from recording, which knows every page's views: signing out loads this before any page. */
export const destinations: { path: string; label: string }[] = [];

/** Reads in-memory recent destinations (never written to browser storage). */
export const readRecentDestinations = () => destinations.slice();

/** Clears in-memory recent destinations: on sign-out, when another account signs in, and in tests. */
export function clearRecentDestinations(): void {
  destinations.length = 0;
}
