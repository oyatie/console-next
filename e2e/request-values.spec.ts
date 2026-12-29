// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page, type Response } from "@playwright/test";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { firstSignIn, go, kstDate, reloadAndWait } from "./flows";
import { apiOf, bearerOf, codeOf, stepUpAssertion } from "./helpers/api";
import { addDepts } from "./helpers/structure";
import { openTenant } from "./helpers/tenant";
import { activatePendingGrants } from "./second-person-fixture";
import { answer, REGISTRATION_FIXTURES, registerBranch, SETUP_DEPARTMENT, setupCompany, startOperations } from "./setup-flows";
import { shotSet } from "./shots";

type S = components["schemas"];
const COMPANY = "Address Works", [SEOUL, BUSAN] = ["Alpha Seoul", "Alpha Busan"], FAR_UNIT = "Beta Support";
const [OLD, NEW] = ["Seoul Jung-gu First-ro 1", "Seoul Jung-gu Second-ro 2"];

// An address is personal data: whoever decides on a new one sees it beside the old one, and nobody else does.
test("an employee's new address is seen by the office that decides on it and by nobody else", { tag: ["@hr", "@access"] }, async ({ browser }) => {
  test.setTimeout(420_000);
  await loadCatalog("ko");
  const admin = await openTenant(browser, "addressseen", COMPANY);
  const token = bearerOf(admin), api = apiOf(admin, token);
  const json = async <T>(path: string, method = "GET", body?: object) => {
    const response = await api(path, method, body, method === "GET" ? {} : { "Idempotency-Key": crypto.randomUUID() });
    expect(response.ok(), `${method} ${path}: ${await response.text()}`).toBe(true);
    return await response.json() as T;
  };
  await setupCompany(admin, COMPANY, SEOUL);
  await registerBranch(admin, COMPANY, BUSAN!, REGISTRATION_FIXTURES.branch_primary.brn);
  await addDepts(admin, BUSAN!, [FAR_UNIT]);

  const units = (await json<{ items: { id: string; name: string }[] }>("/org-units")).items;
  const unit = (name: string) => units.find(u => u.name === name)!.id;
  const [entity] = (await json<S["LegalEntityList"]>("/legal-entities")).items;
  const workplace = (name: string) => entity!.workplaces.find(w => w.current?.name === name)!;
  const employ = async (name: string, where: string, site = SEOUL!) => (await json<{ employee: { id: string } }>("/employees", "POST", {
    name, hire_date: kstDate(-400), legal_entity_id: entity!.id, workplace_id: workplace(site).id, home_branch_id: workplace(site).default_branch_id, org_unit_id: unit(where), idempotency_key: crypto.randomUUID(),
  })).employee.id;
  const people = { asks: await employ("Ari Kang", SETUP_DEPARTMENT), office: await employ("Bora Moon", SETUP_DEPARTMENT), leader: await employ("Chan Seo", SETUP_DEPARTMENT), far: await employ("Dana Yoon", FAR_UNIT, BUSAN) };
  const detail = () => json<S["EmployeeDetail"]>(`/employees/${people.asks}`);
  await json(`/employees/${people.asks}`, "PATCH", {
    expected_updated_at: (await detail()).employee.updated_at, reason_code: "QUICK_EDIT",
    changes: { address: { source: "MANUAL_UNVERIFIED", road_addr_part1: OLD, si_nm: "Seoul", sgg_nm: "Jung-gu", zip_no: "04524" } },
  });

  const names = { asks: "Ari Kang", office: "Bora Moon", leader: "Chan Seo", far: "Dana Yoon" };
  const accounts = {} as Record<keyof typeof people, string>;
  for (const who of Object.keys(people) as (keyof typeof people)[])
    accounts[who] = (await json<S["UserSummary"]>("/users", "POST", { display_name: names[who], employee_id: people[who], roles: [], branch_ids: [] })).id;
  const role = async (name_ko: string, levels: string[]) => (await json<S["AccessRole"]>("/access/roles", "POST", { name_ko, status: "ACTIVE", lines: [{ domain: "hr_basic", levels }] })).id;
  const [office, leader] = [await role("Personnel office", ["view", "edit"]), await role("Team leader", ["view"])];
  const at = (account_id: string, role_id: string, scope: object) => ({ op: "grant", account_id, role_id, scope: { ...scope, include_descendants: true }, effective_in_setup: true });
  const preview = await json<S["AccessGrantPreview"]>("/access/grants/preview", "POST", { operations: [
    at(accounts.office, office, { kind: "WORKPLACE", node_id: workplace(SEOUL!).id }),
    at(accounts.far, office, { kind: "WORKPLACE", node_id: workplace(BUSAN!).id }),
    at(accounts.leader, leader, { kind: "DEPARTMENT", node_id: unit(SETUP_DEPARTMENT) }),
  ] });
  expect(preview.refused).toBe(0);
  await json("/access/grants/apply", "POST", { receipt_id: preview.receipt_id, step_up: await stepUpAssertion(admin, api) });
  await activatePendingGrants(admin, token);
  await startOperations(admin);

  const signIn = async (who: keyof typeof people) => {
    const { otp } = await json<S["AdminIssueOtpResponse"]>("/auth/admin/otp/issue", "POST", { user_id: accounts[who], step_up: await stepUpAssertion(admin, api) });
    const page = await firstSignIn(browser, otp);
    const call = apiOf(page, bearerOf(page));
    await reloadAndWait(page);
    return { page, call };
  };

  // The employee asks, on their own page.
  const employee = await signIn("asks");
  await go(employee.page, "/account");
  await shotSet(employee.page, "1-own-page");
  const row = employee.page.getByRole("listitem").filter({ hasText: t("account.selfEdit.policy.approval") }).filter({ hasText: t("account.selfEdit.address") });
  await row.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).click();
  const ask = employee.page.getByRole("dialog", { name: t("account.selfEdit.addressEditTitle") });
  const byHand = ask.getByRole("button", { name: t("uiAddressField.manual"), exact: true });
  const road = ask.getByRole("textbox", { name: new RegExp(`^${t("uiAddressField.road")}`) });
  await expect(byHand.or(road).first()).toBeVisible();
  if (await byHand.isVisible()) await byHand.click();
  await road.fill(NEW!);
  await ask.getByRole("textbox", { name: new RegExp(`^${t("uiAddressField.zipLabel").replace(/[()]/g, "\\$&")}`) }).fill("48058");
  const filed = answer(employee.page, "POST", /\/me\/profile\/change-requests$/);
  await ask.getByRole("button", { name: t("account.selfEdit.addressSubmit"), exact: true }).click();
  expect((await filed).status()).toBe(201);
  await expect(row).toContainText(t("account.selfEdit.correctionPending"));
  const request = (await json<{ items: S["ChangeRequest"][] }>("/change-requests")).items.find(r => r.subject_id === people.asks)!;
  const values = `/change-requests/${request.id}/values`;

  /** What `page` was sent while it opened the list of requests: an address on the wire is an address seen. */
  const openRequests = async (page: Page) => {
    const bodies: Promise<string>[] = [];
    const keep = (r: Response) => { if (r.headers()["content-type"]?.includes("json")) bodies.push(r.text()); };
    page.on("response", keep);
    const answered = answer(page, "GET", /\/change-requests$/);
    await go(page, "/people/requests");
    await answered;
    page.off("response", keep);
    return (await Promise.all(bodies)).join("\n");
  };
  const list = (page: Page) => page.getByRole("row", { name: new RegExp(names.asks) });

  // Another workplace's office and a leader of the same department are not told that there is a request.
  for (const who of ["far", "leader"] as const) {
    const { page, call } = await signIn(who);
    const told = await openRequests(page);
    await expect(list(page)).toHaveCount(0);
    expect(told, who).not.toMatch(new RegExp(`${NEW}|${OLD}|${request.id}`));
    await shotSet(page, `2-${who}`);
    for (const [path, method, body] of [[values, "GET"], [`/change-requests/${request.id}/decide`, "POST", { decision: "APPLY", reason_code: "Not mine" }]] as const) {
      const refused = await call(path, method, body);
      expect([403, 404], `${who} ${path}`).toContain(refused.status());
      expect(await refused.text()).not.toMatch(new RegExp(`${NEW}|${OLD}`));
    }
    await go(page, "/approvals", true);
    await expect(page.locator('a[href="/approvals/new"]')).toHaveCount(0);
    await page.context().close();
  }

  // The employee follows the request and reads it masked, their own as well.
  const own = await employee.call(values);
  expect(own.status()).toBe(200);
  expect(await own.text()).not.toContain(NEW);

  // The office of the workplace: masked in the list, both addresses in the open request.
  const { page: hr, call: asOffice } = await signIn("office");
  const listed = await openRequests(hr);
  expect(listed).toContain(request.id);
  expect(listed).not.toMatch(new RegExp(`${NEW}|${OLD}`));
  await list(hr).getByRole("button", { name: t("requests.open"), exact: true }).click();
  const pane = hr.getByRole("complementary", { name: t("requests.panel") });
  await expect(pane).toContainText(t("requests.reason.SELF_SERVICE"));
  const change = pane.getByRole("region", { name: t("requests.changes") });
  await expect(change).toContainText(t("empCard.f.address"));
  await expect(change).toContainText(new RegExp(`${OLD}.*→.*${NEW}`));
  await shotSet(hr, "3-office");
  await pane.getByRole("button", { name: t("requests.decide.APPLY"), exact: true }).click();
  await pane.getByRole("textbox", { name: new RegExp(`^${t("requests.decision.reason")}`) }).fill("Checked");
  const decided = answer(hr, "POST", /\/change-requests\/[^/]+\/decide$/);
  await pane.getByRole("button", { name: t("requests.commit.APPLY"), exact: true }).click();
  expect((await decided).status()).toBe(200);
  await expect(list(hr)).toHaveCount(0);
  // Decided, it is masked again, for the office as well.
  const after = await asOffice(values);
  expect(after.status()).toBe(200);
  expect(await after.text()).not.toMatch(new RegExp(`${NEW}|${OLD}`));
  const again = await asOffice(`/change-requests/${request.id}/decide`, "POST", { decision: "APPLY", reason_code: "Again" });
  expect([again.status(), await codeOf(again)]).toEqual([409, "change_request_closed"]);
  // The card's history does not say that nothing changed while it cannot show the correction.
  await go(hr, `/people/${people.asks}?tab=ledger`);
  await expect(hr.getByText(t("empCard.spine.fixesUnserved"), { exact: true })).toBeVisible();
  await expect(hr.getByRole("group", { name: t("empCard.ledger.filter") })).not.toContainText(/\d/);
  await shotSet(hr, "4-history");

  // The log names who opened the address, once for the one request they opened.
  type Row = { action: string; actor_id: string };
  const log = (await json<{ items: Row[] }>("/access/access-log?limit=200")).items.filter(r => r.action === "employee.field_reveal");
  expect(log.map(r => r.actor_id)).toEqual([accounts.office]);
  // Out of hours every read waits for its check, so the page opens on this action alone.
  await go(admin, "/audit/access-log?view=all&action=employee.field_reveal");
  const line = admin.getByRole("row", { name: new RegExp(names.office) }).filter({ hasText: t("accessLog.action.employee.field_reveal") });
  await expect(line).toHaveCount(1);
  await line.click();
  await shotSet(admin, "5-log");

  // The employee reads their new address on their own page.
  await go(employee.page, "/");
  await go(employee.page, "/account");
  await employee.page.bringToFront();
  await row.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.address") }), exact: true }).click();
  await expect(row).toContainText(NEW!);
  await expect(row).not.toContainText(t("account.selfEdit.correctionPending"));
});
