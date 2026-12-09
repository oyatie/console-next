// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider, QueryObserver } from "@tanstack/react-query";
import { ApiError } from "@console/api";
import { afterEach, expect, test, vi } from "vitest";
import { EXPERIENCE_KEY } from "../lib/prefs";
import { queryDefaults } from "../lib/react/query-defaults";
import { settingsQuery } from "../reference/settings/api";
import {
  EXPERIENCE_SOURCE_KEY,
  readStoredExperience,
  resolveEffectiveExperience,
  useExperienceSync,
  workspaceQuery,
  writeStoredExperience,
} from "./store";

afterEach(() => vi.restoreAllMocks());

function SyncProbe({ enabled }: { enabled: boolean }) {
  useExperienceSync(enabled);
  return null;
}

function renderSync(client: QueryClient, enabled: boolean) {
  renderToStaticMarkup(createElement(QueryClientProvider, { client }, createElement(SyncProbe, { enabled })));
}

function memoryStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => { data.set(key, value); },
    removeItem: (key: string) => { data.delete(key); },
    snapshot: () => Object.fromEntries(data),
  };
}

test("any legacy personal, tenant, or device experience resolves to console without mutating server payloads", () => {
  const layout = { tabs: ["/people"], experience: "baseline" };
  const settings = [{ key: "display.experience", value: "warm-clear" }];
  expect(resolveEffectiveExperience({
    workspaceLayout: layout,
    settingsItems: settings,
    storedDevice: { id: "console", source: "personal" },
  })).toEqual({ id: "console", choice: "console", tenantId: "console", source: "personal" });

  expect(resolveEffectiveExperience({
    workspaceLayout: { experience: "tenant" },
    settingsItems: settings,
    storedDevice: { id: null, source: null },
  })).toEqual({ id: "console", choice: "tenant", tenantId: "console", source: "tenant" });

  expect(resolveEffectiveExperience({
    workspaceLayout: {},
    settingsItems: settings,
    storedDevice: { id: null, source: null },
  })).toEqual({ id: "console", choice: "tenant", tenantId: "console", source: "tenant" });

  // Read only: the server layout and setting rows stay as they were stored.
  expect(layout).toEqual({ tabs: ["/people"], experience: "baseline" });
  expect(settings).toEqual([{ key: "display.experience", value: "warm-clear" }]);
  for (const legacy of ["baseline", "warm-clear", "control-room"] as const) {
    for (const [source, rewritten] of [
      ["personal", { [EXPERIENCE_KEY]: "console", [EXPERIENCE_SOURCE_KEY]: "personal" }],
      ["tenant", {}],
    ] as const) {
      const device = memoryStorage({ [EXPERIENCE_KEY]: legacy, [EXPERIENCE_SOURCE_KEY]: source });
      const stored = readStoredExperience(device);
      expect(stored).toEqual({ id: "console", source });
      const resolved = resolveEffectiveExperience({ workspaceLayout: {}, settingsItems: [], storedDevice: stored });
      expect(writeStoredExperience(resolved.id, resolved.source, device)).toBe(true);
      expect(device.snapshot()).toEqual(rewritten);
    }
  }
});

test("unknown workspace or setting codes fall back safely without prototype pollution", () => {
  for (const invalid of ["unknown", "constructor", "__proto__", ""]) {
    expect(resolveEffectiveExperience({
      workspaceLayout: { experience: invalid },
      settingsItems: [{ key: "display.experience", value: invalid }],
      storedDevice: { id: null, source: null },
    })).toEqual({ id: "console", choice: "tenant", tenantId: "console", source: "tenant" });
  }
});

test("device storage keeps fresh console default clean and persists explicit personal console choice", () => {
  const store = memoryStorage();
  expect(readStoredExperience(store)).toEqual({ id: null, source: null });

  expect(writeStoredExperience("console", "tenant", store)).toBe(true);
  expect(store.snapshot()).toEqual({});

  expect(writeStoredExperience("console", "personal", store)).toBe(true);
  expect(store.snapshot()).toEqual({ [EXPERIENCE_KEY]: "console", [EXPERIENCE_SOURCE_KEY]: "personal" });
  expect(readStoredExperience(store)).toEqual({ id: "console", source: "personal" });

  expect(writeStoredExperience("console", "tenant", store)).toBe(true);
  expect(store.snapshot()).toEqual({});
});

test("useExperienceSync preserves the shared settings retry policy on 503 faults without restarting exhausted retries", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retryDelay: 0 } } });
  const queryFn = vi.spyOn(settingsQuery, "queryFn").mockRejectedValue(new ApiError(503, "service_unavailable", "busy"));
  const first = new QueryObserver(client, settingsQuery);
  const second = new QueryObserver(client, settingsQuery);
  let stopFirst: (() => void) | undefined;
  let stopSecond: (() => void) | undefined;
  try {
    renderSync(client, false);
    expect(client.getQueryCache().find(settingsQuery)?.options.retry).toBe(queryDefaults.retry);
    expect(client.getQueryCache().find(workspaceQuery)?.options.retry).toBe(false);

    renderSync(client, true);
    expect(client.getQueryCache().find(settingsQuery)?.options.retry).toBe(queryDefaults.retry);

    stopFirst = first.subscribe(() => {});
    renderSync(client, true);
    await vi.waitFor(() => expect(first.getCurrentResult().isError).toBe(true));
    expect(queryFn).toHaveBeenCalledTimes(3);

    stopSecond = second.subscribe(() => {});
    await Promise.resolve();
    expect(second.getCurrentResult().isError).toBe(true);
    expect(queryFn).toHaveBeenCalledTimes(3);
  } finally {
    stopFirst?.();
    stopSecond?.();
    client.clear();
  }
});

test.each([
  { status: 401, code: "unauthorized" },
  { status: 403, code: "forbidden" },
])("shared settings reads fail fast in one attempt on $status responses", async ({ status, code }) => {
  const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retryDelay: 0 } } });
  const queryFn = vi.spyOn(settingsQuery, "queryFn").mockRejectedValue(new ApiError(status, code, "refused"));
  const observer = new QueryObserver(client, settingsQuery);
  let stop: (() => void) | undefined;
  try {
    renderSync(client, false);
    renderSync(client, true);
    stop = observer.subscribe(() => {});
    await vi.waitFor(() => expect(observer.getCurrentResult().isError).toBe(true));
    expect(queryFn).toHaveBeenCalledTimes(1);
  } finally {
    stop?.();
    client.clear();
  }
});
