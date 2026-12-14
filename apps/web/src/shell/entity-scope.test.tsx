// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { orgStructureRef } from "../reference/entity/api";
import { ConsoleScopeSwitcher } from "./console/console-scope-switcher";
import { ENTITY_SCOPE_KEY, getEntityScope, setEntityScope, subscribeEntityScope } from "./entity-scope";

beforeAll(() => loadCatalog("ko"));

afterEach(() => {
  setEntityScope(null);
  vi.unstubAllGlobals();
});

test("entity scope persists in sessionStorage, normalizes blanks, and notifies subscribers", () => {
  const store = new Map<string, string>();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, value); },
    removeItem: (key: string) => { store.delete(key); },
  });
  const onChange = vi.fn();
  const stop = subscribeEntityScope(onChange);
  try {
    expect(getEntityScope()).toBeNull();
    setEntityScope("entity-alpha");
    expect(getEntityScope()).toBe("entity-alpha");
    expect(store.get(ENTITY_SCOPE_KEY)).toBe("entity-alpha");
    expect(onChange).toHaveBeenCalledTimes(1);

    setEntityScope("   ");
    expect(getEntityScope()).toBeNull();
    expect(store.has(ENTITY_SCOPE_KEY)).toBe(false);
    expect(onChange).toHaveBeenCalledTimes(2);
  } finally {
    stop();
  }
});

test("entity scope isolates selections per tenant key", () => {
  const store = new Map<string, string>();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, value); },
    removeItem: (key: string) => { store.delete(key); },
  });
  setEntityScope("ent-a", "tenant-a");
  setEntityScope("ent-b", "tenant-b");
  expect(getEntityScope("tenant-a")).toBe("ent-a");
  expect(getEntityScope("tenant-b")).toBe("ent-b");
  expect(store.get(`${ENTITY_SCOPE_KEY}.tenant-a`)).toBe("ent-a");
  expect(store.get(`${ENTITY_SCOPE_KEY}.tenant-b`)).toBe("ent-b");
  setEntityScope(null, "tenant-a");
  setEntityScope(null, "tenant-b");
});

test("entity scope falls back to memory when sessionStorage throws", () => {
  vi.stubGlobal("sessionStorage", {
    getItem: () => { throw new Error("blocked"); },
    setItem: () => { throw new Error("blocked"); },
    removeItem: () => { throw new Error("blocked"); },
  });
  setEntityScope("entity-beta");
  expect(getEntityScope()).toBe("entity-beta");
  setEntityScope(null);
  expect(getEntityScope()).toBeNull();
});

test("ConsoleScopeSwitcher renders All entities by default and shows the cached entity name when scoped", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  try {
    const initialHtml = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <ConsoleScopeSwitcher />
      </QueryClientProvider>,
    );
    expect(initialHtml).toContain('id="console-scope-switcher"');
    expect(initialHtml).toContain('aria-haspopup="listbox"');
    expect(initialHtml).toContain('aria-expanded="false"');
    expect(initialHtml).toContain(t("shell.scope.allEntities"));

    await client.fetchQuery({
      ...orgStructureRef,
      queryFn: async () => ({
        tenant_name: "Saeon",
        phase: "OPERATING",
        unplaced: [],
        entities: [{ id: "ent-1", kind: "LEGAL_ENTITY", name: "Saeon Precision", version: 1, headcount: 10, direct_headcount: 0, dispatched_headcount: 0, chips: [], children: [] }],
      }) as never,
    });
    setEntityScope("ent-1");
    const scopedHtml = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <ConsoleScopeSwitcher />
      </QueryClientProvider>,
    );
    expect(scopedHtml).toContain('data-scoped="true"');
    expect(scopedHtml).toContain("Saeon Precision");
  } finally {
    client.clear();
  }
});
