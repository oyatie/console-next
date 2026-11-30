// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { atPhoneWidth, expectAccessible, fits } from "./a11y";
import { startOperations, tenantInSetup } from "./setup-flows";
import { worklist } from "./helpers/worklist";

test.beforeAll(() => loadCatalog("ko"));

test("Inbox ranks deadline rows before undated work and explains a failed read", { tag: "@hr" }, async ({ browser }, info) => {
  const { admin } = await tenantInSetup(browser, "homebuckets", "업무함기한상사");
  await startOperations(admin);
  type Item = components["schemas"]["ActionInboxItem"];
  const item = (id: string, extra: Partial<Item> = {}): Item => ({
    id, kind: "register_review", title: id, ref: "", lane: "turn", urg: "wait", dueTone: "neutral",
    days_remaining: null, done: false, links: [], ...extra,
  });
  const items = [
    item("첫 신고", { kind: "insurance_filing", fold_key: "insurance:person:case", links: [{ kind: "statutory", id: "event" }], context: { insurance: { insurer: "EI", kind: "ACQUIRE", effective_date: "2026-10-26" } } }),
    item("둘째 신고", { kind: "insurance_filing", fold_key: "insurance:person:case", links: [{ kind: "statutory", id: "event" }], context: { insurance: { insurer: "NPS", kind: "ACQUIRE", effective_date: "2026-10-26" } } }),
    ...Array.from({ length: 16 }, (_, i) => item(`명부 확인 ${i + 1}`)),
    item("이후 업무", { due: "2026-11-03T00:00:00Z", days_remaining: 8 }),
    item("이번 주 업무", { due: "2026-10-29T00:00:00Z", days_remaining: 3, dueTone: "warn" }),
    item("오늘 퇴직", { kind: "hr_exit_confirm", due: "2026-10-26T00:00:00Z", days_remaining: 0, dueTone: "danger", links: [{ kind: "exit_case", id: "exit" }] }),
    item("지난 기한 업무", { due: "2026-10-25T00:00:00Z", days_remaining: -1, dueTone: "danger" }),
  ];
  // The 확인 필요 segments carry the server's counts for these items.
  const attention = { all: items.length, approvals: 0, today: 1, overdue: 1 };
  await admin.route(/\/api\/v1\/me\/action-inbox(\?|$)/, async route => {
    const response = await route.fetch();
    expect(response.status()).toBe(200);
    const body = await response.json() as components["schemas"]["ActionInboxResponse"];
    await route.fulfill({ response, json: {
      ...body, items, setup: undefined, has_work: true, next_cursor: null, total: items.length, total_is_exact: true,
      counts: { turn: { total: items.length, total_is_exact: true } },
      attention_filters: Object.entries(attention).map(([key, total]) => ({ key, total, total_is_exact: true })),
    } });
  });
  await admin.setViewportSize({ width: 1440, height: 900 });
  await admin.goto("/");
  const { main: queue, rows } = worklist(admin);
  // One table holds the work under the segments: the dated rows by deadline, then the undated ones.
  await expect(queue.getByRole("grid")).toHaveCount(1);
  const segments = queue.getByRole("group", { name: t("home.attention.label"), exact: true });
  for (const [key, total] of Object.entries(attention))
    await expect(segments.getByRole("button", { name: `${t(`home.attention.${key as keyof typeof attention}`)} ${total}`, exact: true })).toBeVisible();
  const dated = [
    ["지난 기한 업무", t("uiDeadlineChip.over", { days: 1 })],
    ["오늘 퇴직", t("uiWorklist.today")],
    ["이번 주 업무", t("uiDeadlineChip.left", { days: 3 })],
    ["이후 업무", t("uiDeadlineChip.left", { days: 8 })],
  ];
  for (const [index, [title, remaining]] of dated.entries()) {
    await expect(rows.nth(index)).toContainText(title!);
    await expect(rows.nth(index).getByRole("gridcell").nth(1)).toHaveText(remaining!);
  }
  await expect(rows.nth(dated.length).getByRole("gridcell").nth(1)).toHaveText(t("uiWorklist.undated"));
  await expect(rows.locator(".btn--primary")).toHaveCount(0);
  const fold = rows.getByRole("button", { name: new RegExp(`^${t("home.part.insurance")}`) });
  await expect(fold).toHaveAccessibleName(t("home.inbox.foldCount", { kind: t("home.part.insurance"), count: 2 }));
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  const folded = await rows.count();
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await expect(rows).toHaveCount(folded + 1);
  await fold.click();
  await expect(rows).toHaveCount(folded);
  await admin.locator("main").evaluate(el => { el.scrollTop = 0; });
  const walk = async (width: number) => {
    await expect(rows.nth(dated.length - 1)).toBeInViewport();
    await expect(rows.filter({ hasText: "오늘 퇴직" })).toHaveCount(1);
    // A row offers its one action in place; the fold is the only button among the rows.
    await expect(rows.getByRole("button")).toHaveCount(1);
    await expectAccessible(admin, `Home deadline order at ${width}px`);
    for (const theme of ["light", "dark"]) {
      await admin.locator("html").evaluate((el, value) => el.dataset.theme = value, theme);
      expect(await rows.evaluateAll(elements => elements.flatMap(row => {
        const box = row.getBoundingClientRect();
        return [...row.querySelectorAll('[role="gridcell"], td')].filter(cell => cell.closest("[data-id]") === row && getComputedStyle(cell).display !== "none").flatMap(cell => {
          const b = cell.getBoundingClientRect();
          return b.width && (b.left < box.left - 1 || b.right > box.right + 1 || b.top < box.top - 1 || b.bottom > box.bottom + 1)
            ? [{ row: row.getAttribute("data-id"), cell: cell.textContent }] : [];
        });
      }))).toEqual([]);
      await admin.screenshot({ path: info.outputPath(`inbox-${width}-${theme}.png`), fullPage: true });
    }
  };
  await walk(1440);
  await atPhoneWidth(admin, async () => {
    await fits(admin, "업무함 기한 그룹");
    await walk(390);
    await expect(rows.filter({ hasText: "오늘 퇴직" }).getByRole("link", { name: t("home.inbox.open"), exact: true })).toBeVisible();
  });
  await admin.unroute(/\/api\/v1\/me\/action-inbox(\?|$)/);
  await admin.route(/\/api\/v1\/me\/action-inbox(\?|$)/, route => route.fulfill({
    status: 500, contentType: "application/json", json: { error: { code: "internal", message: "unavailable" } },
  }));
  await admin.reload();
  await expect(queue.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({ timeout: 30_000 });
  const walkFailure = async (width: number) => {
    await fits(admin, "업무함 불러오기 실패");
    await expectAccessible(admin, `Home load-failed at ${width}px`);
    for (const theme of ["light", "dark"]) {
      await admin.locator("html").evaluate((el, value) => el.dataset.theme = value, theme);
      await admin.screenshot({ path: info.outputPath(`inbox-load-failed-${width}-${theme}.png`), fullPage: true });
    }
  };
  await walkFailure(1440);
  await atPhoneWidth(admin, () => walkFailure(390));
});
