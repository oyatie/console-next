// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Locator, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible, expectAxe, fits } from "../a11y";
import { openNav } from "../shell";
import { recordShifts } from "../stability";
import { failure } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));

const item = {
  id: "approval-1", box: "pending", title: "영업 조직 개편안", summary: "영업1팀과 영업2팀을 하나의 조직으로 합칩니다.", document_no: "AP-2026-001",
  source: { key: "org_change", label: "조직 변경" }, status: { key: "IN_APPROVAL" },
  requester: { id: "account-1", name: "김기안", role: "인사팀" }, requested_at: "2026-11-03T01:00:00Z", due_at: "2026-11-05T01:00:00Z",
  facts: [{ key: "effective", label: "시행일", value: "2026. 11. 10." }],
  route: [
    { id: "first", role_key: "hr", assignee: "김기안", state: "done", meta: "11. 3. 10:00" },
    { id: "finance", role_key: "finance", assignee: "이재무", state: "done" },
    { id: "approve", role_key: "legal", assignee: "박결재", state: "current", meta: "내 차례" },
    { id: "executive", role_key: "executive", assignee: "정경영", state: "future" },
    { id: "last", role_key: "hr", assignee: "최인사", state: "future" },
  ],
  viewer: { kind: "org_change", id: "change-1" }, revision: 1,
} as const;

const response = (box = "pending") => ({
  items: box === "pending" ? [item] : [], focused: null, next_cursor: null,
  counts: { pending: 2, upcoming: 1, requested: 3, reference: 4, completed: 9 },
  sources: [{ key: "org_change", label: "조직 변경", count: 2 }, { key: "governance", label: "예외 승인", count: 1 }],
});

for (const { code, message } of [
  { code: "org_change.refuse.identity_unbound", message: "org_change.refuse.identity_unbound" },
  { code: "org_change_sod_violation", message: "requestOutcome.code.org_change_sod_violation" },
  { code: "future_refusal", message: "approvals.viewer.blockedHint" },
] as const) for (const width of [1440, 390]) for (const theme of ["light", "dark"]) test(`a ${code} approval explains the fix and opens the source record at ${width}px ${theme}`, async ({ page }, info) => {
  await mockScreen(page, screens[0], "empty");
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({ status: 200, json: {
    ...response(), items: [{ ...item, decision_refusal: code }],
  } }));
  await mockDocument(page, { ...item, decision_refusal: code });
  await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/approvals");
  await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
  await page.getByRole("row", { name: /영업 조직 개편안/ }).click();
  const panel = column(page);
  await expect(panel.getByText(t("approvals.field.verification"), { exact: true })).toHaveCount(1);
  await expect(panel.getByText(t(message), { exact: true })).toBeVisible();
  await expect(panel.getByRole("list", { name: t("approvals.preview.route"), exact: true })).not.toContainText(item.route[2].meta);
  // Console names the link after the source kind too; the shared label stays inside it.
  await expect(panel.getByRole("link", { name: t("approvals.openSource") })).toHaveAttribute("href", "/org/changes/change-1");
  await expect(panel.getByRole("link", { name: "결재 문서 열기", exact: true })).toHaveCount(0);
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  await page.screenshot({ path: info.outputPath(`approval-blocked-${width}-${theme}.png`), fullPage: true });
  await expectAxe(page, `blocked approval ${width}px ${theme}`);
  if (width === 390) await fits(page, "blocked approval");
});

const documentOf = (source: object) => ({ ...source, body: [{ key: "change", label: "변경 내용", value: "영업1팀과 영업2팀을 영업팀으로 통합" }],
  revision: 1, fingerprint: "sha256:approval-1-r1", consequence: "승인하면 조직 변경이 시행일에 반영됩니다.", opinion_max: 1000, my_actions: { kind: "none" } });
/** The document column reads the selected document by id. */
const mockDocument = (page: Page, source: object = item) => page.route(url => /^\/api\/v1\/approvals\/[^/]+$/.test(url.pathname),
  route => route.fulfill({ status: 200, json: documentOf({ ...source, id: decodeURIComponent(new URL(route.request().url()).pathname.split("/").pop()!) }) }));
const column = (page: Page) => page.getByRole("complementary", { name: "결재 문서", exact: true });
/** The decision commands by their exact names: a source filter's name may hold the same words. */
const decisionButtons = (scope: Page | Locator) => scope.getByRole("button", { name: t("uiWorklist.approve"), exact: true })
  .or(scope.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true }))
  .or(scope.getByRole("button", { name: t("uiApprovalCard.return"), exact: true }));

async function mockApprovals(page: Page, reply: "ready" | "failed" | "refused" = "ready", pending?: Promise<void>) {
  const queries: URLSearchParams[] = [];
  await page.route(url => url.pathname === "/api/v1/approvals", async route => {
    if (route.request().method() !== "GET") return route.fallback();
    const query = new URL(route.request().url()).searchParams;
    queries.push(query);
    await pending;
    if (reply === "failed") return route.fulfill({ status: 503, json: failure("service_unavailable") });
    if (reply === "refused") return route.fulfill({ status: 403, json: failure("forbidden") });
    return route.fulfill({ status: 200, json: response(query.get("box") ?? "pending") });
  });
  return queries;
}

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
  test(`approval inbox filters, previews and opens a viewer at ${width}px ${theme}`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(recordShifts);
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const mock = await mockScreen(page, screens[0], "empty");
    const initial = Promise.withResolvers<void>();
    const queries = await mockApprovals(page, "ready", initial.promise);
    await mockDocument(page);
    await page.goto("/approvals");
    const tabs = page.getByRole("navigation", { name: t("approvals.tabs"), exact: true });
    const tabBoxes = () => tabs.getByRole("link").evaluateAll(links => links.map(link => {
      const { x, width, height } = link.getBoundingClientRect();
      return { x, width, height };
    }));
    await expect(tabs.getByRole("link")).toHaveCount(5);
    await page.evaluate(() => document.fonts.ready);
    const pendingTabs = await tabBoxes();
    expect(await tabs.evaluate(nav => nav.scrollHeight - nav.clientHeight)).toBe(0);
    initial.resolve();
    await expect(page.getByRole("heading", { level: 1, name: t("approvals.title"), exact: true })).toBeVisible();
    await expect((await openNav(page)).getByRole("link", { name: new RegExp(`^${t("approvals.title")}`) })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(tabs.getByRole("link")).toHaveCount(5);
    await expect(tabs.getByRole("link", { name: /대기/ })).toHaveAttribute("aria-current", "page");
    const row = page.getByRole("row", { name: /영업 조직 개편안/ });
    // At phone width Console sets the number and the requester inside the row's one-line summary.
    await expect(row.getByText(item.document_no).filter({ visible: true }).first()).toBeVisible();
    if (width === 390) expect((await row.boundingBox())!.height).toBeLessThanOrEqual(280);
    await expect(row.getByText(item.requester.name).filter({ visible: true }).first()).toBeVisible();
    expect(await tabBoxes()).toEqual(pendingTabs);
    await expectAccessible(page, `approval list ${width}px ${theme}`);
    if (width === 390) await fits(page, "approval list");
    await page.screenshot({ path: info.outputPath(`approvals-${width}-${theme}-before.png`), fullPage: true });
    await page.getByRole("row", { name: /영업 조직 개편안/ }).click();
    const panel = column(page);
    await expect(panel.getByRole("heading", { name: "영업 조직 개편안", exact: true })).toBeVisible();
    await expect(panel.getByText(t("enum.orgChangeStatus.IN_APPROVAL"), { exact: true })).toBeVisible();
    await expect(panel.getByText(/hr|executive|IN_APPROVAL/, { exact: true })).toHaveCount(0);
    await expect(panel.getByText(new RegExp(t("enum.approvalRole.executive"))).first()).toBeVisible();
    const chain = panel.getByRole("list", { name: "결재선", exact: true });
    await expect(chain.getByRole("listitem")).toHaveCount(item.route.length);
    // How a step joins its role and assignee is each style's own; the split list's row and its route chips are Classic's
    // (pinned below).
    const current = item.route.find(step => step.state === "current")!;
    await expect(chain.locator('[aria-current="step"]')).toContainText(t("enum.approvalRole.legal"));
    await expect(chain.locator('[aria-current="step"]')).toContainText(current.assignee);
    await expect(panel.getByRole("link", { name: t("approvals.openSource") })).toHaveAttribute("href", "/org/changes/change-1");
    await expect(decisionButtons(page)).toHaveCount(0);
    await page.screenshot({ path: info.outputPath(`approvals-${width}-${theme}-preview.png`), fullPage: true });
    // Preview opening inherits a shell shift; keep its axe audit separate from the list arrival audit.
    await expectAxe(page, `approval inbox ${width}px ${theme}`);
    if (width === 390) await fits(page, "approval inbox");
    await panel.getByRole("button", { name: t(width === 390 ? "common.back" : "common.closePanel"), exact: true }).click();
    await page.getByRole("button", { name: /문서 종류/ }).click();
    await page.getByRole("option", { name: /조직 변경/ }).click();
    await expect.poll(() => queries.at(-1)?.get("source")).toBe("org_change");
    await tabs.getByRole("link", { name: /예정/ }).click();
    await expect(page).toHaveURL(/box=upcoming/);
    await expect(page.getByRole("heading", { name: "예정된 결재가 없습니다", exact: true })).toBeVisible();
    await page.getByRole("searchbox", { name: "결재 문서 검색", exact: true }).fill("영업");
    await expect.poll(() => queries.at(-1)?.get("q")).toBe("영업");
    expect(mock.unexpected).toEqual([]);
  });
}

const longItem = {
  ...item,
  title: "전사 영업 조직 개편 및 인사 운영 체계 변경 승인요청",
  document_no: "OC-2026-HR-1103-001",
};

async function openLongList(page: Page, width: number, released: boolean) {
  await page.setViewportSize({ width, height: 900 });
  await mockScreen(page, screens[0], "empty");
  if (released) await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["approvals-return-bulk-print"] } });
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({
    json: { ...response(), items: [longItem] },
  }));
  await page.goto("/approvals");
  return page.getByRole("grid", { name: t("approvals.list"), exact: true }).getByRole("columnheader");
}

// Console approval list columns: status first and the open command last. Beside a paper on a small laptop the number
// and the route still have room; the requester and the date only where the desk is wide. Once returns are released,
// bulk selection leads (its header is the select-all box, with no text) and the due date follows the route.
for (const [width, released] of [[1280, false], [1440, false], [1440, true]] as const) test(`Console approval list columns at ${width}px${released ? " once returns are released" : ""}`, async ({ page }) => {
  const select = released ? [""] : [];
  const due = released ? [t("approvals.col.dueAt")] : [];
  const wide = width === 1440 ? [t("approvals.col.requester"), t("approvals.col.requestedAt")] : [];
  const headers = await openLongList(page, width, released);
  await expect(headers).toHaveText([
    ...select, t("approvals.col.status"), t("approvals.field.documentNo"), t("approvals.col.title"), t("approvals.col.source"),
    t("approvals.preview.route"), ...due, ...wide, t("home.worklist.col.action"),
  ]);
  if (released) await expect(headers.first().getByRole("checkbox", { name: t("approvals.select.all"), exact: true })).toBeVisible();
});

test("the same press twice ticks a paper and lets it go, and no row moves", async ({ page }, info) => {
  const many = Array.from({ length: 40 }, (_, n) => ({ ...item, id: `approval-${n}`, title: `Paper ${n + 1}`, document_no: `AP-2026-${n + 1}`, viewer: { kind: "org_change", id: `change-${n}` } }));
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["approvals-return-bulk-print"] } });
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({ json: { ...response(), items: many } }));
  await mockDocument(page, many[0]!);
  await page.goto("/approvals");
  const rows = page.locator("[data-id]"), box = (n: number) => page.getByRole("checkbox", { name: t("approvals.select.row", { title: `Paper ${n}` }), exact: true });
  const places = () => rows.evaluateAll(all => all.map(row => row.getBoundingClientRect().top));
  const approve = page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });
  await expect(rows).toHaveCount(40);
  for (const n of [3, 39]) {
    await rows.nth(n - 1).evaluate(row => row.scrollIntoView({ block: "center" }));
    const spot = (await page.locator("label", { has: box(n) }).boundingBox())!, before = await places();
    const press = () => page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2);
    await press();
    await expect(box(n)).toBeChecked();
    // The bar is there to press, clear of whatever else lies at the edge of the screen.
    await approve.click({ trial: true });
    expect(await places()).toEqual(before);
    await page.screenshot({ path: info.outputPath(`approvals-ticked-${n}.png`) });
    await press();
    await expect(box(n)).not.toBeChecked();
    await expect(page.getByRole("checkbox", { checked: true })).toHaveCount(0);
    expect(await places()).toEqual(before);
  }
});

test("approval rows keep absent document numbers and routes unknown", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const mock = await mockScreen(page, screens[0], "empty");
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({ status: 200,
    json: { ...response(), items: [{ ...item, document_no: null, route: [], requester: null }] },
  }));
  // Console also reads the first document while the list is open.
  await mockDocument(page, { ...item, document_no: null, route: [], requester: null });
  await page.goto("/approvals");
  const row = page.getByRole("row", { name: /영업 조직 개편안/ });
  await expect(row.getByRole("gridcell", { name: "—", exact: true })).toHaveCount(3);
  await expect(row.getByRole("list")).toHaveCount(0);
  await expect(decisionButtons(page)).toHaveCount(0);
  expect(mock.unexpected).toEqual([]);
});

test("a completed route does not invent a current signer", async ({ page }) => {
  await mockScreen(page, screens[0], "empty");
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({ json: {
    ...response(), items: [{ ...item, box: "completed", status: { key: "APPLIED" }, route: item.route.map(step => ({ ...step, state: "done" })) }],
  } }));
  await mockDocument(page, { ...item, box: "completed", status: { key: "APPLIED" }, route: item.route.map(step => ({ ...step, state: "done" })) });
  await page.goto("/approvals?box=completed");
  const row = page.getByRole("row", { name: /영업 조직 개편안/ });
  await expect(row.getByRole("gridcell", { name: "—", exact: true })).toHaveCount(0);
  await expect(row.locator('[aria-current="step"]')).toHaveCount(0);
  await row.click();
  await expect(column(page).getByRole("list", { name: "결재선", exact: true }).getByRole("listitem")).toHaveCount(item.route.length);
  await expect(column(page).locator('[aria-current="step"]')).toHaveCount(0);
});

test("an unavailable approvals module hides the rail entry and refuses a direct URL", async ({ page }) => {
  const mock = await mockScreen(page, screens[0], "empty", "not-ready");
  const queries = await mockApprovals(page);
  await page.goto("/approvals");
  await expect(page.getByRole("navigation", { name: t("shell.nav") }).getByRole("link", { name: new RegExp(`^${t("approvals.title")}`) })).toHaveCount(0);
  await expect(page.getByRole("heading", { level: 1, name: t("approvals.title"), exact: true })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
  await expect(page.getByText("module_disabled", { exact: true })).toBeHidden();
  await page.getByText(t("common.denied.why"), { exact: true }).click();
  await expect(page.getByText("module_disabled", { exact: true })).toBeVisible();
  expect(queries).toEqual([]);
  expect(mock.unexpected).toEqual([]);
});

for (const state of ["failed", "refused"] as const) {
  test(`approval inbox keeps safe chrome when its read is ${state}`, async ({ page }) => {
    const mock = await mockScreen(page, screens[0], "empty");
    await mockApprovals(page, state);
    await page.goto("/approvals");
    await expect(page.getByRole("heading", { level: 1, name: t("approvals.title"), exact: true })).toBeVisible();
    await expect(page.getByRole("navigation", { name: t("approvals.tabs"), exact: true })).toBeVisible();
    if (state === "failed") await expect(page.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({ timeout: 20_000 });
    else await expect(page.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
    await expect(page.locator("[data-id]")).toHaveCount(0);
    expect(mock.unexpected).toEqual([]);
  });
}
