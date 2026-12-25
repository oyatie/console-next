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

/** The closing waits for an approval. `choose`: somebody else decides where the access goes, which makes it version 2. */
async function openDecision() {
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
  await page.route("**/api/v1/org-changes/closing-change", route => route.fulfill({ json: change() }));
  await page.route("**/api/v1/org-changes/closing-change/access-moves", async route => { const read = access(); await held; await route.fulfill({ json: read }); });
  await page.route("**/api/v1/org-changes/closing-change/approval-steps/step-1/decision", route => {
    const body = route.request().postDataJSON() as { expected_version?: string };
    sent.push(body.expected_version);
    return body.expected_version === String(version)
      ? route.fulfill({ json: { ...change(), status: "APPROVED" } })
      : route.fulfill({ status: 409, json: { error: { code: "lifecycle.refuse.stale_version", message: "stale" } } });
  });
  const approve = page.locator('button[type="submit"]');
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}change-next-step-test?decide`, approve);
  await element(page.getByText(t("orgChangeAccess.state.UNDECIDED"), { exact: true })).toBeVisible();
  return { approve, sent, choose: () => { version = 2; }, hold: () => { let release = () => {}; held = new Promise(resolve => { release = resolve; }); return release; } };
}
const moves = () => t("orgChangeAccess.state.MOVES", { to: "Head office" });

test("a choice about the access made since is drawn before it can be approved, and a second press in that moment approves nothing", async () => {
  const { approve, sent, choose } = await openDecision();
  choose();
  // Whichever button stands there when the choice is first drawn: the one pressed first may have been replaced.
  const second = page.evaluate(([label, drawn]) => new Promise<void>(done => {
    new MutationObserver((_, seen) => {
      if (!document.body.textContent.includes(drawn!)) return;
      seen.disconnect();
      [...document.querySelectorAll("button")].find(b => b.textContent.startsWith(label!))!.click();
      done();
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  }), [commitLabel({ kind: "orgChange", mode: "approve" }), moves()]);
  await approve.click();
  await second;
  await element(page.getByRole("alert")).toContainText(t("lifecycle.refuse.stale_version"));
  await element(approve).toBeEnabled();
  element(sent).toEqual(["1"]);
  await approve.click();
  await element.poll(() => sent).toEqual(["1", "2"]);
});

test("while only the change has been read again, an approval still names the choices that are drawn", async () => {
  const { approve, sent, choose, hold } = await openDecision();
  const release = hold();
  choose();
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await element(page.locator("output")).toHaveText("2");
  await element(page.getByText(moves(), { exact: true })).toHaveCount(0);
  await approve.click();
  await element.poll(() => sent).toEqual(["1"]);
  release();
  await element(page.getByText(moves(), { exact: true })).toBeVisible();
});
