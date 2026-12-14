// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { session } from "@console/api";

export const ENTITY_SCOPE_KEY = "console.entityScope";

const listeners = new Set<() => void>();
const fallbackScopes = new Map<string, string | null>();

function storageKey(tenantId?: string | null): string {
  const tenant = (tenantId ?? session.claims?.org)?.trim();
  return tenant ? `${ENTITY_SCOPE_KEY}.${tenant}` : ENTITY_SCOPE_KEY;
}

function readStorage(key: string): string | null {
  if (typeof sessionStorage === "undefined") return fallbackScopes.get(key) ?? null;
  try {
    const raw = sessionStorage.getItem(key)?.trim() ?? "";
    return raw || null;
  } catch {
    return fallbackScopes.get(key) ?? null;
  }
}

export function getEntityScope(tenantId?: string | null): string | null {
  return readStorage(storageKey(tenantId));
}

function persistStorage(key: string, next: string | null): void {
  if (typeof sessionStorage === "undefined") {
    fallbackScopes.set(key, next);
    return;
  }
  try {
    if (next === null) sessionStorage.removeItem(key);
    else sessionStorage.setItem(key, next);
    fallbackScopes.set(key, next);
  } catch {
    fallbackScopes.set(key, next);
  }
}

export function setEntityScope(entityId: string | null, tenantId?: string | null): void {
  const next = entityId?.trim() || null;
  persistStorage(storageKey(tenantId), next);
  for (const listener of listeners) listener();
}

export function subscribeEntityScope(listener: () => void): () => void {
  listeners.add(listener);
  const unsubscribeSession = session.subscribe(listener);
  return () => {
    listeners.delete(listener);
    unsubscribeSession();
  };
}

/** Active tenant legal entity filter (`null` = All entities), scoped to the current tenant and browser session. */
export function useEntityScope(): readonly [string | null, (entityId: string | null) => void] {
  const entityId = useSyncExternalStore(
    subscribeEntityScope,
    () => getEntityScope(),
    () => getEntityScope(),
  );
  return [entityId, next => setEntityScope(next)] as const;
}
