// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolveAppHref } from "../../ui/workspace-tabs/open-tab";
import { recordTabMeta } from "./tab-titles";
import { hrefPath } from "./tab-href";

export const MAX_WORKSPACE_TABS = 8;

export type StoredTab = {
  id: string;
  href: string;
  label: string;
  pinned?: boolean;
};

function publicTab(tab: StoredTab): StoredTab {
  const meta = recordTabMeta(tab.href);
  return meta ? { ...tab, label: meta.title } : tab;
}

// Each reaches storage only inside its try: a browser that blocks storage throws on the lookup itself, and none is a ReferenceError.
export function readStoredWorkspaceTabs(storageKey: string | null): StoredTab[] | null {
  if (!storageKey) return null;
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return null;
    const valid = parsed.filter(
      (item): item is StoredTab =>
        Boolean(item) &&
        typeof item === "object" &&
        typeof (item as StoredTab).id === "string" &&
        typeof (item as StoredTab).href === "string" &&
        resolveAppHref((item as StoredTab).href) !== null &&
        typeof (item as StoredTab).label === "string",
    );
    return valid.length > 0 ? valid.slice(0, MAX_WORKSPACE_TABS).map(publicTab) : null;
  } catch {
    return null;
  }
}

export function writeStoredWorkspaceTabs(storageKey: string | null, tabs: readonly StoredTab[], activeId?: string): boolean {
  if (!storageKey) return false;
  try {
    localStorage.setItem(
      storageKey,
      JSON.stringify(tabs.map(publicTab).map(({ id, href, label, pinned }) => ({ id, href, label, ...(pinned ? { pinned: true } : {}) }))),
    );
    if (activeId) localStorage.setItem(`${storageKey}.active`, activeId);
    return true;
  } catch {
    return false;
  }
}

export function readStoredActiveWorkspaceTab(storageKey: string | null): string | undefined {
  if (!storageKey) return undefined;
  try {
    return localStorage.getItem(`${storageKey}.active`) ?? undefined;
  } catch {
    return undefined;
  }
}

export function uniqueTabId(existing: readonly StoredTab[], pathname: string): string {
  const baseId = `tab-${hrefPath(pathname)}`;
  if (!existing.some(tab => tab.id === baseId)) return baseId;
  let suffix = 2;
  while (existing.some(tab => tab.id === `${baseId}-${suffix}`)) suffix += 1;
  return `${baseId}-${suffix}`;
}
