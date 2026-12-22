import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { box } from "./structure-flows";
import { expectAccessible } from "./a11y";
import { apiAs } from "./chaos";
import { clickCounter } from "./clicks";
import { registerEmployee } from "./flows";
import { addDepts, openUnit, quickWorkplace, sheet } from "./helpers/structure";
import { tenantInSetup } from "./setup-flows";
test.beforeAll(() => loadCatalog("ko"));

const [QA, ASAN, TEAM, STAFF, HOME] = ["공정품질팀", "아산공장", "품질팀", "아산직원", "본점"];

// S6 department in setup (final spec S6, section 4): the panel derives its legal entity and workplace from where it sits; its
// end sheet (CRUD: delete if never used, else dissolve) asks about its sub-departments with nothing preselected; merge hides
// other legal entities and disables the unit's own subtree. In setup people never hold a removal: a department goes with its
// people kept at their workplace without one, and a workplace goes with its departments once its people are sent to another.
// Everything from an empty tenant.

test("부서: panel, delete with the sub-units raised, merge into another workplace, a staffed 부서 and 사업장 go in setup", { tag: "@org" }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "deptstruct", "부서구조");
  const read = apiAs(admin);
  await addDepts(admin, "본점", ["품질관리부", "설비보전팀"]);
  await addDepts(admin, "품질관리부", ["수입검사팀", "공정품질팀"]);
  // Registered while 본점 is the only 사업장 (the register form then needs no 사업장 pick).
  await registerEmployee(admin, { name: "공정직원", unit: "공정품질팀" });
  const inQa = personId(admin);
  await quickWorkplace(admin, /부서구조/, "아산공장", { road: "충청남도 아산시 탕정면 탕정로 212", zip: "31454" });
  await addDepts(admin, "아산공장", ["품질팀"]);
  const c = clickCounter();

  // 1. The panel: where it sits (derived), its sub-부서, and each action with what it does.
  const qa = await openUnit(admin, "품질관리부");
  await expect(qa.getByRole("definition").filter({ hasText: "본점 · 사업장 바로 아래" })).toBeVisible();
  await expect(qa.getByRole("definition").filter({ hasText: "(위치로 정해짐)" })).toBeVisible();
  await expect(qa.getByRole("region", { name: "하위 부서 2" })).toContainText("수입검사팀");
  // Someone sits under it (공정품질팀), so it is not deleted outright (CRUD: decided by use); the panel's verb says 폐지.
  await expect(qa.getByRole("button", { name: "폐지" })).not.toHaveAttribute("aria-describedby");
  await expectAccessible(admin, "department panel");

  // 2. Wait for the staffing check. In setup the people can stay at the workplace if the whole subtree goes.
  // No option is preselected. Raising the children removes only their parent.
  c.done("open");
  await c.click(qa.getByRole("button", { name: "폐지" }));
  const del = sheet(admin, "품질관리부 삭제 · 폐지");
  await expect(del).toContainText(t("crud.unit.unplaceText", { count: 1 }));
  await expect(del.getByRole("radio", { name: /^함께 삭제/ })).toBeEnabled();
  await expect(del.getByRole("radio", { checked: true })).toHaveCount(0);
  const confirm = del.getByRole("button", { name: "부서 1개 삭제" });
  await expect(confirm).toHaveAttribute("aria-disabled", "true");
  await expect(confirm).toHaveAccessibleDescription("하위 부서를 어떻게 할지 선택하면 삭제합니다");
  await expect(del.getByRole("radio", { name: `${t("orgUnit.delete.cascade")} ${t("crud.unit.unplaceText", { count: 1 })}` })).toBeEnabled();
  await expectAccessible(admin, "delete department (initial)");
  await c.click(del.getByRole("radio", { name: /^한 단계 위로 이동/ }).locator("xpath=ancestor::label[1]"));
  await expect(del).toContainText("품질관리부가 삭제되고, 공정품질팀·수입검사팀은 본점 바로 아래로 올라갑니다.");
  await expectAccessible(admin, "delete department (answered)");
  await c.click(confirm);
  await expect(del).toBeHidden();
  // The chart redraws without it before the next step aims at a box.
  await expect(box(admin, "품질관리부")).toHaveCount(0);
  expect(c.done("delete a department, sub-units raised")).toBeLessThanOrEqual(4);
  const raised = await openUnit(admin, "수입검사팀");
  await expect(raised.getByRole("definition").filter({ hasText: "본점 · 사업장 바로 아래" })).toBeVisible();

  // 3. Merge into a 부서 of another 사업장: exact totals and the after-tree with text tags.
  const eq = await openUnit(admin, "설비보전팀");
  await c.click(eq.getByRole("button", { name: "통합" }));
  const merge = sheet(admin, "설비보전팀 통합");
  const targets = merge.getByRole("treegrid", { name: "어느 부서로" });
  await expect(targets.getByRole("row", { selected: true })).toHaveCount(0);
  await expect(targets.getByRole("row", { name: /^설비보전팀 이 부서/ })).toHaveAttribute("aria-disabled", "true");
  await c.click(targets.getByRole("row", { name: /^품질팀/ }));
  await expect(merge.getByRole("figure", { name: "통합 후 아산공장" })).toContainText("통합됨 · +0명");
  await expectAccessible(admin, "merge department");
  await c.click(merge.getByRole("button", { name: "부서 통합 1개 적용" }));
  await expect(merge).toBeHidden();
  expect(c.done("merge a department")).toBeLessThanOrEqual(4);
  await expect(box(admin, "설비보전팀")).toHaveCount(0);

  // 4. A department with people: in setup it is ended with them; they keep their workplace and wait without a department.
  const pq = await openUnit(admin, QA);
  await pq.getByRole("button", { name: t("crud.way.dissolve") }).click();
  const del2 = sheet(admin, t("crud.unit.title", { name: QA }));
  await expect(del2).toContainText(t("crud.unit.unplaceText", { count: 1 }));
  await expectAccessible(admin, "end a staffed department (setup)");
  await del2.locator("#crud-unit-dissolve").click();
  await expect(del2).toBeHidden();
  await expect(box(admin, QA)).toHaveCount(0);
  const moved = await placement(read, inQa);
  expect(moved.org_unit_id).toBeNull();
  expect(moved.workplace_id).not.toBeNull();

  // 5. A workplace with a department and its person: the delete waits until it is said where they go, then takes the
  //    department with it. (Registered now: while QA was there the chart's find matched it first.)
  await registerEmployee(admin, { name: STAFF, unit: TEAM });
  const inAsan = personId(admin);
  const asan = await openUnit(admin, ASAN);
  await asan.locator("#act-wp-delete").click();
  const del3 = sheet(admin, t("orgStructure.wp.deleteTitle", { name: ASAN }));
  const remove = del3.getByRole("button", { name: t("composer.verb.remove"), exact: true });
  await expect(remove).toHaveAttribute("aria-disabled", "true");
  await expect(remove).toHaveAccessibleDescription(t("crud.removal.needed"));
  await del3.getByRole("radiogroup", { name: t("crud.removal.label", { count: 1 }) }).getByText(t("crud.removal.move"), { exact: true }).click();
  await del3.getByRole("button", { name: new RegExp(`${t("crud.removal.to")}$`) }).click();
  await admin.getByRole("option", { name: new RegExp(`^${HOME} · `) }).click();
  await expectAccessible(admin, "delete a staffed workplace (setup)");
  await remove.click();
  await expect(del3).toBeHidden();
  await expect(box(admin, ASAN)).toHaveCount(0);
  await expect(box(admin, TEAM)).toHaveCount(0);
  const sent = await placement(read, inAsan);
  expect(sent.org_unit_id).toBeNull();
  expect(sent.workplace_id).toBe(moved.workplace_id);
});

/** The person whose record is open (registration ends on it). */
const personId = (page: Page) => new URL(page.url()).pathname.match(/^\/people\/([0-9a-f-]{36})$/)![1]!;

/** Where a person is placed now: their department and workplace. */
const placement = async (read: ReturnType<typeof apiAs>, id: string) =>
  (await read<{ employee: { org_unit_id: string | null; workplace_id: string | null } }>(`/api/v1/employees/${id}`)).employee;
