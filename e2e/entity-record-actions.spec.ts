// SPDX-License-Identifier: LicenseRef-Proprietary
import ExcelJS from "exceljs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { LegalEntity } from "@console/api/pending";
import { go, kstDate, option } from "./flows";
import { tenantInSetup } from "./setup-flows";
import { apiAs } from "./chaos";
import { fillDate } from "./sheet";

test.beforeAll(() => loadCatalog("ko"));

async function readEntity(page: Page, id: string): Promise<LegalEntity> {
  const read = page.waitForResponse((r) => r.request().method() === "GET" && new URL(r.url()).pathname === `/api/v1/legal-entities/${id}`);
  await go(page, `/org/entities/${id}`);
  return (await read).json();
}

function entityHeaders() {
  const fields = ["name", "kind", "representatives", "op", "id", "workplaceName", "version"] as const;
  return fields.map((field) => t(`setup.entityBulk.field.${field}`));
}

async function load(page: Page, mode: "paste" | "import", rows: string[][]) {
  await go(page, "/org");
  await expect(page.getByRole("button", { name: t("setup.entityBulk.preview") })).toHaveCount(0);
  await go(page, `/org/entities?bulk=${mode}`);
  if (mode === "paste") {
    await page.getByRole("textbox", { name: t("setup.entityBulk.input") }).fill(rows.map((r) => r.join("\t")).join("\n"));
    await page.getByRole("button", { name: t("setup.entityBulk.columns"), exact: true }).click();
    const mapping = page.getByRole("group", { name: t("setup.entityBulk.columns"), exact: true });
    await expect(mapping.getByRole("combobox", { name: t("setup.entityBulk.field.name") })).toHaveValue("0");
    for (const field of ["op", "id", "legalEntityId", "workplaceName", "version"] as const) {
      await expect(mapping.getByRole("combobox", { name: t(`setup.entityBulk.field.${field}`) })).toHaveCount(0);
    }
  } else {
    const workbook = new ExcelJS.Workbook();
    const sheet = workbook.addWorksheet("Entities");
    rows.forEach((r) => sheet.addRow(r));
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: t("uiFileDrop.pick") }).click();
    await (await chooser).setFiles({ name: "entities.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: Buffer.from(await workbook.xlsx.writeBuffer()) });
  }
  await page.getByRole("button", { name: t("setup.entityBulk.review") }).click();
}

async function submitBatch(page: Page, action: "preview" | "undo" | number) {
  const undo = action === "undo";
  const name = typeof action === "number" ? t("setup.entityBulk.apply", { count: action })
    : undo ? t("orgBulk.undo") : t("setup.entityBulk.preview");
  const response = page.waitForResponse((r) => {
    const path = new URL(r.url()).pathname;
    return r.request().method() === "POST" && (undo
      ? /^\/api\/v1\/entity-setup\/batches\/[^/]+\/undo$/.test(path)
      : path === "/api/v1/entity-setup/batches");
  }, { timeout: 60_000 });
  await page.getByRole("button", { name, exact: true }).click();
  expect((await response).status()).toBe(200);
}

test("entity paste: only entity columns, incomplete row blocked, create, receipt and undo @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "recordpaste", "기록상사", false, "본사");
  const read = apiAs(page);
  const entities = () => read<{ items: LegalEntity[] }>("/api/v1/legal-entities");
  const headers = entityHeaders();
  await load(page, "paste", [headers, ["", "", "", "CREATE_WORKPLACE", "", "새 사업장", ""]]);
  const blocked = page.getByRole("button", { name: t("setup.entityBulk.preview") });
  await expect(blocked).toBeDisabled();
  // Playwright omits the text of an <output> when computing an accessible description.
  await expect(blocked).toHaveAttribute("aria-describedby", "entity-bulk-hold");
  await expect(page.locator("output#entity-bulk-hold")).toHaveText(t("setup.entityBulk.missing", { count: 3 }));
  const before = (await entities()).items.map((e) => e.id);
  await load(page, "paste", [headers.slice(0, 3), ["신설단체", "ID_NUMBER_ORG", "김대표"]]);
  await submitBatch(page, "preview");
  await submitBatch(page, 1);
  const receipt = page.getByRole("status").filter({ hasText: t("uiReceipt.recorded") });
  await expect(receipt).toContainText(t("setup.entityBulk.done", { count: 1 }));
  const added = (await entities()).items.filter((e) => !before.includes(e.id));
  expect(added.map((e) => e.current?.name)).toEqual(["신설단체"]);
  await submitBatch(page, "undo");
  await expect(receipt).toContainText(t("orgBulk.undone"));
  expect((await entities()).items.map((e) => e.id)).toEqual(before);
});

test("entity import: refusal, full-state revisions, create, receipt and undo @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "recordimport", "기록상사", false, "본사");
  const read = apiAs(page);
  await go(page, "/org");
  const id = (await read<{ items: LegalEntity[] }>("/api/v1/legal-entities")).items[0]!.id;
  const before = await readEntity(page, id);
  const workplace = before.workplaces[0]!;
  const headers = entityHeaders();
  const revised = ["주식회사 기록물산", "CORPORATION", "홍길동", "REVISE_ENTITY", id, "", ""];
  const rows = [headers, ["신설단체", "ID_NUMBER_ORG", "김대표", "CREATE_ENTITY", "", "", ""], revised,
    ["", "", "", "REVISE_WORKPLACE", workplace.id, "새 본사", ""]];
  await load(page, "import", [headers, ["", "", "", "CREATE_WORKPLACE", "", "새 사업장", ""]]);
  await expect(page.getByRole("link", { name: t("setup.entityBulk.workplaceFlow") })).toHaveAttribute("href", "/org/paste");
  await expect(page.getByRole("button", { name: t("setup.entityBulk.preview") })).toHaveAttribute("aria-disabled", "true");
  await load(page, "import", [headers, [...revised.slice(0, -1), "999"]]);
  await fillDate(page.getByRole("main"), kstDate(), t("workplaceRegChange.from"));
  await page.getByRole("textbox", { name: t("workplaceRegChange.reason") }).fill("Update office name");
  await submitBatch(page, "preview");
  await expect(page.getByRole("alert").filter({ hasText: "다른 사람이 먼저 변경" })).toBeVisible();
  await expect(page.getByRole("button", { name: /기록 .*건 반영/ })).toHaveCount(0);
  await load(page, "import", rows);
  const nameRow = page.locator("details").filter({ hasText: "4행" });
  await nameRow.locator("summary").click();
  await nameRow.getByRole("textbox", { name: t("setup.entityBulk.field.workplaceName") }).fill("수정 본사");
  await expect(nameRow.getByRole("textbox", { name: t("setup.entityBulk.field.workplaceName") })).toHaveValue("수정 본사");
  await fillDate(page.getByRole("main"), kstDate(), t("workplaceRegChange.from"));
  await page.getByRole("textbox", { name: t("workplaceRegChange.reason") }).fill("Update office name");
  await submitBatch(page, "preview");
  await expect(page.getByRole("button", { name: t("setup.entityBulk.apply", { count: 3 }) })).toBeVisible();
  await expect(nameRow).toContainText("본사 → 수정 본사");
  await submitBatch(page, 3);
  await expect(page.getByRole("status").filter({ hasText: t("uiReceipt.recorded") })).toContainText(t("setup.entityBulk.done", { count: 3 }));
  const observer = await page.context().newPage();
  const applied = await readEntity(observer, id);
  const changedWorkplace = applied.workplaces.find((w) => w.id === workplace.id)!;
  expect(changedWorkplace.current?.name).toBe("수정 본사");
  expect(changedWorkplace.current?.opened_on).toBe(workplace.current?.opened_on);
  expect(changedWorkplace.registration_id).toBe(workplace.registration_id);
  expect(changedWorkplace.sub_serial).toBe(workplace.sub_serial);
  expect(applied.current?.representatives).toEqual(before.current?.representatives);
  expect(applied.current?.incorporated_on).toEqual(before.current?.incorporated_on);
  await observer.close();
  await submitBatch(page, "undo");
  await expect(page.getByRole("status").filter({ hasText: t("uiReceipt.recorded") })).toContainText(t("orgBulk.undone"));
  const after = await readEntity(page, id);
  expect(after.current?.capital_won).toEqual(before.current?.capital_won);
  expect(after.current?.representatives).toEqual(before.current?.representatives);
  expect(after.workplaces.find((w) => w.id === workplace.id)?.current?.name).toEqual(workplace.current?.name);
});

test("registration change: unchanged hold, unlink through the dated sheet @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "regchange", "등록상사", false, "본사");
  const read = apiAs(page);
  await go(page, "/org");
  const id = (await read<{ items: LegalEntity[] }>("/api/v1/legal-entities")).items[0]!.id;
  const before = await readEntity(page, id);
  const workplace = before.workplaces[0]!;
  await go(page, `/org/entities/${id}?wp=${workplace.id}`);
  const registrationAction = t("uiRecordActions.of", { field: t("workplace.field.regMode"), verb: t("uiRecordActions.edit") });
  await page.getByRole("button", { name: registrationAction, exact: true }).click();
  const sheet = page.getByRole("dialog", { name: t("workplaceRegChange.title", { name: "본사" }) });
  await expect(sheet.getByRole("button", { name: t("workplaceRegChange.save"), exact: true })).toHaveAttribute("aria-disabled", "true");
  await option(page, t("workplaceRegChange.target"), t("workplaceRegChange.none")).click();
  await sheet.getByRole("textbox", { name: t("workplaceRegChange.reason") }).fill("연결 해제");
  const other = await page.context().newPage();
  await go(other, `/org/entities/${id}?wp=${workplace.id}`);
  await other.getByRole("button", { name: registrationAction, exact: true }).click();
  const otherSheet = other.getByRole("dialog", { name: t("workplaceRegChange.title", { name: "본사" }) });
  await option(other, t("workplaceRegChange.target"), t("workplaceRegChange.none")).click();
  await otherSheet.getByRole("textbox", { name: t("workplaceRegChange.reason") }).fill("연결 해제");
  const waitForChange = (tab: Page) => tab.waitForResponse((response) =>
    response.request().method() === "POST" && new URL(response.url()).pathname === `/api/v1/workplaces/${workplace.id}/registration-changes`,
  { timeout: 60_000 });
  const applied = waitForChange(other);
  await otherSheet.getByRole("button", { name: t("workplaceRegChange.save"), exact: true }).click();
  expect((await applied).status()).toBe(200);
  await expect(otherSheet).toBeHidden({ timeout: 30_000 });
  const conflict = waitForChange(page);
  await sheet.getByRole("button", { name: t("workplaceRegChange.save"), exact: true }).click();
  expect((await conflict).status()).toBe(422);
  await expect(sheet.getByRole("alert")).toContainText(t("entity.refusal.registration_unchanged"));
  await other.close();
  const after = await readEntity(page, id);
  expect(after.workplaces.find((w) => w.id === workplace.id)?.registration_id).toBeNull();
});
