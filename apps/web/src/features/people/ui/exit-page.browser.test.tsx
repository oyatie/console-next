// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { INVALIDATE_DEBOUNCE_MS } from "../../../lib/freshness";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./exit-page.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-exit-page-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

/** The fixture reader's grants: the HQ step's alone. */
const grants = { capabilities: [{ feature: "exit_case_hq_confirm", permission: "allow", org_wide: true }] };

/** Opens the case (at its HQ step unless `act` says otherwise) with the case's trail held, until `release` lets it answer. */
async function openHeld(look: string, act = "confirm_exit_hq") {
  let release!: () => void;
  const held = new Promise<void>(resolve => (release = resolve));
  await dropRoutes(page);
  await page.route("**/exit-page-test*", route => route.fulfill({ contentType: "text/html", body: `<html><title>Exit case</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", async route => {
    // The grants are read again on open; a refused read grants every door, and a directory reader's facts settle late.
    if (new URL(route.request().url()).pathname === "/api/v1/me/authz") return route.fulfill({ json: grants });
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

const trail = { id: "trail", employee_id: "person", kind: "EXIT", state: "OPEN", trigger_id: null, effective_date: "2026-10-25", linked_case_id: null, cancellation_reason: null, version: 1, items: [] };
const hqCase = { id: "case", employee_id: "person", employee_name: "Test Person", status: "HQ_CONFIRMED", effective_exit_date: "2026-10-25", hr_confirmed_by: "someone-else", hq_confirmed_by_name: "Exec Reader", hq_confirmed_at: "2026-10-03T01:00:00Z", next_actions: [{ key: "prepare_settlement" }, { key: "reject_exit" }] };
/** The current step's block while the case waits for its settlement. */
const settlementNow = () => page.getByRole("region", { name: t("exit.now", { step: t("exit.step.SETTLEMENT_READY") }), exact: true });
type Live = { liveChange: (data: object) => void; liveHeld: () => number };
/** Sends each of `changes` as a `change` frame on the fixture's event stream. */
const send = (...changes: object[]) => page.evaluate(list => list.forEach(data => (window as unknown as Live).liveChange(data)), changes);

/**
 * Opens the case as the fixture reads `query` for a reader who holds only the HQ grant, with its trail answered and the
 * case's own reads and writes answered by `answer`.
 */
async function openCase(query: string, answer: () => object) {
  await dropRoutes(page);
  await page.route("**/exit-page-test*", route => route.fulfill({ contentType: "text/html", body: `<html><title>Exit case</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", route => {
    const path = new URL(route.request().url()).pathname;
    // The grants are read again on open; a failed read would grant every step.
    if (path === "/api/v1/me/authz") return route.fulfill({ json: grants });
    if (path.includes("/lifecycle-cases/")) return route.fulfill({ json: trail });
    if (path === "/api/v1/hr/exit-cases/case" || path === "/api/v1/hr/exit-cases/case/confirm") return route.fulfill({ json: answer() });
    return route.abort();
  });
  await page.goto(`${server.resolvedUrls!.local[0]}exit-page-test?look=console&${query}`);
}

// Someone else submits the settlement while an HQ confirmer with no step left on the case reads it. The stream says the
// case changed; the page holds the change behind a notice, so nothing moves under the reader, until they press it.
test("console: someone else's change to the case waits behind a notice until the reader presses it", async () => {
  let reads = 0;
  const submitted = { ...hqCase, status: "SUBMITTED", settlement_package: { status: "SUBMITTED" }, approval_submitted_by: "someone-else", approval_submitted_by_name: "Ops Account", approval_submitted_at: "2026-10-04T01:00:00Z", next_actions: [] };
  await openCase("act=&case=hq", () => (reads++, submitted));
  const board = [page.getByRole("region", { name: t("exit.board.ribbon"), exact: true }), page.getByRole("region", { name: t("lifecycle.trail.title"), exact: true })];
  await element(board[0]!).toBeVisible();
  const places = () => Promise.all(board.map(region => region.boundingBox()));
  const drawn = await places();
  await send({ type: "exit_case", id: "case", at: "2026-10-04T01:00:00Z" });
  // After the stream's debounce either the notice shows or the case is read again and redrawn without its current step.
  await page.waitForFunction(label => !document.getElementById("exit-now") || [...document.querySelectorAll("button")].some(button => button.textContent === label), t("exit.changed"));
  await frames(5);
  expect(await places(), "the board (the case schedule and the trail) stays where it was drawn, the notice over it").toEqual(drawn);
  const notice = page.getByRole("button", { name: t("exit.changed"), exact: true });
  await element(notice).toBeVisible();
  expect(reads, "the held change is not read until the reader asks").toBe(0);
  expect(await page.getByRole("button", { name: t("live.notice.dismiss"), exact: true }).count(), "the shell's record notice does not say the change is shown").toBe(0);

  await notice.click();
  await element(settlementNow()).toHaveCount(0);
  await element(page.getByRole("list", { name: t("uiChainStepper.label"), exact: true })).toContainText(t("exit.event.submitted", { actor: "Ops Account" }));
  expect(reads).toBe(1);

  // Changes that did not reach this case (another case, the inbox, an attendance day) are not offered as it.
  await send({ type: "exit_case", id: "other-case" }, { type: "inbox", id: null }, { type: "attendance_day", id: "day" });
  // The page's own later timer: it runs after the stream has taken the frames.
  await page.evaluate(ms => new Promise(done => setTimeout(done, ms)), INVALIDATE_DEBOUNCE_MS + 50);
  await frames(2);
  expect(await notice.count(), "no notice for changes this case did not take").toBe(0);
  expect(reads).toBe(1);
}, 60_000);

// The notice hold keeps the page still, not a decision being made over it: the close sheet still re-reads its case on
// someone else's change, so nobody decides on a case that has moved on.
test("console: the close sheet follows its case while the page holds someone else's change", async () => {
  let reads = 0;
  await openCase("act=reject_exit&case=hq", () => (reads++, hqCase));
  await element(page.locator("textarea")).toBeVisible();
  await send({ type: "exit_case", id: "case" });
  await page.waitForFunction(() => (window as unknown as Live).liveHeld() > 0);
  await expect.poll(() => reads, { timeout: 5000 }).toBe(1);
  expect(await page.getByRole("button", { name: t("live.notice.dismiss"), exact: true }).count(), "the shell's record notice does not say the change is shown").toBe(0);
}, 60_000);

// The hold is for other people's changes: with one held, the reader's own step is what they pressed for, so the case
// redraws at once, and the notice goes with the stale read.
test("console: the reader's own step redraws the case at once while someone else's change is held", async () => {
  await openCase("act=confirm_exit_hq", () => hqCase);
  const confirm = page.getByRole("button", { name: commitLabel({ kind: "exitHq", mode: "apply", count: 1 }), exact: true });
  await element(confirm).toBeVisible();
  await send({ type: "exit_case", id: "case" });
  const notice = page.getByRole("button", { name: t("exit.changed"), exact: true });
  await element(notice).toBeVisible();
  await confirm.click();
  await element(settlementNow()).toBeVisible();
  await element(notice).toHaveCount(0);
}, 60_000);
