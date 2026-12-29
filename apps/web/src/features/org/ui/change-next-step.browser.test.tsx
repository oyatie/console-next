// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, pressEscapeIn, type Browser, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./change-next-step.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/change-next-step-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/change-next-step-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Next step</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const redraft = () => page.getByRole("button", { name: t("orgChange.redraft"), exact: true });

/** Opens the redraft form from the keyboard and leaves it unchanged with Escape. */
async function openAndDismiss(search: string) {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test${search}`, redraft());
  await redraft().focus();
  await page.keyboard.press("Enter");
  const form = page.getByRole("dialog", { name: t("orgChange.redraft") });
  await element(form).toBeVisible();
  await pressEscapeIn(page, form);
  await element(form).toHaveCount(0);
}

test("in the Console pane, closing the redraft form returns keyboard focus to the button that opened it", async () => {
  await openAndDismiss("?flat");
  await element(redraft()).toBeFocused();
});

test("in the Classic card, closing the redraft form moves focus to the next-step heading, as before", async () => {
  await openAndDismiss("");
  await element(page.getByRole("heading", { name: t("orgChange.next.title"), exact: true })).toBeFocused();
});

test("a warning to confirm waits for its tick, and one that appeared since stops the submission until it is read", async () => {
  const sent: unknown[] = [];
  await page.route("**/api/v1/org-changes/draft-change/submit", async (route) => {
    sent.push(route.request().postDataJSON());
    await route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ error: { code: "org_change.refuse.check_changed", message: "changed" } }) });
  });
  const ends = (count: number) => page.getByRole("checkbox", { name: t("orgChange.preflight.code.ACCESS_ENDS", { count }) });
  const submit = page.locator('button[type="submit"]');
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?draft`, submit);
  await submit.click();
  await element(page.getByText(t("composer.signoffs.missing"), { exact: true })).toBeVisible();
  element(sent).toEqual([]);
  await page.getByText(t("orgChange.preflight.code.ACCESS_ENDS", { count: 1 })).click();
  await submit.click();
  await element(page.locator("output")).toHaveText(t("org_change.refuse.check_changed"));
  await element(ends(2)).not.toBeChecked();
  await element(page.getByText(t("composer.signoffs.missing"), { exact: true })).toHaveCount(0);
  await page.getByText(t("orgChange.preflight.code.ACCESS_ENDS", { count: 2 })).click();
  await submit.click();
  await element.poll(() => sent).toEqual([
    { receipt: "first", acknowledged: ["ACCESS_ENDS"] },
    { receipt: "second", acknowledged: ["ACCESS_ENDS"] },
  ]);
});

const PLACES = {
  page: { search: "?decide", label: () => commitLabel({ kind: "orgChange", mode: "approve" }) },
  sole: { search: "?decide&sole", label: () => t("orgChange.sole.open") },
  pane: { search: "?inbox=pane", label: () => t("uiWorklist.approve") },
  row: { search: "?inbox=row", label: () => commitLabel({ kind: "entityRecord", mode: "approve" }) },
};

/**
 * The closing waits for an approval, on its page or in the inbox. `choose`: somebody else decides where the access
 * goes, which makes it version 2. `lose`: the choices cannot be read from the start. `hold`: their next read waits.
 */
async function openDecision(place: keyof typeof PLACES, lose = false) {
  let version = 1;
  let held = Promise.resolve();
  const sent: unknown[] = [];
  const change = () => ({
    id: "closing-change", version: String(version), code: "OC-2026-0002", kind: "DISSOLVE", status: "IN_APPROVAL", target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
    effectiveDate: "2026-12-20", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1, draftedBy: "drafter", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
    proposal: [{ op: "DISSOLVE_ORG_UNIT", orgUnitId: "unit" }], approvalSteps: [{ id: "step-1", stepOrder: 1, roleKey: "hr", decision: "PENDING" }], settlementItems: [], events: [],
  });
  const access = () => ({ version: String(version), moves: [{
    grantId: "grant", accountId: "account", accountName: "Synthetic Manager", roleName: "HR", unitId: "unit", unitName: "Platform team", mayChoose: false,
    ...(version === 1 ? { state: "UNDECIDED" } : { state: "MOVES", to: { kind: "WORKPLACE", nodeId: "place", name: "Head office" } }),
  }] });
  await page.route("**/api/v1/org-units*", route => route.fulfill({ json: { items: [] } }));
  await page.route("**/api/v1/org-changes/closing-change", route => route.fulfill({ json: change() }));
  await page.route("**/api/v1/org-changes/closing-change/access-moves", async route => {
    const read = access();
    await held;
    await route.fulfill(lose ? { status: 500, json: { error: { code: "internal", message: "internal" } } } : { json: read });
  });
  await page.route("**/api/v1/org-changes/closing-change/approval-steps/step-1/decision", route => {
    const body = route.request().postDataJSON() as { expected_version?: string };
    sent.push(body.expected_version);
    return body.expected_version === String(version)
      ? route.fulfill({ json: { ...change(), status: "APPROVED" } })
      : route.fulfill({ status: 409, json: { error: { code: "lifecycle.refuse.stale_version", message: "stale" } } });
  });
  const { search, label } = PLACES[place];
  const approve = page.getByRole("button", { name: label() }).first();
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test${search}`, lose ? page.getByRole("alert") : approve);
  if (place === "row" && !lose) await element(approve).toBeEnabled();
  else if (!lose) await element(undecided()).toBeVisible();
  return { approve, label: label(), sent, choose: () => { version = 2; }, hold: () => { let release = () => {}; held = new Promise(resolve => { release = resolve; }); return release; } };
}
const undecided = () => page.getByText(t("orgChangeAccess.open", { count: 1 }), { exact: true });
const moved = () => page.getByText(t("orgChangeAccess.move", { count: 1 }), { exact: true });
const toChange = () => page.getByRole("link", { name: t("home.decide.review"), exact: true });

test.each(["page", "pane"] as const)("a choice about the access made since is on the %s before it can be approved, and a second press in that moment approves nothing", async (place) => {
  const { approve, label, sent, choose } = await openDecision(place);
  choose();
  // Whichever button stands there when the choice is first drawn: the one pressed first may have been replaced.
  const second = page.evaluate(([label, drawn]) => new Promise<void>(done => {
    new MutationObserver((_, seen) => {
      if (!document.body.textContent.includes(drawn!)) return;
      seen.disconnect();
      [...document.querySelectorAll("button")].find(b => b.textContent.startsWith(label!))!.click();
      done();
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  }), [label, t("orgChangeAccess.move", { count: 1 })]);
  await approve.click();
  await second;
  await element(page.getByRole("alert")).toContainText(t("lifecycle.refuse.stale_version"));
  await element(moved()).toBeVisible();
  await element(approve).toBeEnabled();
  element(sent).toEqual(["1"]);
  await approve.click();
  await element.poll(() => sent).toEqual(["1", "2"]);
});

test("an inbox row, which does not say what becomes of the access, leads to the change once that was chosen anew", async () => {
  const { approve, sent, choose } = await openDecision("row");
  choose();
  await approve.click();
  await element(page.getByRole("alert")).toContainText(t("lifecycle.refuse.stale_version"));
  await element(toChange()).toHaveAttribute("href", "/org/changes/closing-change");
  await element(approve).toHaveCount(0);
  element(sent).toEqual(["1"]);
});

test("a pane that opens beside a row that has just read the access can be decided", async () => {
  await openDecision("row");
  await page.getByRole("button", { name: t("uiWorklist.reject"), exact: true }).click();
  await element(undecided()).toBeVisible();
  await element(page.locator("[data-decision-pane]")).toBeVisible();
});

test.each(["page", "pane", "row", "sole"] as const)("a closing is not approved on the %s while what becomes of the access cannot be read", async (place) => {
  const { approve, sent, hold } = await openDecision(place, true);
  if (place === "page" || place === "sole") await element(approve).toBeDisabled();
  else await element(toChange()).toHaveAttribute("href", "/org/changes/closing-change");
  // The same while that read is made again.
  const release = hold();
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await element(page.getByRole("alert")).toHaveCount(0);
  for (const button of await approve.all()) await button.dispatchEvent("click");
  await page.waitForTimeout(100);
  element(sent).toEqual([]);
  await element(page.getByRole("dialog")).toHaveCount(0);
  release();
  await element(page.getByRole("alert").first()).toBeVisible();
});

test("while only the change has been read again, an approval still names the choices that are drawn", async () => {
  const { approve, sent, choose, hold } = await openDecision("page");
  const release = hold();
  choose();
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await element(page.locator("output")).toHaveText("2");
  await element(moved()).toHaveCount(0);
  await approve.click();
  await element.poll(() => sent).toEqual(["1"]);
  release();
  await element(moved()).toBeVisible();
});

test("a sole holder confirms nothing while the change was read again and what becomes of the access was not", async () => {
  const { approve, choose, hold } = await openDecision("sole");
  await approve.click();
  const sheet = page.getByRole("dialog");
  const release = hold();
  choose();
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await element(page.locator("output")).toHaveText("2");
  await sheet.getByText(t("orgChange.sole.acknowledge", { count: 1 }), { exact: true }).click();
  const confirm = sheet.getByRole("button", { name: t("orgChange.sole.approve") });
  await element(confirm).toBeDisabled();
  await element(sheet.getByText(t("approvals.viewer.changed"), { exact: true })).toBeVisible();
  await element(sheet.getByRole("button", { name: t("uiOverrideSheet.back"), exact: true })).toBeEnabled();
  release();
  await element(sheet.getByText(t("orgChangeAccess.move", { count: 1 }), { exact: true })).toBeVisible();
  await element(confirm).toBeEnabled();
});

test("while one item of a dissolution is recorded, the note begun on the next keeps the keyboard", async () => {
  const { promise: held, resolve: release } = Promise.withResolvers<void>();
  const grant = { feature: "org_change_apply", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false };
  await page.route("**/api/v1/me/authz", route => route.fulfill({ json: { capabilities: [grant] } }));
  await page.route("**/api/v1/org-changes/rejected-change/settlement-items/keys/complete", async route => { await held; await route.fulfill({ json: {} }); });
  const memo = (label: string) => page.getByRole("textbox", { name: t("orgChange.settle.memo", { label }) });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?settle`, memo("Keys"));
  await memo("Keys").fill("Handed over");
  await page.locator('button[type="submit"]').first().click();
  await memo("Lease").click();
  await page.keyboard.type("Ended ");
  release();
  await element(page.getByRole("status")).toHaveText(t("orgChange.receipt.settled", { label: "Keys", code: "OC-2026-0001" }));
  await page.evaluate(async () => { for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame); });
  await page.keyboard.type("today");
  await element(memo("Lease")).toHaveValue("Ended today");
});

test("a press on submit counts while the edit just saved is read again, and somebody else's edit is still checked", async () => {
  const day = (revision: number) => `2026-12-01T00:1${revision}:00Z`;
  let stored = { revision: 0, reason: "Team restructure" };
  let held = Promise.resolve();
  let checks = 0;
  const sent: unknown[] = [];
  const change = () => ({
    id: "record-change", code: "OC-2026-0003", kind: "REORG", status: "DRAFT", target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
    effectiveDate: "2099-12-01", reason: stored.reason, headcount: 0, siteCount: 0, teamCount: 1, draftedBy: "drafter", createdAt: day(0), updatedAt: day(stored.revision),
    proposal: [], approvalSteps: [], settlementItems: [], events: [],
  });
  await page.route("**/api/v1/org-changes/record-change", async route => {
    if (route.request().method() === "PATCH") stored = { revision: 1, ...route.request().postDataJSON() as { reason: string } };
    else await held;
    await route.fulfill({ json: change() });
  });
  await page.route("**/api/v1/org-changes/record-change/preflight", async route => {
    checks++;
    // The saved edit checked a second time would hold the button for as long as this takes.
    if (checks === 3 && stored.revision === 1) return;
    await route.fulfill({ json: { ...change(), preflight: { computedAt: day(1), stale: false, headcount: 0, dependentsTotal: 0, blockers: [], warnings: [], receipt: `check-${stored.revision}` } } });
  });
  await page.route("**/api/v1/org-changes/record-change/submit", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ json: { ...change(), status: "IN_APPROVAL" } }); });
  const submit = page.locator('button[type="submit"]');
  const edit = page.getByRole("button", { name: t("orgChange.edit"), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?record`, edit);
  await edit.click();
  const reason = page.getByRole("textbox", { name: t("orgChange.reason") });
  await reason.fill("Moved to spring");
  const { promise, resolve: land } = Promise.withResolvers<void>();
  held = promise;
  await submit.last().click();
  await element(reason).toHaveCount(0);
  await element.poll(() => checks).toBe(2);
  await element(submit).toBeEnabled();
  await submit.hover();
  await page.mouse.down();
  land();
  await element(page.locator("output")).toHaveText("Moved to spring");
  await page.mouse.up();
  await element.poll(() => sent).toEqual([{ receipt: "check-1", acknowledged: [] }]);
  element(checks).toBe(2);
  stored = { revision: 2, reason: "Edited elsewhere" };
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await element.poll(() => checks).toBe(3);
});
