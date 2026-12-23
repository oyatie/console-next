import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { go, kstDate, option } from "./flows";
import { hire } from "./helpers/close";
import { addDepts } from "./helpers/structure";
import { sheet } from "./sheet";
import { startOperations, tenantInSetup } from "./setup-flows";
import { leaveScreen } from "./structure-flows";

// UX-R2 ENDS (company-18, company-52): closing a 법인 that still employs people. The copy names no 전적 (it does not
// exist); the remedy opens this 법인's own people's exits right in the sheet (one last working day, 폐업 · 도산) instead
// of the unfiltered roster; and every exit still open is listed with its 금품청산 deadline, linked.
// regression: on the parent the remedy was a bare link to /people and the copy sent people to 전적.

test.beforeAll(() => loadCatalog("ko"));

test("regression: a staffed 법인's close opens its people's exits in place and lists the open ones (company-18, company-52)", { tag: ["@regression", "@org"] }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "entclose", "종료회사", false, "본사");
  await addDepts(admin, "본사", ["인사팀"]);
  await hire(admin, "최직원", "인사팀", "본사");
  await startOperations(admin);
  await leaveScreen(admin);

  await go(admin, "/org/entities");
  await admin.getByRole("row", { name: /종료회사/ }).click();
  await admin.getByRole("button", { name: "법인 종료 계획 보기" }).click();
  const s = sheet(admin, "법인 종료");
  await expect(s).toContainText("재직자 1명");
  await expect(s).not.toContainText("전적");
  await s.getByRole("button", { name: "재직자 퇴직 처리" }).click();
  const open = s.getByRole("button", { name: "재직자 1명 퇴직 처리 열기" });
  await expect(open).toHaveAccessibleDescription("마지막 근무일과 퇴직 사유를 선택하면 열 수 있습니다.");
  await s.getByRole("textbox", { name: /^마지막 근무일/ }).fill(kstDate());
  await option(admin, "퇴직 사유", "폐업").click();
  await expectAccessible(admin, "entity close: people's exits in place");
  let submits = 0;
  admin.on("request", (r) => { if (r.method() === "POST" && new URL(r.url()).pathname === "/api/v1/hr/exit-cases/bulk") submits++; });
  await open.click();
  // One job for everyone at the entity: its line follows it to its counts.
  await expect(s.getByRole("status").filter({ hasText: t("crud.bulkExit.done", { ok: 1, refused: 0 }) })).toBeVisible({ timeout: 60_000 });
  // The exit now in flight is listed with its 금품청산 deadline, linked to the case. Only the first press's
  // re-read draws it, so once it shows that re-read has landed and the one awaited below can only be the second's.
  await expect(s.getByRole("link", { name: /^최직원 · 퇴직일 .+ · 금품청산 .+까지$/ })).toBeVisible();
  // Pressed again, the close follows the job it sent: nobody is reported twice. The press's command re-reads the close
  // only after its send would have gone, so once that re-read is on its way a second report would already be counted.
  await expect(open).toBeEnabled();
  const reread = admin.waitForRequest((r) => r.method() === "GET" && /\/end-options$/.test(new URL(r.url()).pathname));
  await open.click();
  await reread;
  expect(submits).toBe(1);
  await expect(s.getByRole("status").filter({ hasText: t("crud.bulkExit.done", { ok: 1, refused: 0 }) })).toBeVisible();
  const shots = process.env.ENDS_SHOTS;
  if (shots) await admin.screenshot({ path: `${shots}/after-08-entity-close.png`, fullPage: true });
});
