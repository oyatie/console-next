import { shell } from "./shell";
import { expect, test, type Page, type Response } from "@playwright/test";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { fmtDateTime } from "@console/i18n/format";
import { expectAccessible } from "./a11y";
import { chooseRadio, firstSignIn, go, kstDate, routeReady, stepUp, takeCode, gotoAndWait } from "./flows";
import { firstWorkplace, registerAt } from "./helpers/entity";
import { apiOf, bearerOf } from "./helpers/api";
import { todayKst } from "../apps/web/src/lib/pure/today";
import { openTenant } from "./helpers/tenant";
import { registerEntity, SECOND, setupRail, startOperations, tenantInSetup } from "./setup-flows";
import { activatePendingGrants } from "./second-person-fixture";
import { addDepartments } from "./structure-flows";
import { shot } from "./parity/shot";
import { hrItem, hrMenu, openHistory } from "./record";
import { fillRegister, pressRegister, registerSheet } from "./helpers/register";

// PARITY_OUT=<dir> also writes the after-frames of the re-walk (light and dark); the normal run writes nothing.
const snap = async (page: Page, name: string) => {
  if (!process.env.PARITY_OUT) return;
  await shot(page, name);
  await shot(page, name, { dark: true });
};

// AX-5 (UX-R3 SCOPE). regression r3:governance-01, people-self-01, worst-case-08 — three rounds, one root: an HR worker
// granted 인사 실무 over ONE 법인 (no 전체 grant beside it) saw a handful of people, got 403 on the history, no 인사 조치
// and 「인사팀에 변경 요청」. Here the grant's scope is all that decides: inside 늘봄정밀 the worker reads and acts, outside
// it (늘봄물류) the refusal is typed, names what the account holds and who can grant, and files a 권한 요청 record.
// Also: the refused state before any grant (people-self-38, -13, governance-18), 부서 scopes in the picker
// (governance-22), the grant's caveats in 내 권한 (governance-18) and no structure write verbs for a reader (-37).

async function role(admin: Page, name: string, cells: string[]) {
  await go(admin, "/access/roles");
  await admin.getByRole("link", { name: "역할 추가" }).first().click();
  await admin.getByRole("textbox", { name: /^역할 이름/ }).fill(name);
  for (const cell of cells) await admin.getByRole("checkbox", { name: cell, exact: true }).click();
  // Catalogued approval authority can be configured before routing is enabled.
  await expect(admin.getByRole("checkbox", { name: "조직 결재", exact: true })).toBeVisible();
  await expect(admin.getByRole("checkbox", { name: "퇴직 확인" })).toBeVisible();
  await expect(admin.getByRole("checkbox", { name: "인사기본 내보내기" })).toBeVisible();
  await snap(admin, "after-role-grid");
  await admin.getByRole("button", { name: "역할 추가" }).click();
  await expect(admin.getByRole("row", { name: new RegExp(name) })).toBeVisible();
}

/** Registers `name` into `unit` through the sheet as `page`'s account; the server's answer. */
async function registerInto(page: Page, name: string, unit: string) {
  await go(page, "/people/new");
  await fillRegister(page, { name, unit, hired: kstDate() });
  const created = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/employees");
  await pressRegister(page);
  const response = await created;
  // A registration lands by closing the sheet onto the roster once its reads are back; leaving before that lets the
  // close pull the page back to the roster from wherever it went.
  if (response.status() === 201) await routeReady(page, "/people");
  return { status: response.status(), employee: ((await response.json()) as { employee?: { id: string; legal_entity_id?: string } }).employee };
}

const denied = (page: Page) => page.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" });
async function showWhy(page: Page) {
  if (await denied(page).locator("details").getAttribute("open") === null) await denied(page).getByText("이유 보기", { exact: true }).click();
}

// The scoped holder's workplace and department, and a department beside it.
const [SITE, OWN, OTHER] = ["본점", "인사부", "생산부"] as const;
for (const { key, scope } of [
  { key: "department", scope: new RegExp(`^${OWN}`) },
  { key: "workplace", scope: new RegExp(`^${SITE}`) },
  { key: "legal-entity", scope: /주식회사 범위 확인/ },
]) test(`a ${key}-only HR holder agrees with every initial scoped read and tenant-wide numbering refusal`, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin, exec: hr } = await tenantInSetup(browser, `route-scoped-${key}`, "범위 확인", false, "본점", "none");
  const token = bearerOf(admin);
  const readAsHr = apiOf(hr, bearerOf(hr));
  try {
    await go(admin, "/org");
    await addDepartments(admin, SITE, [OWN, OTHER]);
    await role(admin, "부서 인사", ["인사기본 조회", "인사기본 등록·수정", "발령 등록·수정", "조직 조회", ...(key === "legal-entity" ? ["권한 관리 등록·수정"] : [])]);
    await go(admin, "/access/grants");
    await admin.getByRole("button", { name: ko["access.grant.title"], exact: true }).click();
    await admin.getByRole("combobox", { name: "권한을 부여할 사람 (이름 또는 사번)" }).fill("이임원");
    await admin.getByRole("option", { name: /이임원/ }).first().click();
    const sheet = admin.getByRole("dialog", { name: "권한 부여" });
    await sheet.getByRole("button", { name: / 역할$/ }).click();
    await admin.getByRole("option", { name: /^부서 인사/ }).click();
    await sheet.getByRole("button", { name: /범위 선택/ }).click();
    const pick = admin.getByRole("dialog", { name: "범위 선택" });
    await pick.getByRole("row", { name: scope }).first().click();
    await pick.getByRole("button", { name: "이 범위로 설정" }).click();
    await sheet.getByRole("button", { name: /^1년/ }).click();
    await chooseRadio(sheet, /^설정 단계부터/);
    await expect(sheet.getByRole("radio", { name: /^업무 배정·변경/ })).toHaveCount(0);
    await stepUp(sheet, "패스키로 확인하고 부여 1건 저장", admin.getByRole("status").filter({ hasText: "이임원님에게 부여 1건을 저장했습니다" }));
    await activatePendingGrants(admin, token);
    for (const [path, read] of [["/people", "/api/v1/employees"], ...(key === "department" ? [] : [["/people/exits", "/api/v1/hr/exit-cases"]])]) {
      const response = hr.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read);
      await hr.goto(path!);
      expect((await response).status()).toBe(200);
      await routeReady(hr);
      await expect(hr.getByRole("main").getByRole("heading", { level: 1 }).first()).toBeVisible();
      await expect(denied(hr)).toHaveCount(0);
    }
    // A narrower grant names the tenant boundary before exposing a person or validating a date.
    const employee = crypto.randomUUID();
    for (const path of [`/employees/${employee}/fixed-term`, `/employees/${employee}/fixed-term?contract_end_date=invalid`]) {
      const response = await readAsHr(path);
      expect(response.status()).toBe(403);
      expect((await response.json()).error.code).toBe("scope_tenant_wide_only");
    }
    for (const path of ["/employees/lifecycle-events/bulk/preview", "/employees/lifecycle-events/bulk"]) {
      const response = await readAsHr(path, "POST", { event_type: "PROMOTE", employee_ids: [employee], effective_date: "2027-03-01", to_position: "과장", comment: "정기 인사" }, { "Idempotency-Key": crypto.randomUUID() });
      expect(response.status()).toBe(403);
      expect((await response.json()).error.code).toBe("scope_tenant_wide_only");
    }
    if (key === "department") for (const path of ["/org/entities", "/org/changes", "/org/history", "/setup/company-names", "/people/exits"]) {
      await go(hr, path, path.startsWith("/setup/"));
      const main = hr.getByRole("main");
      await expect(denied(hr), path).toHaveCount(1);
      await expect(denied(hr)).toContainText(path === "/people/exits" ? "인사기본 · 조회" : "조직 · 조회");
      // The section's own tabs stay above a refused screen; nothing it holds does.
      await expect(main.getByRole("table").or(main.getByRole("grid"))).toHaveCount(0);
      await expect(main).not.toContainText(OTHER);
      await showWhy(hr);
      await expect(denied(hr).getByText("out_of_scope", { exact: true })).toBeVisible();
    }
    for (const [path, read] of [["/org", "/api/v1/org-structure"], ...(key === "department" ? [] : [["/org/entities", "/api/v1/legal-entities"], ["/org/changes", "/api/v1/org-changes"], ["/org/history", "/api/v1/org-structure/batches"]])]) {
      const response = hr.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read);
      await hr.goto(path!);
      expect((await response).status()).toBe(200);
      await routeReady(hr);
      await expect(denied(hr)).toHaveCount(0);
    }
    // A department's holder reads the chart of that department and neither its workplace nor the department beside it.
    const chart = await (await readAsHr("/org-structure")).text();
    expect(chart).toContain(OWN);
    for (const name of [SITE, OTHER]) {
      if (key === "department") expect(chart).not.toContain(name);
      else expect(chart).toContain(name);
    }
    await expect(shell(hr).navigation.locator("a[href='/org']")).toHaveCount(1);
    await expect(shell(hr).navigation.locator("a[href='/org/entities']")).toHaveCount(0);
    await expect(shell(hr).navigation.locator("a[href='/attendance']")).toHaveCount(0);
    for (const read of ["/legal-entities", "/org-units", "/org-changes", "/org-structure/batches"]) expect((await readAsHr(read)).status()).toBe(key === "department" ? 403 : 200);
    expect((await readAsHr("/hr/exit-cases")).status()).toBe(key === "department" ? 403 : 200);
    for (const [tab, read] of [
      ["month", `/attendance/month?month=${todayKst().slice(0, 7)}`],
      ["day", `/attendance/days?date=${todayKst()}`],
      ["schedule", "/attendance/schedule/tree"],
    ]) {
      // A department's holder reads that department's month and its days. Every other tab, here the schedule, is about a
      // whole workplace and shows them the month.
      const drawn = key === "department" && tab === "schedule" ? "/attendance/month" : read!.split("?")[0];
      const response = hr.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === `/api/v1${drawn}`);
      await hr.goto(`/attendance?tab=${tab}`);
      await routeReady(hr);
      expect((await response).status()).toBe(200);
      await expect(denied(hr)).toHaveCount(0);
      expect((await readAsHr(read!)).status()).toBe(key === "department" && tab === "schedule" ? 403 : 200);
    }
    // In setup a holder narrower than the tenant registers people into its own scope.
    if (key === "legal-entity") {
      const units = ((await (await apiOf(admin, token)("/org-units")).json()) as { items: { kind: string; name: string }[] }).items;
      const hire = await registerInto(hr, "Scope Hire", units.find(u => u.kind === "DEPARTMENT")!.name);
      expect(hire.status).toBe(201);
      // Access managed for this company alone: a login for its own employee is taken, one with a role is not, and the
      // sheet offers just that.
      const withRole = await readAsHr("/access/invites/preview", "POST", { display_name: "Scope Hire" });
      expect(withRole.status()).toBe(403);
      expect((await withRole.json()).error.code).toBe("user_manage_required");
      await go(hr, `/people/${hire.employee!.id}`);
      await hr.getByRole("button", { name: ko["people.account.invite"], exact: true }).first().click();
      const invite = hr.getByRole("dialog", { name: ko["accounts.invite"] });
      await expect(invite.getByRole("button", { name: ko["accounts.invite.commit"] })).toBeEnabled();
      await expect(invite.getByRole("button", { name: ko["accounts.invite.addRoles"] })).toHaveCount(0);
      await expect(invite.getByText(ko["accounts.invite.rolesBy"])).toBeVisible();
      await stepUp(invite, ko["accounts.invite.commit"], hr.getByLabel(bootKo["common.oneTimeCode"]));
      await takeCode(hr);
    }
    await go(hr, "/people/numbering");
    await expect(denied(hr)).toBeVisible();
    await showWhy(hr);
    await expect(denied(hr).getByText("scope_tenant_wide_only", { exact: true })).toBeVisible();
  } finally { await Promise.all([admin.context().close(), hr.context().close()]); }
});

for (const { key, name, cell, admitted, paths } of [
  { key: "hr-view", name: "인사 조회", cell: "인사기본 조회", admitted: true, paths: [["/people", "/api/v1/employees"], ["/people?view=accounts", "/api/v1/directory/people"], [`/attendance?month=${todayKst().slice(0, 7)}`, "/api/v1/attendance/month"], ["/people/exits", "/api/v1/hr/exit-cases"]] },
  { key: "account-manager", name: "계정 관리", cell: "권한 관리 등록·수정", admitted: false, paths: [["/people?view=accounts", "/api/v1/directory/people"]] },
]) test(`${name} alone agrees with the page's actual server read`, async ({ browser }) => {
  const { admin, exec: reader } = await tenantInSetup(browser, `route-${key}-${test.info().workerIndex}`, name, false, "본점", "none");
  const token = bearerOf(admin);
  const readAsReader = apiOf(reader, bearerOf(reader));
  try {
    await role(admin, name, [cell]);
    await go(admin, "/access/grants");
    await admin.getByRole("button", { name: ko["access.grant.title"], exact: true }).click();
    await admin.getByRole("combobox", { name: "권한을 부여할 사람 (이름 또는 사번)" }).fill("이임원");
    await admin.getByRole("option", { name: /이임원/ }).first().click();
    const sheet = admin.getByRole("dialog", { name: "권한 부여" });
    await sheet.getByRole("button", { name: / 역할$/ }).click();
    await admin.getByRole("option", { name: new RegExp(`^${name}`) }).click();
    await sheet.getByRole("button", { name: /범위 선택/ }).click();
    const pick = admin.getByRole("dialog", { name: "범위 선택" });
    await pick.getByRole("row", { name: /^전체/ }).first().click();
    await pick.getByRole("button", { name: "이 범위로 설정" }).click();
    await sheet.getByRole("button", { name: /^1년/ }).click();
    await chooseRadio(sheet, /^설정 단계부터/);
    await expect(sheet.getByRole("radio", { name: /^업무 배정·변경/ })).toHaveCount(0);
    const previewResponse = admin.waitForResponse(r => r.url().endsWith("/access/grants/preview") && r.request().method() === "POST");
    await sheet.getByRole("button", { name: "패스키로 확인하고 부여 1건 저장" }).click();
    const preview = await (await previewResponse).json() as { items: { enforcement_after: string }[] };
    if (preview.items.some(item => item.enforcement_after === "SCHEDULED")) await sheet.getByRole("button", { name: "패스키로 확인하고 부여 1건 저장" }).click();
    await expect(admin.getByRole("status").filter({ hasText: "이임원님에게 부여 1건을 저장했습니다" })).toBeVisible();
    await activatePendingGrants(admin, token);
    for (const [path, read] of paths) {
      if (!admitted) {
        await go(reader, path!);
        await expect(denied(reader)).toHaveCount(1);
        await expect(denied(reader)).toContainText("인사기본 · 조회");
        expect((await readAsReader(read!.replace("/api/v1", ""))).status()).toBe(403);
        await expect(reader.getByRole("button", { name: "계정 초대", exact: true })).toHaveCount(0);
        continue;
      }
      const response = reader.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read);
      await reader.goto(path!);
      expect((await response).status()).toBe(200);
      await routeReady(reader);
      await expect(reader.getByRole("main").getByRole("heading", { level: 1 }).first()).toBeVisible();
      await expect(denied(reader)).toHaveCount(0);
    }
  } finally { await Promise.all([admin.context().close(), reader.context().close()]); }
});

test("an HR worker granted 인사 실무 over one 법인 works inside it and is refused outside it, typed", { tag: ["@access", "@hr", "@regression"] }, async ({ browser }) => {
  const admin = await openTenant(browser, "axfive", "늘봄그룹");
  const token = bearerOf(admin);
  await setupRail(admin).getByRole("link", { name: "법인 등록" }).first().click();
  await registerEntity(admin, "늘봄정밀");
  await firstWorkplace(admin, "늘봄정밀", "본사");
  await go(admin, "/org/entities/new");
  await registerEntity(admin, "늘봄물류", false, undefined, SECOND);
  const otherEntity = new URL(admin.url()).pathname;
  await firstWorkplace(admin, "늘봄물류", "물류센터");
  await go(admin, "/org");
  await addDepartments(admin, "본사", ["인사부", "총무부"]);
  await addDepartments(admin, "물류센터", ["영업부"]);
  await registerAt(admin, "김인사", "늘봄정밀", "인사부");
  await admin.getByRole("button", { name: "계정 초대" }).click();
  await stepUp(admin.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", admin.getByLabel("로그인 코드", { exact: true }));
  const code = await takeCode(admin);
  const inside = await registerAt(admin, "박담당", "늘봄정밀", "총무부");
  const outside = await registerAt(admin, "최물류", "늘봄물류", "영업부");
  await startOperations(admin);
  const hr = await firstSignIn(browser, code);
  // Watched from the first screen: the bearer is taken from the page's own requests, so it exists only after one.
  const hrToken = bearerOf(hr);

  // Nothing granted yet: one refused state — the screen, what the account holds today, who can grant, a request
  // record and a way back; nothing of the refused screen beside it (people-self-38, -13).
  await go(hr, "/people/exits");
  await expect(denied(hr)).toBeVisible();
  await expect(denied(hr)).toContainText("부여된 권한이 없습니다 · 지금은 내 계정만 쓸 수 있습니다");
  await expect(denied(hr)).toContainText("권한을 부여할 수 있는 담당자");
  await expect(denied(hr).getByRole("link", { name: "내 권한 보기" })).toHaveCount(0);
  await denied(hr).getByRole("button", { name: "권한 요청" }).click();
  await denied(hr).getByRole("button", { name: "권한 요청" }).click();
  await expect(denied(hr).getByText("요청하는 까닭을 선택하십시오")).toBeVisible();
  await chooseRadio(denied(hr), /^새로 맡은 업무/);
  await denied(hr).getByRole("button", { name: "권한 요청" }).click();
  await expect(denied(hr).getByText("권한 요청을 보냈습니다")).toBeVisible();
  await expectAccessible(hr, "refused state with 권한 요청");
  await snap(hr, "after-denied-no-grant");

  // The request is a record the granter sees on 부여 현황, and closes once handled.
  await role(admin, "인사 실무", ["인사기본 등록·수정", "발령 등록·수정", "퇴직 등록·수정", "조직 조회"]);
  await go(admin, "/access/grants");
  const requests = admin.getByRole("region", { name: "열린 권한 요청 1건" });
  await expect(requests.getByRole("row", { name: /김인사/ })).toContainText("/people/exits");
  await expect(requests).toContainText("새로 맡은 업무");
  await expect(requests.getByRole("button", { name: /김인사.*권한 부여/ })).toHaveCount(1);
  await expect(admin.getByRole("button", { name: "권한 부여", exact: true })).toHaveCount(1);

  // The grant: 인사 실무 over 늘봄정밀 only. The scope picker offers 부서 subtrees now (governance-22).
  await admin.getByRole("button", { name: "권한 부여", exact: true }).click();
  await admin.getByRole("combobox", { name: "권한을 부여할 사람 (이름 또는 사번)" }).fill("김인사");
  await admin.getByRole("option", { name: /김인사/ }).first().click();
  const sheet = admin.getByRole("dialog", { name: "권한 부여" });
  await sheet.getByRole("button", { name: / 역할$/ }).click();
  await admin.getByRole("option", { name: /^인사 실무/ }).click();
  await sheet.getByRole("button", { name: /범위 선택/ }).click();
  const pick = admin.getByRole("dialog", { name: "범위 선택" });
  await expect(pick.getByRole("row", { name: /총무부/ })).toBeVisible();
  await expect(pick.getByText(/부서만 따로 맡기는 범위는 아직/)).toHaveCount(0);
  await pick.getByRole("row", { name: /주식회사 늘봄정밀/ }).first().click();
  await pick.getByRole("button", { name: "이 범위로 설정" }).click();
  await sheet.getByRole("button", { name: /^1년/ }).click();
  await chooseRadio(sheet, new RegExp(`^${ko["accessGrants.start.NOW"]}`));
  await chooseRadio(sheet, /^업무 배정·변경/);
  // ROL-M4-grant-person: what a narrower-than-tenant HR grant reaches is said before it is saved.
  await expect(sheet).toContainText("그 범위 안 사람만 보고 일합니다");
  await snap(admin, "after-grant-sheet");
  const previewResponse = admin.waitForResponse((r) => r.url().endsWith("/access/grants/preview") && r.request().method() === "POST");
  await sheet.getByRole("button", { name: "패스키로 확인하고 부여 1건 저장" }).click();
  const preview = await (await previewResponse).json() as { items: { enforcement_after: string; activates_at?: string }[] };
  for (const item of preview.items) {
    expect(item.enforcement_after).toBe("SCHEDULED");
    await expect(sheet.getByText(fmtDateTime(item.activates_at), { exact: false })).toBeVisible();
  }
  await stepUp(sheet, "패스키로 확인하고 부여 1건 저장", admin.getByRole("status").filter({ hasText: "김인사님에게 부여 1건을 저장했습니다" }));
  await activatePendingGrants(admin, token);
  // ROL-M4-grant-saved: a receipt with 되돌리기; then the request is closed as handled.
  await expect(admin.getByRole("status").filter({ hasText: "김인사님에게 부여 1건을 저장했습니다" }).getByRole("button", { name: "되돌리기" })).toBeVisible();
  await requests.getByRole("button", { name: "처리됨" }).click();
  await expect(requests).toHaveCount(0);
  await snap(admin, "after-grants-list");

  // Inside the 법인: the roster is its people; a colleague's record has 인사 조치 and its history (no 403).
  // A fresh load picks up the new grant (a live push of /me/authz is the realtime lane's, #27).
  await gotoAndWait(hr, "/people");
  await expect(hr.getByRole("rowheader", { name: "박담당", exact: true })).toBeVisible();
  await expect(hr.getByRole("rowheader", { name: "최물류", exact: true })).toHaveCount(0);
  // The top bar names the legal entity the grant reaches, not every legal entity.
  const grants = await apiOf(hr, hrToken)("/access/me");
  expect(grants.status()).toBe(200);
  const held = ((await grants.json()) as { entries: { enforcement: string; scope: { node_name?: string } }[] }).entries;
  const bar = hr.locator('header[data-surface="chrome"]');
  await expect(bar.getByText(held.find(e => e.enforcement === "ENFORCED")!.scope.node_name!, { exact: true })).toBeVisible();
  await expect(bar.getByText(bootKo["shell.scope.allEntities"], { exact: true })).toHaveCount(0);
  await go(hr, `/people/${inside}`);
  await expect(hrItem(await hrMenu(hr), "전보")).toBeVisible();
  await hr.keyboard.press("Escape");
  await openHistory(hr);
  await expect(hr.getByRole("region", { name: "인사 이력" })).toBeVisible();
  await expect(hr.getByText("인사 이력 접근 권한이 없습니다")).toHaveCount(0);
  await snap(hr, "after-hr-inside-record");

  // Registration offers only the legal entity's own places and lands inside it; another legal entity's place is
  // refused, typed, and nothing is written. Nothing the sheet reads is refused to the scoped holder.
  const [asAdmin, asHr] = [apiOf(admin, token), apiOf(hr, hrToken)];
  type Placed = { org_unit: string; org_unit_id: string; legal_entity_id: string; workplace_id: string };
  const placeOf = async (id: string) => ((await (await asAdmin(`/employees/${id}`)).json()) as { employee: Placed }).employee;
  const [own, other] = [await placeOf(inside), await placeOf(outside)];
  const refusedReads: string[] = [];
  const onRefused = (r: Response) => { if (r.status() === 403) refusedReads.push(`${r.request().method()} ${new URL(r.url()).pathname}`); };
  hr.on("response", onRefused);
  await go(hr, "/people/new");
  const placeField = registerSheet(hr).getByRole("combobox", { name: ko["register.place.label"] });
  await placeField.fill(own.org_unit);
  await expect(hr.getByRole("option", { name: new RegExp(own.org_unit) }).first()).toBeVisible();
  await placeField.fill(other.org_unit);
  await expect(hr.getByRole("option", { name: new RegExp(other.org_unit) })).toHaveCount(0);
  const second = await registerInto(hr, "Scope Second", own.org_unit);
  expect(second.status).toBe(201);
  expect(second.employee?.legal_entity_id).toBe(own.legal_entity_id);
  hr.off("response", onRefused);
  expect.soft(refusedReads, "nothing the sheet reads is refused").toEqual([]);
  const headcount = async () => ((await (await asAdmin("/employees?limit=1")).json()) as { total: number }).total;
  const before = await headcount();
  const person = { name: "Outside Scope", hire_date: todayKst(), employment_type: "REGULAR", phone: "010-2345-6789" };
  const outsideRegistration = await asHr("/employees", "POST", { ...person, org_unit_id: other.org_unit_id, idempotency_key: crypto.randomUUID() });
  expect(outsideRegistration.status()).toBe(403);
  expect(((await outsideRegistration.json()) as { error: { code: string } }).error.code).toBe("out_of_scope");
  // Naming the own legal entity beside another legal entity's department or workplace places nobody either; each
  // sends that workplace's own branch, so the place itself is what is refused.
  const workplaces = ((await (await asAdmin("/legal-entities")).json()) as { items: { workplaces: { id: string; default_branch_id?: string | null }[] }[] }).items.flatMap(e => e.workplaces);
  const branchOf = (id: string) => workplaces.find(w => w.id === id)!.default_branch_id;
  for (const [place, code] of [
    [{ legal_entity_id: own.legal_entity_id, workplace_id: own.workplace_id, home_branch_id: branchOf(own.workplace_id), org_unit_id: other.org_unit_id }, "org_unit_at_other_workplace"],
    [{ legal_entity_id: own.legal_entity_id, workplace_id: other.workplace_id, home_branch_id: branchOf(other.workplace_id) }, "workplace_of_other_entity"],
  ] as const) {
    const mixed = await asHr("/employees", "POST", { ...person, ...place, idempotency_key: crypto.randomUUID() });
    expect(mixed.status(), JSON.stringify(place)).toBe(422);
    expect.soft(((await mixed.json()) as { error: { code: string } }).error.code).toBe(code);
  }
  expect(await headcount()).toBe(before);

  // Outside it: typed, with what the account holds and 권한 요청 (worst-case-44's scope half).
  await go(hr, `/people/${outside}`);
  await expect(denied(hr)).toBeVisible();
  await expect(denied(hr)).toContainText("권한 범위 밖입니다");
  await expect(denied(hr)).toContainText(/인사 실무 · .*늘봄정밀/);
  await expect(denied(hr).getByRole("button", { name: "권한 요청" })).toBeVisible();
  await expectAccessible(hr, "out of scope");
  await snap(hr, "after-hr-outside-record");

  // Another 법인's record stays not-found, matching the server's existence-preserving 404.
  await go(hr, otherEntity);
  await expect(hr.getByRole("heading", { name: bootKo["common.read.notFound.title"], exact: true })).toBeVisible();
  await expect(denied(hr)).toHaveCount(0);
  await expect(hr.getByRole("button", { name: "권한 요청", exact: true })).toHaveCount(0);
  await expect(hr.getByRole("button", { name: "다시 불러오기" })).toHaveCount(0);

  // 내 권한 reads the server's decision, with what the 법인 scope does not reach (governance-18).
  await go(hr, "/account");
  const mine = hr.getByRole("region", { name: "내 권한" });
  await expect(mine).toContainText("인사 실무");
  await expect(mine).toContainText("직원 등록은 이 범위 안으로만");
  await snap(hr, "after-my-access");

  // A reader of the structure (조직 조회 only) is offered no structure write verb (people-self-37).
  await go(hr, "/org");
  await expect(hr.getByRole("heading", { name: "조직 구조", level: 1 })).toBeVisible();
  await expect(hr.getByRole("button", { name: "가져오기" })).toHaveCount(0);
  await go(admin, "/org");
  await expect(admin.getByRole("button", { name: "가져오기" })).toBeVisible();

  // 회수 is a row verb that says what is lost, in numbers, before the passkey (ROL-M7-grant-revoke).
  // A fresh load: the holder registered a person from their own session, which this page's tree read earlier does not
  // count yet (a live push of the tree is the realtime lane's).
  await admin.goto("/access/grants");
  await routeReady(admin);
  await admin.getByRole("button", { name: /^김인사.*님의 인사 실무 회수$/ }).click();
  const revoke = admin.getByRole("dialog", { name: /김인사님의 「인사 실무」/ });
  // Three people are inside it now: 김인사, 박담당 and the one the holder registered there above.
  await expect(revoke).toContainText(/저장하는 즉시 김인사님은 주식회사 늘봄정밀 및 하위 · 3명의 .*인사기본 등록·수정.* 할 수 없게 됩니다/);
  await expect(revoke.getByRole("button", { name: "패스키로 확인하고 회수" })).toHaveClass(/btn--danger/);
  await snap(admin, "after-grant-revoke");
  await revoke.getByRole("button", { name: "취소" }).click();
});
