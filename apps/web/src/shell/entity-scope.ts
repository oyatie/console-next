// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";

export const ENTITY_SCOPE_KEY = "console.entityScope";

const listeners = new Set<() => void>();
let fallbackScope: string | null = null;

function readStorage(): string | null {
  if (typeof sessionStorage === "undefined") return fallbackScope;
  try {
    const raw = sessionStorage.getItem(ENTITY_SCOPE_KEY)?.trim() ?? "";
    return raw || null;
  } catch {
    return fallbackScope;
  }
}

export function getEntityScope(): string | null {
  return readStorage();
}

function persistStorage(next: string | null): void {
  if (typeof sessionStorage === "undefined") {
    fallbackScope = next;
    return;
  }
  try {
    if (next === null) sessionStorage.removeItem(ENTITY_SCOPE_KEY);
    else sessionStorage.setItem(ENTITY_SCOPE_KEY, next);
    fallbackScope = next;
  } catch {
    fallbackScope = next;
  }
}

export function setEntityScope(entityId: string | null): void {
  const next = entityId?.trim() || null;
  persistStorage(next);
  for (const listener of listeners) listener();
}

export function subscribeEntityScope(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Active tenant legal entity filter (`null` = All entities), scoped to the current browser session. */
export function useEntityScope(): readonly [string | null, (entityId: string | null) => void] {
  const entityId = useSyncExternalStore(subscribeEntityScope, getEntityScope, getEntityScope);
  return [entityId, setEntityScope] as const;
}
