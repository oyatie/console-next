import { expect, test, type Locator, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dateBox, fillDate } from "./sheet";
import { atPhoneWidth, expectAccessible, fits } from "./a11y";
import { clickCounter } from "./clicks";
import { go, kstDate } from "./flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "./setup-flows";
import { box } from "./structure-flows";

// The org paste and the org history from an empty tenant, through the UI only: a list under a legal entity makes a new
// workplace (its statutory questions answered, nothing preselected) and departments at any depth; a clash is renamed in
// place; one undo undoes a whole commit; the history undoes the rest in order and says why a row cannot be undone.

const ENTITY = "새온바이오";
const LEGAL = `주식회사 ${ENTITY}`;
test.beforeAll(() => loadCatalog("ko"));
const radio = (scope: Locator, group: string, name: string) => scope.getByRole("radiogroup", { name: new RegExp(group) }).getByText(name, { exact: true });

async function typeAddress(scope: Locator, c: ReturnType<typeof clickCounter>) {
  const g = scope.getByRole("group", { name: "주소", exact: true });
  await c.click(scope.getByRole("button", { name: "주소를 직접 입력" }));
  await g.getByLabel("도로명주소").fill("충청북도 청주시 흥덕구 오송읍 오송생명로 200");
  await g.getByLabel("우편번호 (5자리)").fill("28160");
  await c.click(g.getByRole("button", { name: "이 주소로 저장" }));
}

const paste = (page: Page) => page.getByLabel("붙여넣은 내용");
const submit = (page: Page) => page.getByRole("button", { name: /개 추가$/ });
/** The receipt card (D18), not the polite announcement that repeats its first line. */
const receipt = (page: Page) => page.getByRole("status").filter({ hasText: "기록됨" });

test("paste a list under a 법인, undo it whole, and undo the rest from the history @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "paste", ENTITY, false, "오송 본사");
  const c = clickCounter();

  // Where to paste: nothing preselected; the 법인 makes the first level 사업장.
  await go(page, "/org/paste");
  await c.click(radio(page.getByRole("main"), "어디 아래에", LEGAL));
  await paste(page).fill("오송 본사\n\t품질팀\t잘못된칸");
  await expect(page.getByRole("alert")).toContainText("2행 · 부서에는 사업장 종류를 지정할 수 없습니다. 둘째 칸을 비우십시오.");
  await expect(page.getByText(/둘째 칸은 사업장 종류/)).toHaveCount(0);
  await expect(submit(page)).toBeDisabled();
  await paste(page).fill("오송 본사\n\t경영지원팀\n\t연구개발본부\n\t\t원료연구팀\n오송공장\t공장\n\t생산부\n\t\t원료생산1팀\n\t품질팀\n\t품질팀");
  await expect(page.getByText("알아낸 모양: 탭 들여쓰기 · 3단계 · 둘째 칸은 사업장 종류")).toBeVisible();
  const plan = page.getByRole("list", { name: "추가될 모습" });
  await expect(plan.getByRole("listitem").filter({ hasText: "오송 본사" })).toContainText("이미 있음 — 연결");
  await expect(plan.getByRole("listitem").filter({ hasText: "오송공장" })).toContainText("+ 신설 · 사업장");
  // The second 품질팀 under 오송공장 is a clash: nothing commits until it is renamed.
  await expect(page.getByRole("alert").filter({ hasText: "“품질팀” 이름이 두 번 있습니다" })).toBeVisible();
  await expect(submit(page)).toHaveAttribute("aria-disabled", "true");
  await page.getByLabel("9번째 줄 새 이름").fill("품질관리팀");
  await expect(page.getByRole("alert").filter({ hasText: "두 번 있습니다" })).toHaveCount(0);

  // The new 사업장 answers its questions; the commit waits for every one.
  const card = page.getByRole("region", { name: "새 사업장 · 오송공장" });
  await expect(card).toContainText("선택할 항목 4");
  await expectAccessible(page, "paste list (questions open)");
  await c.click(radio(card, "원천징수 신고", "본점에서 함께 신고"));
  await c.click(radio(card, "4대보험", "모두 성립 · 번호는 나중에"));
  await typeAddress(card, c);
  await fillDate(card, "2026-10-01", "개설일");
  await expect(card).toContainText("다 골랐습니다");
  await expect(page.getByText("사업장 1곳과 부서 7개를 추가합니다")).toBeVisible();
  await c.click(submit(page));
  await expect(receipt(page)).toContainText("사업장 1곳 · 부서 7개를 추가했습니다");
  // Spec §4 counts 5 with the paste itself; the address the server still requires adds 2 (직접 입력, 저장).
  expect(c.done("paste 1 사업장 + 7 부서")).toBeLessThanOrEqual(6);
  await expectAccessible(page, "paste receipt");

  // 15 부서 across the two 사업장 that now exist: both lines link, the commit is the only other click (spec §4: 2).
  await c.click(page.getByRole("button", { name: "다른 목록 붙여넣기" }));
  const depts = Array.from({ length: 7 }, (_, i) => `\t본사팀${i + 1}`).join("\n");
  const plant = Array.from({ length: 8 }, (_, i) => `\t공장팀${i + 1}`).join("\n");
  await paste(page).fill(`오송 본사\n${depts}\n오송공장\n${plant}`);
  await expect(submit(page)).toHaveText("부서 15개 추가");
  await c.click(submit(page));
  await expect(receipt(page)).toContainText("부서 15개를 추가했습니다");
  expect(c.done("paste 15 부서 across 2 사업장")).toBeLessThanOrEqual(2);
  // One 되돌리기 removes the whole commit.
  await page.getByRole("button", { name: "되돌리기" }).click();
  await expect(receipt(page)).toContainText("되돌렸습니다 · 이번에 추가한 것을 모두 삭제했습니다");
  // A 부서 under one the first list made: that list can no longer be undone before this one.
  await page.getByRole("button", { name: "다른 목록 붙여넣기" }).click();
  await paste(page).fill("오송 본사\n\t경영지원팀\n\t\t총무파트");
  await submit(page).click();
  await expect(receipt(page)).toContainText("부서 1개를 추가했습니다");

  // The history includes registrations and names the recorded action and actor.
  const historyRead = page.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/org-structure/batches" && r.request().method() === "GET");
  await page.getByRole("link", { name: "변경 이력" }).click();
  await expect(page.getByRole("heading", { name: "조직 구조", level: 1 })).toBeVisible();
  const table = page.getByRole("grid", { name: "변경 이력" });
  // A row is titled by what its batch did, and an undo by the batch it went back on.
  const row = (title: string | RegExp) => table.getByRole("row").filter({ has: page.getByText(title, { exact: true }) });
  const created = (count: number) => t("orgHistory.batch.org", { count, actions: t("enum.orgHistoryAction.org_unit.setup_create") });
  const undoOf = (what: string) => t("orgHistory.batch.undo", { what });
  const undone = row(new RegExp(`.${undoOf("")}$`));
  await expect(undone).toHaveCount(1);
  await expect(undone).toContainText(undoOf(created(15)));
  await expect(undone.getByRole("button")).toHaveCount(0);
  await expect(row(created(15))).toContainText("본사팀1");
  await expect(row(created(15))).toContainText(t("orgHistory.block.undone"));
  await expect(row(created(15)).getByRole("button")).toHaveCount(0);
  await expect(row("법인 등록")).toContainText(ENTITY);
  await expect(row("사업장 등록")).toContainText("오송 본사");
  const read = await historyRead;
  const history = await read.json() as { items: { id: string; units: unknown[]; undoable: boolean; actor_name?: string | null }[] };
  const actorName = history.items.find(r => r.actor_name)?.actor_name;
  expect(actorName).toBeTruthy();
  await expect(row(created(7))).toContainText(actorName!);
  await page.getByRole("button", { name: new RegExp(`^${t("orgHistory.filter.recorded")} `) }).first().click();
  await fillDate(page, kstDate(-1), "기록 시작일");
  await fillDate(page, kstDate(), "기록 종료일");
  await dateBox(page, "기록 종료일").press("Escape");
  await expect(dateBox(page, "기록 종료일")).toHaveCount(0);
  await page.getByRole("combobox", { name: "누가", exact: true }).selectOption({ label: actorName! });
  await expect(row("법인 등록")).toBeVisible();
  await page.getByRole("button", { name: "조건 초기화", exact: true }).click();
  await expectAccessible(page, "org history");
  await atPhoneWidth(page, async () => { await fits(page, "org history"); await expectAccessible(page, "org history phone"); });
  // Out of order the row says what has to go first and has no undo, and the server refuses one sent all the same.
  const first = row(created(7));
  await expect(first).toContainText(t("orgHistory.block.departments"));
  await expect(first.getByRole("button")).toHaveCount(0);
  const batch = history.items.find(r => r.units.length === 7)!;
  expect(batch.undoable).toBe(true);
  const refused = await page.request.post(`/api/v1/org-structure/batches/${batch.id}/undo`, { headers: { authorization: (await read.request().allHeaders()).authorization!, "Idempotency-Key": crypto.randomUUID() } });
  expect(refused.status()).toBe(409);
  expect(await refused.json()).toMatchObject({ error: { code: "undo_unit_in_use" } });
  // The pane names the batch that goes first, and undoes the one it shows; in order every undo lands.
  const pane = (title: string) => page.getByRole("complementary", { name: title, exact: true });
  const undo = (title: string) => pane(title).getByRole("button", { name: t("orgHistory.undoLabel", { target: title }), exact: true }).click();
  await first.click();
  await pane(created(7)).getByRole("button", { name: t("orgHistory.pane.first", { what: created(1) }), exact: true }).click();
  await expect(pane(created(1))).toContainText("총무파트");
  await undo(created(1));
  await expect(undone).toHaveCount(2);
  const plantBatch = t("orgHistory.batch.entity", { count: 1, actions: t("enum.orgHistoryAction.CREATE_WORKPLACE") });
  await first.getByRole("button").click();
  await undo(created(7));
  await expect(undone).toHaveCount(3);
  await expect(row(plantBatch)).toContainText("오송공장");
  await row(plantBatch).getByRole("button").click();
  await undo(plantBatch);
  await expect(undone).toHaveCount(4);
  // The setup helper's own 부서 is a change of this tenant too: undone, nothing undoable is left.
  await row(created(1)).filter({ hasText: SETUP_DEPARTMENT }).getByRole("button").click();
  await undo(created(1));
  await expect(undone).toHaveCount(5);
  await page.getByRole("checkbox", { name: "되돌릴 수 있는 것만" }).check();
  await expect(page.getByRole("status").filter({ hasText: "되돌릴 수 있는 것만 조건에 맞는 변경이 없습니다." })).toBeVisible();
  await page.getByRole("button", { name: "조건 초기화", exact: true }).click();
  await expect(row("법인 등록")).toBeVisible();
});

test("a list pasted away from the chart is drawn open on the chart's return, so each new department can be chosen @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "paste-open", ENTITY, false, "Osong HQ");
  await go(page, "/org");
  await expect(box(page, SETUP_DEPARTMENT)).toBeVisible();
  await go(page, "/org/paste");
  await radio(page.getByRole("main"), "^" + t("orgBulk.paste.pickRoot"), LEGAL).click();
  await paste(page).fill("Osong Plant\n\tProduction\n\t\tLine 1\n\t\tLine 2");
  await submit(page).click();
  await expect(receipt(page)).toBeVisible();
  await go(page, "/org");
  for (const name of ["Osong Plant", "Production", "Line 1", "Line 2"]) await expect(box(page, name)).toBeVisible();
});
