// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, expect, test, vi } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog } from "@console/i18n";
import { browserEngine, type Browser, type Page } from "../../../lib/browser-test";
import { SetupHome } from "./setup-home";
// The shared tokens, then the app's rules, as the app loads them.
const appCss = readFileSync(resolve("packages/tokens/tokens.css"), "utf8") + "\n"
  + readFileSync(resolve("apps/web/src/app.css"), "utf8").replace(/^@import .*;$/gm, "");
const railCss = readFileSync(new URL("../../../ui/setup-rail/setup-rail.module.css", import.meta.url), "utf8");
// The face the Console style asks for first, from the boot subset (it covers catalog text): without it each platform
// lays the rows out in its own system font, and a row that fits in one wraps in another.
const fontFace = `@font-face { font-family: "Pretendard Variable"; font-weight: 45 920; font-display: block; src: url(data:font/woff2;base64,${
  readFileSync(resolve("apps/web/src/generated/fonts/catalog.woff2")).toString("base64")}) format("woff2-variations"); }`;

vi.mock("../../../ui/setup-rail/setup-rail.module.css", () => ({ default: new Proxy({}, { get: (_, key) => key }) }));
vi.mock("../../../lib/react/command", async (original) => ({ ...(await original<typeof import("../../../lib/react/command")>()), useCommand: () => ({ mutate: () => {}, error: null, isPending: false }) }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [] }, isSuccess: true, isFetching: false }) }));

let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  browser = await browserEngine().launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); });

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const step = (key: string, group: ChecklistStep["group"], state: ChecklistStep["state"], extra: Partial<ChecklistStep> = {}): ChecklistStep => ({
  key, group, state, action: "register", can_act: true, needs: key === "passkey" ? "own_account" : "org::edit", skippable: false,
  counts: { entities: 1, workplaces: 1, units: 1, people: 0, unplaced: 0, entity_unknown: 0 }, paths: ["one"], ...extra,
} as ChecklistStep);
// A tenant registering its first department, as another session finishes it: the org step (no reason under its
// reference) hands the open step to the passkey step (a reason under its reference).
const checklist = (org: ChecklistStep["state"]): Checklist => {
  const steps = [
    step("entity", "company", "done"), step("workplace", "company", "done"), step("org", "operations", org),
    step("passkey", "operations", "todo", { count: 1 }), step("employees", "people", "todo"),
    step("roles", "operations", "todo"), step("overtime", "operations", "todo", { action: "confirm_overtime_rule" }),
    step("golive", "people", "blocked", { remedy: "add_department" }),
  ];
  return { phase: "SETUP", go_live_at: null, done: steps.filter(s => s.state === "done").length, total: steps.length, steps,
    summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } } as Checklist;
};

/** Where each step's row sits, by its title, with the open one marked. */
async function rows(c: Checklist) {
  const html = renderToStaticMarkup(<RouterContextProvider router={router}><SetupHome c={c} /></RouterContextProvider>);
  await page.setContent(`<!doctype html><html lang="ko" data-experience="console"><head><style>${fontFace}\n${appCss}\n${railCss}</style></head><body><main style="padding:16px">${html}</main></body></html>`);
  expect(await page.evaluate(async () => (await document.fonts.load(`16px "Pretendard Variable"`)).length)).toBe(1);
  return page.locator("[data-step]").evaluateAll(items => items.map(li => {
    const r = li.getBoundingClientRect();
    return { step: li.querySelector("span")?.textContent, top: Math.round(r.top), height: Math.round(r.height), open: li.hasAttribute("aria-current") };
  }));
}

// A first run as the server sends it, before and after another administrator registers the legal entity and its
// workplace: the workplace and org steps wait (blocked, with what they wait for) until then, and the org step opens.
const firstRun = (companySet: boolean): Checklist => {
  const steps = [
    step("entity", "company", companySet ? "done" : "todo"),
    step("workplace", "company", companySet ? "done" : "blocked", companySet ? {} : { remedy: "create_legal_entity" }),
    step("org", "operations", companySet ? "todo" : "blocked", companySet ? {} : { remedy: "create_workplace" }),
    step("passkey", "operations", "todo", { count: 1 }),
    step("employees", "people", "todo", companySet ? {} : { action: "import_roster" }),
    step("roles", "operations", "todo"), step("overtime", "operations", "todo", { action: "confirm_overtime_rule" }),
    step("golive", "people", "blocked", { remedy: "add_department", count: 2 }),
  ];
  return { phase: "SETUP", go_live_at: null, done: steps.filter(s => s.state === "done").length, total: steps.length, steps,
    summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } } as Checklist;
};

for (const width of [1440, 1280, 1024]) test(`steps another session unblocks keep every row below the open step in place at ${width}px`, async () => {
  await page.setViewportSize({ width, height: 720 });
  const before = await rows(firstRun(false));
  const after = await rows(firstRun(true));
  expect(before.find(r => r.open)?.step).toBe(before[0]!.step);
  expect(after.find(r => r.open)?.step).toBe(after[2]!.step);
  // A closed step is one height whether it waits, is to do or is done, so handing the open step on moves nothing below.
  const closed = [...before, ...after].filter(r => !r.open).map(r => r.height);
  expect(new Set(closed).size).toBe(1);
  expect(after.slice(3).map(r => r.top)).toEqual(before.slice(3).map(r => r.top));
}, 30_000);

// The boards' desktop, the live suite's, and the narrowest desktop.
for (const width of [1440, 1280, 1024]) test(`a step finished elsewhere hands the open step on without moving the rows below it at ${width}px`, async () => {
  await page.setViewportSize({ width, height: 720 });
  const before = await rows(checklist("todo"));
  const after = await rows(checklist("done"));
  expect(before.find(r => r.open)?.step).toBe(after[2]!.step);
  expect(after.find(r => r.open)?.step).toBe(after[3]!.step);
  // The open step is as tall with a reason as without one, so the rows after it stay where they were.
  expect(after[3]!.height).toBe(before[2]!.height);
  expect(after.slice(4).map(r => r.top)).toEqual(before.slice(4).map(r => r.top));
}, 30_000);
