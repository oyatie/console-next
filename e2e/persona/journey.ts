// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Locator, type Page } from "@playwright/test";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import type { Who } from "./world-types";
import { go, routeReady } from "../flows";
import { expectStable, forgetResize } from "../stability";

/**
 * One row of the auditors' ledger (e2e/persona/RUBRIC.md): what a persona did on one screen of a hot path, measured.
 * The columns the auditors fill by eye (missing paths, buttons to challenge, slop, verdict) start empty.
 */
type LedgerRow = {
  persona: Exclude<Who, "owner">; hot_path: string; step: string; route: string;
  clicks: number; time_to_first_row_ms: number | null; shift_score: number; control_shifts: number;
  captures: string[]; missing_paths: string[]; buttons_to_challenge: string[]; slop: string[]; verdict: "";
};

/** Widths the captures are taken at, in both themes. */
const WIDTHS = [1440, 1280, 390] as const;

/** The first data row of the screen's main table or grid (a header row holds no cell). */
const firstRow = (page: Page) =>
  page.getByRole("main").getByRole("row").filter({ has: page.getByRole("cell").or(page.getByRole("gridcell")) }).first();

/**
 * A hot path walked by one persona. Each `step` counts the clicks made through `click`/`select`, times the first row
 * when the step names one, reads the layout shifts since the previous step (and holds them to expectStable's budget),
 * and attaches light and dark captures at every audit width. `done` attaches the ledger rows as JSON.
 */
export function journey(page: Page, persona: LedgerRow["persona"], hotPath: string) {
  const rows: LedgerRow[] = [];
  let clicks = 0;
  // Paths found missing while a step runs belong to that step's row, which is written when the step ends.
  let pending: string[] | null = null;
  const counted = {
    click: async (target: Locator) => { clicks++; await target.click(); },
    select: async (target: Locator, value: string) => { clicks++; await target.selectOption(value); },
    press: async (target: Locator, key: string) => { clicks++; await target.press(key); },
  };
  return {
    ...counted,
    /** Opens `path` in-app (no reload), as the shell's own links do; a registered redirect is followed. */
    open: (path: string) => go(page, path, true),
    async step(name: string, body: () => Promise<unknown>, row?: Locator | null) {
      clicks = 0;
      pending = [];
      const started = Date.now();
      try {
        await body();
      } catch (error) {
        // The ledger keeps the steps walked so far and where the walk stopped; the test still fails on the error.
        rows.push({
          persona, hot_path: hotPath, step: name, route: new URL(page.url()).pathname, clicks, time_to_first_row_ms: null, shift_score: 0,
          control_shifts: 0, captures: [], missing_paths: [...pending, `stopped: ${String((error as Error).message).split("\n")[0]}`], buttons_to_challenge: [], slop: [], verdict: "",
        });
        await test.info().attach(`ledger-${persona}-${hotPath}`, { contentType: "application/json", body: JSON.stringify(rows, null, 2) });
        throw error;
      }
      let ttfr: number | null = null;
      if (row !== null) {
        // Bounded: a screen with no row is a finding for the ledger, not a reason to stop the walk.
        const shown = await (row ?? firstRow(page)).waitFor({ state: "visible", timeout: 60_000 }).then(() => true, () => false);
        if (shown) ttfr = Date.now() - started;
        else pending.push("no data row within 60 s");
      }
      await routeReady(page).catch(() => undefined);
      const shifts = await page.evaluate(() => (window.__shifts ?? []).map((s) => ({ value: s.value, control: s.control })));
      await expectStable(page, `${persona} · ${hotPath} · ${name}`);
      const captures = await capture(page, `${persona}-${hotPath}-${name}`);
      const route = new URL(page.url()).pathname + new URL(page.url()).search;
      const entry: LedgerRow = {
        persona, hot_path: hotPath, step: name, route, clicks, time_to_first_row_ms: ttfr,
        shift_score: Number(shifts.reduce((sum, s) => sum + s.value, 0).toFixed(4)), control_shifts: shifts.filter((s) => s.control).length,
        captures, missing_paths: pending, buttons_to_challenge: [], slop: [], verdict: "",
      };
      pending = null;
      rows.push(entry);
      test.info().annotations.push({ type: "persona-step", description: `${persona} ${hotPath} › ${name}: ${clicks} clicks, first row ${ttfr ?? "n/a"} ms, shift ${entry.shift_score}` });
      return entry;
    },
    /** Continue the walk so a missing path does not discard evidence from later steps. */
    missing(what: string) {
      (pending ?? rows.at(-1)?.missing_paths)?.push(what);
      test.info().annotations.push({ type: "persona-missing", description: `${persona} ${hotPath}: ${what}` });
    },
    async done() {
      await test.info().attach(`ledger-${persona}-${hotPath}`, { contentType: "application/json", body: JSON.stringify(rows, null, 2) });
      if (process.env.E2E_PERSONA_REQUIRE_COMPLETE === "1") {
        const gaps = rows.flatMap(row => row.missing_paths.map(path => `${row.step} — ${path}`));
        expect(gaps, `${persona} ${hotPath} must complete every step`).toEqual([]);
      }
      return rows;
    },
  };
}

/** Light and dark captures at each audit width, attached to the test; the caller's viewport and theme come back after. */
async function capture(page: Page, name: string) {
  const html = page.locator("html"), theme = await html.getAttribute("data-theme"), viewport = page.viewportSize();
  const names: string[] = [];
  try {
    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: 900 });
      for (const mode of ["light", "dark"]) {
        await html.evaluate((el, value) => { el.dataset.theme = value; }, mode);
        await page.evaluate(() => document.fonts.ready.then(() => undefined));
        const file = [name.replace(/[^\w-]+/g, "-"), width, mode].join("-") + ".png";
        await test.info().attach(file, { contentType: "image/png", body: await page.screenshot({ fullPage: false, animations: "disabled" }) });
        names.push(file);
      }
    }
  } finally {
    await html.evaluate((el, value) => (value === null ? delete el.dataset.theme : (el.dataset.theme = value)), theme);
    if (viewport) await page.setViewportSize(viewport);
    // The captures resized the page: what that moved is the test's doing, not the next step's.
    await forgetResize(page);
  }
  return names;
}

/**
 * A by-id or search attempt that must show persona B nothing: the screen's refusal or empty state, never the target.
 * `leak` is what would prove a leak on screen (the target's name or number).
 */
export async function expectBlind(page: Page, leak: readonly string[], context: string) {
  // The whole page, not only main: a top-bar result list, a toast or a side pane can carry a name too.
  const text = await page.locator("body").innerText();
  expect(leak.filter((value) => text.includes(value)), `${context}: out-of-scope values on screen`).toEqual([]);
}

/**
 * Approves the open org change's current step from its decision card, as the step's holder does. Answers "approved",
 * "not offered" when the card offers this person no approve (it is not their step), or the server's refusal code when
 * the card offered approve and the server refused it: a dead end the ledger records.
 */
export async function approveOrgChangeStep(page: Page, click: (target: Locator) => Promise<void>) {
  const label = commitLabel({ kind: "orgChange", mode: "approve" });
  const approve = page.getByRole("button", { name: new RegExp(`^${label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`) }).first();
  if (!(await approve.waitFor({ state: "visible", timeout: 10_000 }).then(() => true, () => false))) return "not offered";
  const decided = page.waitForResponse((r) => r.request().method() === "POST" && /\/approval-steps\/[^/]+\/decision$|\/approvals\/[^/]+\/decision$/.test(new URL(r.url()).pathname));
  await click(approve);
  const answer = await decided;
  if (answer.ok()) return "approved";
  const body = await answer.json().catch(() => null) as { error?: { code?: string } } | null;
  return `refused ${answer.status()} ${body?.error?.code ?? ""}`.trim();
}
