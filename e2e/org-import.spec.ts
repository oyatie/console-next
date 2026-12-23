import { loadCatalog, t } from "@console/i18n";
import ExcelJS from "exceljs";
import { fillDate } from "./sheet";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { expectAccessible } from "./a11y";
import { clickCounter } from "./clicks";
import { go, option } from "./flows";
import { openTenant } from "./helpers/tenant";
import { SETUP_DEPARTMENT, tenantInSetup } from "./setup-flows";

// The org sheet import from an empty tenant, through the UI only: an .xlsx read in the browser, its columns mapped by
// header (a department code column kept as the code), the legal entity named exactly taken as the default answer and a
// new workplace under it defaulting to added, a workplace differing only in spacing picked by hand, a row with no
// workplace counted as an error, and the import applied without it — one undo for all of it, listed in the history.

const ENTITY = "새온정밀";
const LEGAL = `주식회사 ${ENTITY}`;
const PLANT = "평택공장";
const radio = (scope: Page | Locator, group: string, name: string) => scope.getByRole("radiogroup", { name: new RegExp(group) }).getByText(name, { exact: true });
const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** The values step's answer `name` for the file value `value`. */
const answer = (scope: Page | Locator, value: string, name: string) => radio(scope, `^${literal(t("orgBulk.import.pick.label", { value }))}`, name);

test.beforeAll(() => loadCatalog("ko"));

async function xlsx(rows: string[][]): Promise<Buffer> {
  const wb = new ExcelJS.Workbook();
  const ws = wb.addWorksheet("부서");
  for (const r of rows) ws.addRow(r);
  return Buffer.from(await wb.xlsx.writeBuffer());
}

const sheet = () =>
  xlsx([
    ["회사", "사업장", "본부", "팀", "부서코드", "비고"],
    [LEGAL, "서울 본사", "경영지원본부", "인사팀", "HQ-HR", ""],
    [ENTITY, "서울 본사", "경영지원본부", "재무팀", "HQ-FI", ""],
    [LEGAL, "서울본사", "영업본부", "해외영업팀", "", ""],
    [LEGAL, PLANT, "생산부", "생산1팀", "", "11월 개설"],
    [LEGAL, "", "", "총무팀", "", ""],
  ]);

test("import an org sheet: columns, exact-only values, preview with an error row, apply and undo @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "orgimport", ENTITY, false, "서울 본사");
  const c = clickCounter();
  await go(page, "/org/import");
  await expect(page.getByRole("heading", { name: "조직 시트 가져오기", level: 1 })).toBeVisible();
  const chooser = page.waitForEvent("filechooser");
  await c.click(page.getByRole("button", { name: "파일 선택" }));
  await (await chooser).setFiles({ name: "새온정밀_조직표.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await sheet() });

  // Columns: matched by header; the code column is kept as the 부서 코드 (r3 org-06: never 「저장할 곳이 없어」).
  await expect(page.getByText("새온정밀_조직표.xlsx · 시트 “부서” · 5행")).toBeVisible();
  await expect(page.getByLabel("부서코드 열")).toHaveValue("code");
  await expect(page.getByText(/저장할 곳이 없어/)).toHaveCount(0);
  await expect(page.getByText("빈 칸은 건너뛰어 왼쪽부터 “경영지원본부 › 인사팀”처럼 잇습니다")).toBeVisible();
  await expect(page.getByText("열 6개 중 5개를 가져옵니다 (부서 경로 열 2개는 경로 하나로).")).toBeVisible();
  await expectAccessible(page, "org import columns");
  await c.click(page.getByRole("button", { name: "다음: 값 연결" }));

  // Values: the legal entity named exactly is the default answer and a new workplace under it defaults to added, each
  // changed by picking another; nothing similar is guessed: a near miss is a pick with nothing preselected.
  const next = page.getByRole("button", { name: "다음: 미리보기" });
  await expect(next).toHaveAttribute("aria-disabled", "true");
  await expect(answer(page, LEGAL, LEGAL)).toBeChecked();
  // The legal name is answered; only the short spelling, which names no legal entity exactly, says so.
  await expect(page.getByText(t("orgBulk.import.problem.unknown.entity"))).toHaveCount(1);
  await expect(answer(page, PLANT, t("orgBulk.import.pick.create", { value: PLANT, entity: LEGAL }))).toBeChecked();
  await expect(page.getByText("이름이 같은 사업장이 없습니다 · 띄어쓰기만 다른 사업장이 있습니다: 서울 본사")).toBeVisible();
  await expectAccessible(page, "org import values");
  // The short spelling names no legal entity exactly, so it is asked, as the near miss is.
  await expect(page.getByText(t("orgBulk.import.valuesFoot", { count: 2 }))).toBeVisible();
  await c.click(answer(page, ENTITY, LEGAL));
  await c.click(radio(page, "^서울본사 · 어디에", "서울 본사로 연결"));
  await expect(page.getByText("모든 값을 맞췄습니다. 미리보기에서 추가될 모습을 확인합니다.")).toBeVisible();
  await c.click(next);

  // Preview: the row funnel, the new 사업장's questions first, the error row, and the tree.
  await expect(page.getByText("행 5 = 적용 4 + 오류 행 1")).toBeVisible();
  await expect(page.getByText("6행 · 사업장 칸이 비어 있습니다")).toBeVisible();
  const plan = page.getByRole("list", { name: "추가될 모습" });
  await expect(plan.getByRole("listitem").filter({ hasText: "서울 본사" })).toContainText("이미 있음 — 연결");
  await expect(plan.getByRole("listitem").filter({ hasText: "평택공장" })).toContainText("+ 신설 · 사업장");
  const apply = page.getByRole("button", { name: "오류 행 제외 후 적용 (4행)" });
  // In setup a new workplace's answers are optional: the apply is not held for them. Answered in full, it is created in
  // full.
  await expect(apply).not.toHaveAttribute("aria-disabled", "true");
  const card = page.getByRole("region", { name: `새 사업장 · 평택공장 · 주식회사 ${ENTITY}` });
  await c.click(radio(card, "원천징수 신고", "본점에서 함께 신고"));
  await c.click(radio(card, "4대보험", "본사(주된 사업장) 번호로 함께"));
  await c.click(radio(card, "번호를 함께 쓰는 주된 사업장", "서울 본사"));
  await c.click(card.getByRole("button", { name: "주소를 직접 입력" }));
  const addr = card.getByRole("group", { name: "주소", exact: true });
  await addr.getByLabel("도로명주소").fill("경기도 평택시 포승읍 평택항로 100");
  await addr.getByLabel("우편번호 (5자리)").fill("17962");
  await c.click(addr.getByRole("button", { name: "이 주소로 저장" }));
  await fillDate(card, "2026-11-01", "개설일");
  await expect(page.getByRole("button", { name: "8건 적용" })).toHaveAttribute("aria-disabled", "true");
  await expect(page.getByText("오류 1건을 수정하거나, 오류 행만 제외하고 적용할 수 있습니다.")).toBeVisible();
  await expectAccessible(page, "org import preview");
  await c.click(apply);
  const receipt = page.getByRole("status").filter({ hasText: "기록됨" });
  await expect(receipt).toContainText("가져왔습니다 · 사업장 1곳 · 부서 7개를 추가했습니다");
  c.done("org sheet import");

  // The history lists both receipts; one 되돌리기 on the receipt undoes the whole import.
  await receipt.getByRole("button", { name: "되돌리기" }).click();
  await expect(receipt).toContainText("되돌렸습니다");
  await receipt.getByRole("link", { name: "변경 이력" }).click();
  await loadCatalog("ko");
  // One line for each batch and one for its undo.
  const table = page.getByRole("grid", { name: t("orgHistory.title") });
  await expect(table.getByText(t("orgHistory.block.undone"), { exact: true })).toHaveCount(2);
  // Nothing of the import is left to take back; setup's own department still is.
  const undo = { name: t("orgHistory.undo") };
  await expect(table.getByRole("button", undo)).toHaveCount(1);
  await expect(table.getByRole("row", { name: new RegExp(SETUP_DEPARTMENT) }).getByRole("button", undo)).toHaveCount(1);
});

test("a legal entity added by its name alone takes the sheet's rows by that name, and its new workplace and departments are added @org", async ({ browser }) => {
  const DRAFT = "(주)새온가람";
  const admin = await openTenant(browser, "orgimport-draft", "Saeon Group");
  // Setup's quick sheet keeps a legal entity from its name alone: a draft with no business registration certificate.
  await go(admin, "/org/entities");
  await admin.getByRole("link", { name: t("entityQuick.title") }).click();
  const quick = admin.getByRole("dialog", { name: t("entityQuick.title") });
  await option(admin, t("entityCreate.kind.label"), t("enum.bizKind.CORPORATION")).click();
  await quick.getByLabel(t("entityCreate.field.corpName")).fill(DRAFT);
  await quick.getByRole("button", { name: t("entityQuick.create"), exact: true }).click();
  await expect(quick).toBeHidden();

  await go(admin, "/org/import");
  const chooser = admin.waitForEvent("filechooser");
  await admin.getByRole("button", { name: t("uiFileDrop.pick") }).click();
  const rows = [["company", "workplace", "department"], [DRAFT, "Daejeon Branch", "Sales 1"], [DRAFT, "Daejeon Branch", "Sales 2"]];
  await (await chooser).setFiles({ name: "draft-entity.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await xlsx(rows) });
  await admin.getByRole("button", { name: t("orgBulk.import.next.values") }).click();

  // Nothing to choose: the legal entity is the one of that name, and its new workplace is added under it.
  await expect(answer(admin, DRAFT, DRAFT)).toBeChecked();
  await expect(answer(admin, "Daejeon Branch", t("orgBulk.import.pick.create", { value: "Daejeon Branch", entity: DRAFT }))).toBeChecked();
  await expect(admin.getByText(t("orgBulk.import.valuesReady"))).toBeVisible();
  await expect(admin.getByText(t("orgBulk.import.problem.noEntity"))).toHaveCount(0);
  await admin.getByRole("button", { name: t("orgBulk.import.next.preview") }).click();
  await admin.getByRole("button", { name: t("orgBulk.import.apply", { count: 3 }) }).click();
  const receipt = admin.getByRole("status").filter({ hasText: t("uiReceipt.recorded") });
  await expect(receipt).toContainText(t("orgBulk.import.done", { sites: 1, depts: 2 }));
});
