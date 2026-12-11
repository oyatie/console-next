// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, test, vi } from "vitest";

/** A fresh module (it reads the list once, on import) over a stubbed fetch. */
async function load(fetch: () => Promise<Response>) {
  vi.resetModules();
  const stub = vi.fn(fetch);
  vi.stubGlobal("fetch", stub);
  const m = await import("./release-toggles");
  await m.releaseTogglesRead;
  return { ...m, calls: stub.mock.calls as unknown[][] };
}
afterEach(() => vi.unstubAllGlobals());

test("a listed toggle is released; anything else is not; the list is read once, without credentials", async () => {
  const m = await load(async () => Response.json({ enabled: ["new-payslip", 7] }));
  expect(m.released("new-payslip")).toBe(true);
  expect(m.released("other")).toBe(false);
  expect(m.calls).toEqual([["/api/v1/release-toggles", { credentials: "omit", signal: expect.any(AbortSignal) }]]);
  m.released("new-payslip");
  expect(m.calls).toHaveLength(1);
});

const failures = [
  async () => Response.json({ enabled: ["x"] }, { status: 404 }),
  async () => new Response("not json"),
  async () => Response.json({ enabled: "x" }),
  async () => Promise.reject(new TypeError("Failed to fetch")),
];

test("every failure leaves every toggle off: a 404 (an older server), garbage, a network fault", async () => {
  for (const fetch of failures) expect((await load(fetch)).released("x")).toBe(false);
});

test("releaseTogglesReady stays false while the fetch is in flight and turns true once settled", async () => {
  vi.resetModules();
  let resolveFetch!: (res: Response) => void;
  vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>((resolve) => { resolveFetch = resolve; })));
  const m = await import("./release-toggles");
  expect(m.releaseTogglesReady()).toBe(false);
  expect(m.released("integrity-findings")).toBe(false);
  resolveFetch(Response.json({ enabled: ["integrity-findings"] }));
  await m.releaseTogglesRead;
  expect(m.releaseTogglesReady()).toBe(true);
  expect(m.released("integrity-findings")).toBe(true);
});

test.each(["entity-scope-switcher", "integrity-findings", "access-analyzer"])("%s defaults to off and turns on when listed in /api/v1/release-toggles", async name => {
  const off = await load(async () => Response.json({ enabled: [] }));
  expect(off.released(name)).toBe(false);
  function Probe({ useToggle }: { useToggle: (toggle: string) => boolean }) {
    return createElement("span", null, useToggle(name) ? "on" : "off");
  }
  expect(renderToStaticMarkup(createElement(Probe, { useToggle: off.useReleaseToggle }))).toContain("off");

  const on = await load(async () => Response.json({ enabled: [name] }));
  expect(on.released(name)).toBe(true);
  // Server snapshots always stay off; the client snapshot turns on once the list resolves.
  expect(renderToStaticMarkup(createElement(Probe, { useToggle: on.useReleaseToggle }))).toContain("off");
});

test("a client knows no released names while the list is out, and every answer or failure settles them", async () => {
  // A mounted client reads its own snapshot, not the server's.
  vi.doMock("react", async original => ({ ...await original<typeof import("react")>(), useSyncExternalStore: (_: unknown, snapshot: () => unknown) => snapshot() }));
  try {
    let answer!: (response: Response) => void;
    vi.resetModules();
    vi.stubGlobal("fetch", () => new Promise<Response>(resolve => { answer = resolve; }));
    const held = await import("./release-toggles");
    expect(held.useReleasedToggles()).toBeUndefined();
    answer(Response.json({ enabled: ["x"] }));
    await held.releaseTogglesRead;
    expect(held.useReleasedToggles()).toEqual(new Set(["x"]));
    for (const fetch of failures) expect((await load(fetch)).useReleasedToggles()).toEqual(new Set());
  } finally { vi.doUnmock("react"); }
});
