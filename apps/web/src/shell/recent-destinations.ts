// SPDX-License-Identifier: LicenseRef-Proprietary

export const RECENT_DESTINATIONS_KEY = "console.recentDestinations";
export type RecentDestination = { path: string; label: string };

const cleanPath = (raw: string) => {
  const path = (raw.split(/[?#]/)[0] ?? "").trim().replace(/\/{2,}/g, "/");
  if (!path.startsWith("/")) return null;
  const p = path.length > 1 ? path.replace(/\/+$/, "") || "/" : "/";
  return /^\/(?:login|setup-passkey|platform|_gallery|_review)(?:\/|$)/.test(p) ? null : p;
};

/** Reads session-scoped recent destinations (path + non-PII generic route label only). */
export function readRecentDestinations(): RecentDestination[] {
  if (typeof sessionStorage === "undefined") return [];
  try {
    const raw: unknown = JSON.parse(sessionStorage.getItem(RECENT_DESTINATIONS_KEY) ?? "[]");
    if (!Array.isArray(raw)) return [];
    const seen = new Set<string>();
    const out: RecentDestination[] = [];
    for (const x of raw) {
      const path = typeof x?.path === "string" ? cleanPath(x.path) : null;
      const label = typeof x?.label === "string" ? x.label.trim().slice(0, 60) : "";
      if (!path || !label || seen.has(path)) continue;
      seen.add(path);
      out.push({ path, label });
      if (out.length === 5) break;
    }
    return out;
  } catch {
    return [];
  }
}

/** Records a visited destination with a non-PII short route label, capped at 5 entries in sessionStorage. */
export function recordRecentDestination(rawPath: string, rawLabel: string): void {
  if (typeof sessionStorage === "undefined") return;
  const path = cleanPath(rawPath);
  const label = rawLabel.trim().slice(0, 60);
  if (!path || !label) return;
  try {
    sessionStorage.setItem(
      RECENT_DESTINATIONS_KEY,
      JSON.stringify([{ path, label }, ...readRecentDestinations().filter(x => x.path !== path)].slice(0, 5)),
    );
  } catch {
    /* Storage is optional. */
  }
}
