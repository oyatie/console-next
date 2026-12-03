// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./exit-page.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-exit-page-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/people/ui/exit-page.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

/** Opens the case (at its HQ step unless `act` says otherwise) with the case's trail held, until `release` lets it answer. */
async function openHeld(look: string, act = "confirm_exit_hq") {
  let release!: () => void;
  const held = new Promise<void>(resolve => (release = resolve));
  await page.unrouteAll();
  await page.route("**/exit-page-test*", route => route.fulfill({ contentType: "text/html", body: `<html><title>Exit case</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", async route => {
    if (!route.request().url().includes("/lifecycle-cases/")) return route.abort();
    await held;
    await route.fulfill({ status: 404, json: { code: "not_found" } });
  });
  const trail = page.waitForRequest(request => request.url().includes("/lifecycle-cases/"));
  await page.goto(`${server.resolvedUrls!.local[0]}exit-page-test?look=${look}&act=${act}`);
  await trail;
  const now = page.getByRole("heading", { name: t("exit.now", { step: t("exit.step.HQ_CONFIRMED") }), exact: true });
  await element(now).toHaveCount(0);
  return { now, release };
}

/** Waits `count` frames: well over the frames a focus request waits for a heading that is not drawn yet. */
const frames = (count: number) => page.evaluate(n => new Promise<void>(resolve => { let seen = 0; const tick = () => (++seen > n ? resolve() : requestAnimationFrame(tick)); requestAnimationFrame(tick); }), count);

// Home's open link opens the case at the step it names, and the page focuses that step's form once it is drawn. The
// form waits for the case's trail, so a slow trail must not cost the focus: the read is held well past a second here.
test.each(["console", "baseline"])("%s: the step a link names takes focus once a slow trail lets it draw", async look => {
  const { now, release } = await openHeld(look);
  await frames(120);
  release();
  await element(now).toBeFocused();
}, 60_000);

// The focus is the page's offer, never a move against the user: one who has started moving while the step loads keeps
// their place.
test.each(["console", "baseline"])("%s: a key pressed while the step loads keeps focus where the user put it", async look => {
  const { now, release } = await openHeld(look);
  await page.keyboard.press("Tab");
  await frames(10);
  release();
  await element(now).toBeVisible();
  await frames(10);
  await element(now).not.toBeFocused();
}, 60_000);

// On a phone the case's facts sit above its document. The trail answers after the page draws, and the document must not
// move when it does: a reader already reading it would lose their place.
test("console: on a phone the case's document stays where it was drawn when the trail answers", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  try {
    const { release } = await openHeld("console", "");
    const top = () => page.evaluate(() => {
      const document = window.document.querySelector("[data-pane-grid] > :nth-child(2)")!;
      return Math.round(document.getBoundingClientRect().top + scrollY);
    });
    const before = await top();
    release();
    await element(page.getByRole("heading", { name: t("exit.now", { step: t("exit.step.HQ_CONFIRMED") }), exact: true })).toBeVisible();
    await frames(10);
    expect(await top()).toBe(before);
  } finally {
    await page.setViewportSize({ width: 1280, height: 720 });
  }
}, 60_000);

// A reader with no form for the next step reads the case while HR saves the settlement draft and submits it: an HQ
// confirmer, who may still reject it, and a directory reader, who has no decision on it. The event stream re-reads the
// case each time and the trail answers late: the steps, the current step's block and the sections under them stay
// where the reader is reading, and the reader moves on to the current step when they choose.
for (const [reader, grant] of [["an HQ confirmer", "exit_case_hq_confirm"], ["a directory reader", "employee_directory_read"]] as const) test(`console: ${reader}'s case page keeps its place while someone else moves the case on`, async () => {
  await page.unrouteAll();
  const trail = { id: "trail", employee_id: "person", kind: "EXIT", state: "OPEN", trigger_id: null, effective_date: "2026-10-25", linked_case_id: null, cancellation_reason: null, version: 1, items: [] };
  let release!: () => void;
  let held = new Promise<void>(resolve => (release = resolve));
  await page.route("**/exit-page-test*", route => route.fulfill({ contentType: "text/html", body: `<html><title>Exit case</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", async route => {
    // The grants read again on open: no settlement grant, so the settlement step is someone else's.
    if (route.request().url().endsWith("/me/authz")) return route.fulfill({ json: { capabilities: [{ feature: grant, permission: "allow", org_wide: true }] } });
    if (!route.request().url().includes("/lifecycle-cases/")) return route.abort();
    await held;
    await route.fulfill({ json: trail });
  });
  await page.goto(`${server.resolvedUrls!.local[0]}exit-page-test?look=console&act=&reader=1`);
  await frames(10);
  release();
  const now = page.getByRole("region", { name: t("exit.now", { step: t("exit.step.SETTLEMENT_READY") }), exact: true });
  await element(now).toContainText(t("exit.next.others"));
  await element(page.getByRole("region", { name: t("exit.board.ribbon"), exact: true })).toBeVisible();
  // Where each step, the current step's block and each section under them is drawn (the document, not the facts rail).
  const places = () => page.evaluate(label => {
    const steps = document.querySelector(`ol[aria-label="${label}"]`)!;
    let doc = steps.parentElement!;
    while (!doc.querySelector("section[aria-label]")) doc = doc.parentElement!;
    const block = doc.querySelector("[aria-labelledby=exit-now]");
    const shown = [...steps.children, ...(block ? [block] : []), ...doc.querySelectorAll("section[aria-label]")];
    return shown.map((el, i) => {
      const r = el.getBoundingClientRect();
      return `${i} ${el.getAttribute("aria-label") ?? el.tagName} ${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}×${Math.round(r.height)}`;
    });
  }, t("uiChainStepper.label"));
  const drawn = await places();
  const read = async (patch: object) => {
    await page.evaluate(p => (window as unknown as { exitCaseRead: (p: object) => void }).exitCaseRead(p), patch);
    await frames(5);
  };

  await read({ status: "APPROVAL_DRAFTED", settlement_package: { status: "APPROVAL_DRAFTED" } });
  expect(await places(), "after the draft is saved").toEqual(drawn);
  held = new Promise<void>(resolve => (release = resolve));
  await page.evaluate(() => void (window as unknown as { exitTrailRead: () => Promise<void> }).exitTrailRead());
  await frames(10);
  release();
  await frames(10);
  expect(await places(), "after the trail answers late").toEqual(drawn);
  await read({ status: "SUBMITTED", settlement_package: { status: "SUBMITTED" }, approval_submitted_by: "someone-else", approval_submitted_by_name: "Ops Account", approval_submitted_at: "2026-10-04T01:00:00Z", next_actions: [] });
  expect(await places(), "after the settlement is submitted").toEqual(drawn);

  // The block says who moved the case on, in place of the decisions it no longer offers; the reader follows when ready.
  await element(now).toContainText(t("live.notice.done_elsewhere", { actor: "Ops Account", time: fmtDateTime("2026-10-04T01:00:00Z") }));
  await element(now.getByRole("group", { name: t("exit.actions"), exact: true })).toHaveCount(0);
  await now.getByRole("button", { name: t("exit.follow"), exact: true }).click();
  await element(now).toHaveCount(0);
  await element(page.getByRole("list", { name: t("uiChainStepper.label"), exact: true })).toContainText(t("exit.event.submitted", { actor: "Ops Account" }));
}, 60_000);
