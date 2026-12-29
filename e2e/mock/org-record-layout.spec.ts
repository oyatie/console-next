// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fits } from "../a11y";
import { scroller } from "../shell";
import { clearShifts, expectStable, recordShifts } from "../stability";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { AT, authz, id, user } from "./fixtures";
import { orgChange } from "./org-changes";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { orgChangeScreens } from "../states/registry";
import type { components } from "@console/api/schema";

test.beforeAll(() => loadCatalog("ko"));

/** The change's history by its name: Classic draws it as a side panel, Console as a section of the document's rail. */
const changeHistory = (page: Page) => page.getByRole("complementary", { name: t("orgChange.history"), exact: true })
  .or(page.getByRole("region", { name: t("orgChange.history"), exact: true }));

for (const width of [1280, 1440, 390]) for (const theme of ["light", "dark"]) {
  test(`org summary keeps its content and desktop position after rejection at ${width}px ${theme}`, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 1280 ? 720 : 900 });
    await page.addInitScript(recordShifts);
    await page.emulateMedia({ colorScheme: theme as "light" | "dark" });
    const screen = orgChangeScreens[1];
    const fixture = await mockScreen(page, screen, "approval");
    await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities,
      { feature: "org_change_approve", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false },
    ] } });
    let record: components["schemas"]["OrgChangeDetail"] = { ...orgChange("approval"), draftedBy: id(5), events: [
      { at: AT, actor: id(5), actorName: "김기안", action: "create" },
      { at: AT, actor: id(5), actorName: "김기안", action: "draft.update" },
      { at: AT, actor: id(5), actorName: "김기안", action: "submit" },
    ] };
    let decided = false;
    let releaseRead!: () => void;
    const heldRead = new Promise<void>(resolve => { releaseRead = resolve; });
    let readStarted!: () => void;
    const reading = new Promise<void>(resolve => { readStarted = resolve; });
    await mockRoute(page, "get", "/api/v1/org-changes/{id}", async () => {
      if (decided) { readStarted(); await heldRead; }
      return { status: 200, json: record };
    });
    await mockRoute(page, "post", "/api/v1/org-changes/{id}/approval-steps/{stepId}/decision", () => {
      record = { ...record, status: "REJECTED", approvalSteps: record.approvalSteps.map(step => ({ ...step, decision: "REJECTED", decidedBy: user.id, decidedAt: AT, memo: "시행일 재검토" })),
        events: [...record.events, { at: AT, actor: user.id, actorName: user.display_name, action: "step.decide", reason: "hr:REJECTED" }],
      };
      decided = true;
      return { status: 200, json: record };
    });
    try {
      await page.goto(screen.path);
      const proposal = page.getByRole("region", { name: t("orgChange.proposal"), exact: true });
      const reject = page.getByRole("button", { name: commitLabel({ kind: "orgChange", mode: "reject" }), exact: true });
      await expect(reject).toBeEnabled();
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      const reason = page.getByRole("region", { name: t("orgChange.reason"), exact: true });
      await expect(reason).toContainText(record.reason);
      const history = changeHistory(page);
      const rows = history.getByRole("listitem");
      await expect(rows).toHaveCount(record.events.length);
      await expect(rows.first()).toContainText(t("orgChange.event.submit", { actor: "김기안" }));
      const rowPositions = () => rows.evaluateAll(elements => elements.map(el => ({ text: el.textContent, y: el.getBoundingClientRect().top })));
      const scrolled = await scroller(page);
      const position = async () => {
        const top = await scrolled.evaluate(element => element.scrollTop);
        const [summary, log] = [(await proposal.boundingBox())!, (await history.boundingBox())!];
        return [summary.height, ...(width === 1440 ? [summary.y + top, log.y + top] : [])];
      };
      const before = await position();
      await reject.click();
      await page.getByLabel(t("orgChange.decide.reject.reason")).fill("시행일 재검토");
      await page.evaluate(clearShifts);
      const answer = page.waitForResponse(response => response.request().method() === "POST" && response.url().endsWith("/decision"));
      await reject.click();
      await (await answer).finished();
      await reading;
      // A loaded host can deliver the re-read after the command's layout-stability window.
      await page.waitForTimeout(1800);
      const existingRows = await rowPositions();
      releaseRead();
      await expect(page.getByRole("status").filter({ hasText: t("orgChange.decided.REJECTED", { role: "인사", code: record.code }) })).toBeVisible();
      await expect(reason).toContainText(record.reason);
      expect(await position()).toEqual(before);
      await expect(rows).toHaveCount(record.events.length);
      await expect(rows.first()).toContainText(t("orgChange.event.rejected", { actor: user.display_name, role: "인사" }));
      await expectStable(page, "org change page (rejected)");
      expect((await rowPositions()).filter(row => existingRows.some(existing => existing.text === row.text)))
        .toEqual(existingRows);
      if (width === 390) {
        // The receipt stands in the page, beside the next step: it floats over no row.
        await expect(page.locator("[data-status-dock]")).toHaveCount(0);
        const receipt = (await page.locator("#change-receipt").boundingBox())!, last = (await rows.last().boundingBox())!;
        expect(receipt.y >= last.y + last.height || receipt.y + receipt.height <= last.y).toBe(true);
      }
      await fits(page, "org rejection");
      await page.screenshot({ path: test.info().outputPath("rejected.png") });
      expect(fixture.unexpected).toEqual([]);
    } finally { releaseRead(); await page.close(); fixture.release(); }
  });
}

for (const width of [1440, 390]) {
  test(`org summary keeps its height after submission at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const screen = orgChangeScreens[1];
    const fixture = await mockScreen(page, screen, "draft");
    await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities,
      { feature: "org_change_draft", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false },
    ] } });
    let record = { ...orgChange("draft"), headcount: 0 };
    await mockRoute(page, "get", "/api/v1/org-changes/{id}", () => ({ status: 200, json: record }));
    await mockRoute(page, "post", "/api/v1/org-changes/{id}/submit", () => {
      record = { ...record, headcount: record.preflight!.headcount, status: "IN_APPROVAL", approvalSteps: orgChange("approval").approvalSteps };
      return { status: 200, json: record };
    });
    try {
      await page.goto(screen.path);
      const proposal = page.getByRole("region", { name: t("orgChange.proposal"), exact: true });
      const submit = page.getByRole("button", { name: commitLabel({ kind: "orgChange", mode: "apply" }), exact: true });
      await expect(submit).toBeEnabled();
      await expect(page.getByRole("region", { name: t("approvals.preview.facts"), exact: true })).toContainText(t("orgPropose.diff.count", { count: record.preflight!.headcount }));
      const before = (await proposal.boundingBox())!.height;
      await submit.click();
      await expect(page.locator("#change-receipt")).toBeFocused();
      expect((await proposal.boundingBox())!.height).toBe(before);
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

// Older pages retain their first event when a new decision arrives; the first page shows the newest event.
test("org history opens newest-first and keeps an older page anchored on refresh", async ({ page }) => {
  const screen = orgChangeScreens[1];
  const fixture = await mockScreen(page, screen, "large");
  let record = orgChange("large");
  record.events = record.events.map((event, i) => ({ ...event, actorName: `기록자 ${i}` }));
  await mockRoute(page, "get", "/api/v1/org-changes/{id}", () => ({ status: 200, json: record }));
  try {
    await page.goto(screen.path);
    const history = changeHistory(page);
    const rows = history.getByRole("listitem");
    await expect(rows).toHaveCount(50);
    await expect(rows.first()).toContainText("기록자 1999님");
    await history.getByRole("button", { name: t("common.page.next"), exact: true }).click();
    await expect(rows.first()).toContainText("기록자 1949님");
    record = { ...record, events: [...record.events, { at: AT, actor: user.id, actorName: "새 기록자", action: "submit" }] };
    await page.evaluate(() => { window.dispatchEvent(new Event("offline")); window.dispatchEvent(new Event("online")); });
    await expect(history).toContainText("2,001");
    await expect(rows.first()).toContainText("기록자 1949님");
    await history.getByRole("button", { name: t("common.page.prev"), exact: true }).click();
    await expect(rows.first()).toContainText("새 기록자님");
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

/** A draft the reader may submit, on its record. */
const openDraft = async (page: Page) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, orgChangeScreens[1], "draft");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities,
    { feature: "org_change_draft", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false },
  ] } });
  return fixture;
};

test("a draft's submit is drawn once its check has answered, never before and then moved by it", async ({ page }) => {
  const fixture = await openDraft(page);
  const name = commitLabel({ kind: "orgChange", mode: "apply" });
  await page.addInitScript(label => {
    const seen: boolean[] = (window as unknown as { submitSeen: boolean[] }).submitSeen = [];
    const look = () => { seen.push([...document.querySelectorAll("button")].some(b => b.textContent?.startsWith(label))); requestAnimationFrame(look); };
    requestAnimationFrame(look);
  }, name);
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  await mockRoute(page, "post", "/api/v1/org-changes/{id}/preflight", async () => { await held; return { status: 200, json: { ...orgChange("draft"), plannedSteps: [{ stepOrder: 1, roleKey: "hr", dueAt: AT }] } }; });
  try {
    await page.goto(orgChangeScreens[1].path);
    await page.locator("#change-title").waitFor();
    const check = page.getByRole("region", { name: t("orgChange.preflight"), exact: true });
    await expect(check).toContainText(t("orgChange.preflight.rerunning"));
    await page.waitForTimeout(300);
    expect(await page.evaluate(() => (window as unknown as { submitSeen: boolean[] }).submitSeen.includes(true))).toBe(false);
    // The history below the planned line waits for it too.
    const history = page.getByRole("complementary", { name: t("orgChange.history"), exact: true });
    await expect(history).toHaveCount(0);
    release();
    await expect(page.getByRole("button", { name, exact: true })).toBeEnabled();
    await expect(check).toContainText(t("orgChange.preflight.passed.CHANGE_REHEARSED"));
    const line = await page.getByRole("region", { name: t("orgChange.chain.planned"), exact: true }).boundingBox();
    expect(line!.y + line!.height).toBeLessThanOrEqual((await history.boundingBox())!.y);
    expect(fixture.unexpected).toEqual([]);
  } finally { release(); await page.close(); fixture.release(); }
});

test("a submit the server's check stops is told as a stop, not as a success", async ({ page }) => {
  const fixture = await openDraft(page);
  await mockRoute(page, "post", "/api/v1/org-changes/{id}/submit", { status: 409, json: { error: { code: "preflight_blocked", message: "Blocked", reasons: ["ORG_UNIT_ACTIVE_MEMBERS"] } } });
  try {
    await page.goto(orgChangeScreens[1].path);
    await page.getByRole("button", { name: commitLabel({ kind: "orgChange", mode: "apply" }), exact: true }).click();
    const receipt = page.locator("#change-receipt");
    await expect(receipt).toContainText(t("orgChange.unsent", { count: 1 }));
    await expect(receipt).toHaveAttribute("data-tone", "danger");
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

test("a submit sends the check it was read on, and a check that has changed since is run again and told", async ({ page }) => {
  const fixture = await openDraft(page);
  let checks = 0;
  await mockRoute(page, "post", "/api/v1/org-changes/{id}/preflight", async () => { checks++; return { status: 200, json: orgChange("draft") }; });
  const sent: unknown[] = [];
  await page.route("**/api/v1/org-changes/*/submit", route => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ status: 409, json: { error: { code: "org_change.refuse.check_changed", message: "Changed" } } });
  });
  try {
    await page.goto(orgChangeScreens[1].path);
    await page.getByRole("button", { name: commitLabel({ kind: "orgChange", mode: "apply" }), exact: true }).click();
    const receipt = page.locator("#change-receipt");
    await expect(receipt).toContainText(t("org_change.refuse.check_changed"));
    await expect(receipt).toHaveAttribute("data-tone", "danger");
    expect(sent).toEqual([{ receipt: "read", acknowledged: [] }]);
    await expect.poll(() => checks).toBe(2);
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});
