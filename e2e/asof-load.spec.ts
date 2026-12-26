import { expect, test, type Locator } from "@playwright/test";
import { t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { go, kstDate, shownDate } from "./flows";
import { confirmImportColumns, chooseWorkbook, payPeriod } from "./helpers/import";
import { many, plain, workbook } from "./helpers/import-layouts";
import { addDepts, openUnit, sheet } from "./helpers/structure";
import { openTenant } from "./helpers/tenant";
import { setupCompany, startOperations } from "./setup-flows";
import { inlineUnitDetails, box, findBox, leaveScreen } from "./structure-flows";
import { openAsOf } from "./dates";

// The 2,000-person fixture enters through the normal workbook UI, with one ops account and no API writes.
test("dated chart and comparison retain 2,000 imported people through a projected rename", {
  tag: ["@org", "@first-run", "@regression"],
}, async ({ browser }) => {
  test.setTimeout(300_000);
  const admin = await openTenant(browser, "asof-load", "시점대량");
  await setupCompany(admin, "시점대량", "본사");
  await addDepts(admin, "본사", ["대량팀"]);
  const rows = many("AS", 2000, ["대량팀"]);
  // Each UI batch must settle before the next workbook; chart load is proved after all 2,000 rows exist.
  for (let batch = 0; batch < 10; batch += 1) {
    if (batch === 0) await go(admin, "/people/import");
    else await admin.getByRole("link", { name: "다른 명부 가져오기", exact: true }).click();
    await chooseWorkbook(admin, `시점명부_${batch + 1}.xlsx`, await workbook([plain("시점대량", rows.slice(batch * 200, (batch + 1) * 200))]));
    await payPeriod(admin);
    await admin.getByRole("button", { name: "명부 미리보기" }).click();
    await confirmImportColumns(admin);
    await admin.getByRole("button", { name: "모의 반영 실행" }).click();
    const applied = admin.waitForResponse((r) => r.request().method() === "POST"
      && /\/api\/v1\/employees\/import\/[^/]+\/apply$/.test(new URL(r.url()).pathname));
    await admin.getByRole("button", { name: "명부 반영: 신규 200명 · 갱신 0명" }).click();
    const response = await applied;
    if (response.status() === 202) {
      expect(await response.json()).toMatchObject({ run_id: new URL(response.url()).pathname.split("/").at(-2), state: expect.stringMatching(/^(queued|applying|settling|done)$/) });
    } else {
      expect(response.status()).toBe(200);
      expect(await response.json()).toMatchObject({ inserted: 200, updated: 0 });
    }
    await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
    await expect(admin.getByText("신규 200명 · 갱신 0명 · 건너뜀 0명")).toBeVisible();
  }
  await startOperations(admin);
  await go(admin, "/org");
  await findBox(admin, "대량팀");
  await expect(box(admin, "대량팀")).toHaveAttribute("aria-label", /2,?000명/);
  const due = kstDate(3);
  const team = await openUnit(admin, "대량팀");
  await team.getByRole("button", { name: "부서 이름 수정", exact: true }).click();
  await team.getByRole("textbox", { name: /^대량팀의 새 이름/ }).fill("대량미래팀");
  await inlineUnitDetails(admin, team, due);
  const submitted = admin.waitForResponse((r) => r.request().method() === "POST"
    && /^\/api\/v1\/org-changes\/[^/]+\/submit$/.test(new URL(r.url()).pathname));
  await team.getByRole("button", { name: "이름 변경", exact: true }).click();
  expect((await submitted).status(), "scheduled rename refused").toBe(200);
  await expect(team.getByRole("textbox", { name: /^대량팀의 새 이름/ })).toBeHidden({ timeout: 30_000 });
  const control = admin.getByRole("region", { name: "기준일", exact: true });
  const picker = await openAsOf(admin);
  await expect(picker.getByRole("group", { name: "변경일" }).locator(`[data-change-date="${due}"]`)).toBeVisible();
  await picker.getByRole("button", { name: "다음 변경일" }).focus();
  await admin.keyboard.press("Enter");
  await expect(control.getByRole("button", { name: /^기준일 · / })).toContainText(shownDate(due));
  await findBox(admin, "대량미래팀");
  await expect(box(admin, "대량미래팀")).toHaveAttribute("aria-label", /2,?000명/);
  await expect(box(admin, "대량미래팀")).toHaveAttribute("data-scheduled", "true");
  const compare = admin.getByRole("region", { name: "기준일 비교", exact: true });
  // Hold the dated read: its records must not steal chart height or wrap the scheduled-change link on arrival.
  // The comparisons asked while the dates are typed get no answer: one that landed in time stays drawn through the wait.
  const compared = (url: URL) => url.pathname === "/api/v1/org-structure/diff";
  const target = (url: URL) => compared(url) && url.searchParams.get("a") === kstDate() && url.searchParams.get("b") === due;
  let release!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; });
  await admin.route(compared, async (route) => {
    if (!target(new URL(route.request().url()))) return;
    await held;
    await route.continue();
  });
  await compare.getByRole("button", { name: "기준일 비교", exact: true }).click();
  await compare.getByLabel(/^날짜 A/).fill(kstDate());
  await compare.getByLabel(/^날짜 A/).blur();
  const requested = admin.waitForRequest((request) => target(new URL(request.url())));
  const rect = (node: Locator) => node.evaluate((el) => {
    const { x, y, width, height } = el.getBoundingClientRect();
    return { x, y, width, height };
  });
  const scheduled = admin.locator("#org-scheduled");
  try {
    await compare.getByLabel(/^날짜 B/).fill(due);
    await compare.getByLabel(/^날짜 B/).blur();
    await requested;
    await expect(admin.getByRole("tree", { name: /조직도$/ })).toHaveCount(0);
    // The wait holds the chart's place, the selected inspector beside it included.
    const loading = await Promise.all([rect(admin.locator('[data-read-layout="grid"]')), rect(scheduled)]);
    release();
    await findBox(admin, "대량미래팀");
    // The chart and its inspector land in that place, and the period's records follow it rather than taking its height.
    const stage = admin.locator("[data-pane-grid]").filter({ has: admin.getByRole("region", { name: "조직도", exact: true }) });
    await expect.poll(() => Promise.all([rect(stage), rect(scheduled)])).toEqual(loading);
    const results = admin.getByRole("region", { name: t("asof.changes"), exact: true });
    const [chart, records] = await Promise.all([rect(stage), rect(results)]);
    expect(records.y).toBeGreaterThanOrEqual(chart.y + chart.height);
    // A person reaches them by scrolling on: no frame around the chart clips them.
    await results.scrollIntoViewIfNeeded();
    await expect(results).toBeInViewport();
  } finally {
    release();
    await admin.unroute(compared);
  }
  await expect(box(admin, "대량미래팀")).toHaveAttribute("data-diff", /\brenamed\b/);
  await expect(box(admin, "대량미래팀")).toHaveAttribute("aria-label", /2,?000명/);
  await leaveScreen(admin);
  await expectAccessible(admin, "as-of: 2,000-person projected comparison, light and dark");
});
