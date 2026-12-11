// SPDX-License-Identifier: LicenseRef-Proprietary
interface StateSlotStore {
  active: boolean;
  cursor: number;
  slots: unknown[];
}

export function resolveStateSlot<T>(
  store: StateSlotStore,
  initial: T | (() => T),
  fallback: (value: T | (() => T)) => [T, (next: T | ((prev: T) => T)) => void],
  maxSlots?: number,
): readonly [T, (next: T | ((prev: T) => T)) => void] {
  if (!store.active || (maxSlots !== undefined && store.cursor >= maxSlots)) return fallback(initial);
  const idx = store.cursor++;
  if (!(idx in store.slots)) store.slots[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
  const set = (next: T | ((prev: T) => T)) => {
    store.slots[idx] = typeof next === "function" ? (next as (prev: T) => T)(store.slots[idx] as T) : next;
  };
  return [store.slots[idx] as T, set] as const;
}
