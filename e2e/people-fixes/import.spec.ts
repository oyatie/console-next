import { expect, test } from "@playwright/test";
import { t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { apiOf, bearerOf } from "../helpers/api";
import { confirmImportColumns, chooseWorkbook } from "../helpers/import";
import { workbook, withRrn } from "../helpers/import-layouts";
import { peopleWorld } from "../helpers/people-fixes";

async function previewAndApply(page: import("@playwright/test").Page, lines: string[][], count: string) {
  await chooseWorkbook(page, "고용정보.xlsx", await workbook([{ name: "재직자", lines: withRrn(lines) }]));
  await page.getByRole("button", { name: "명부 미리보기" }).click();
  await confirmImportColumns(page);
  await page.getByRole("button", { name: "모의 반영 실행" }).click();
  await page.getByRole("button", { name: count, exact: true }).click();
  await expect(page.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
}

test("solo: a migrated worker without employment gets it on their card or by a second import, and stays the same person", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await peopleWorld(browser, "peopleimport");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await previewAndApply(admin, [["사번", "성명", "입사일"], ["PM-0001", "이관인", "2024-01-02"], ["PM-0002", "재이관인", "2024-01-03"]], "명부 반영: 신규 2명 · 갱신 0명");
  const rows = async (number: string) => ((await (await api(`/employees?employee_number=${number}`)).json()) as { items: { id: string; person_id: string | null }[] }).items.map((r) => ({ id: r.id, person_id: r.person_id }));
  const employment = async (id: string) => ((await (await api(`/employees/${id}`)).json()) as { employment: { employment_type: string } | null }).employment;
  const job = admin.getByRole("region", { name: t("empCard.sec.job"), exact: true });
  const missing = job.getByText(t("empCard.type.missing"), { exact: true });
  const onFile = async (number: string) => {
    const found = await rows(number);
    expect(found).toHaveLength(1);
    expect(found[0]!.person_id).toBeTruthy();
    expect(await employment(found[0]!.id)).toBeNull();
    await go(admin, `/people/${found[0]!.id}`);
    await expect(missing).toBeVisible();
    return found[0]!;
  };
  const recorded = async (number: string, before: { id: string; person_id: string | null }) => {
    expect(await rows(number)).toEqual([before]);
    expect((await employment(before.id))?.employment_type).toBe("REGULAR");
    await expect(job.locator("#f-employment_type").getByText("정규직", { exact: true })).toBeVisible();
    await expect(missing).toHaveCount(0);
  };

  // The card records the first type itself: no reason, no second person and no trip back to the import.
  const first = await onFile("PM-0001");
  await expectAccessible(admin, "people: a missing employment type on the card");
  await job.getByRole("button", { name: "고용형태 수정", exact: true }).click();
  const sheet = admin.getByRole("dialog", { name: t("empFix.title.first", { field: "고용형태" }) });
  await sheet.getByText("정규직", { exact: true }).click();
  await expectAccessible(admin, "people: a first employment type is recorded on the card");
  await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "record", count: 1 }), exact: true }).click();
  await expect(sheet).toBeHidden();
  await recorded("PM-0001", first);

  // A second import that names the type still fills it in.
  const second = await onFile("PM-0002");
  await go(admin, "/people/import");
  await previewAndApply(admin, [["사번", "성명", "입사일", "고용형태"], ["PM-0002", "재이관인", "2024-01-03", "정규직"]], "명부 반영: 신규 0명 · 갱신 1명");
  await go(admin, `/people/${second.id}`);
  await recorded("PM-0002", second);
});
