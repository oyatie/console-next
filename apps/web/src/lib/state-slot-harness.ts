// SPDX-License-Identifier: LicenseRef-Proprietary
interface RenderStateHarness {
  rendering: boolean;
  stateIdx: number;
  states: unknown[];
}

export function resolveRenderState<T>(
  harness: RenderStateHarness,
  initial: T | (() => T),
  fallback: (value: T | (() => T)) => [T, (next: T | ((prev: T) => T)) => void],
): readonly [T, (next: T | ((prev: T) => T)) => void] {
  if (!harness.rendering) return fallback(initial);
  const idx = harness.stateIdx++;
  if (!(idx in harness.states)) {
    harness.states[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
  }
  const set = (next: T | ((prev: T) => T)) => {
    harness.states[idx] = typeof next === "function"
      ? (next as (prev: T) => T)(harness.states[idx] as T)
      : next;
  };
  return [harness.states[idx] as T, set] as const;
}
