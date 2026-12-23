// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, startHarness } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";
import type { PeopleDataHealthResponse, WorkRow } from "../domain/data-health";

let harness: Awaited<ReturnType<typeof startHarness>>;
const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const NAMES = ["", "Han One", "Kim Two", "Lee Three"];
/** The visa status and the job each person has on record; the answers below are read from it at each request. */
let visa: Record<number, string>;
let job: Record<number, string>;
let sent: { person: number; changes: Record<string, unknown>; reason?: string }[];
let asked: URLSearchParams[];

const row = (patch: Pick<WorkRow, "step" | "field"> & Partial<WorkRow>, who: number[]): WorkRow[] => who.length === 0 ? [] : [{
  statutory: false,
  people_count: who.length,
  first: { employee_id: id(who[0]!), employee_number: `1000${who[0]}`, name: NAMES[who[0]!]! },
  employee_ids: who.map(id),
  ...patch,
}];

function health(): PeopleDataHealthResponse {
  const without = (record: Record<number, string>, among: number[]) => among.filter((n) => !record[n]);
  const rows = [
    ...row({ step: "ENROLMENT", field: "residence_missing", due_on: "2026-11-17", due_in_days: 7, statutory: true, insurer: "NPS" }, without(visa, [1, 2])),
    ...row({ step: "REGISTER", field: "job", statutory: true }, without(job, [3])),
  ];
  const dated = rows.filter((r) => r.due_on);
  const steps = (["ENROLMENT", "REGISTER"] as const).flatMap((step) => rows.filter((r) => r.step === step).map((r) => ({ step, people: r.people_count })));
  return {
    cohort: { total: 3, active: 3, on_leave: 0, pre_hire: 0 },
    statutory_register: { complete_count: 2, incomplete_count: 1, missing_by_category: { birth: 0, job: 1, hire: 0, contract_end: 0, sex: 0, address: 0, career: 0 } },
    id_summary: { rrn_recorded: 3, not_issued: 0, missing: 0, by_type: { rrn: 3, arc: 0, domestic_residence: 0, not_issued: 0, unset: 0 } },
    placement_summary: { placed: 3, unplaced: 0, department_missing: 0 },
    bank_account: { registered: 3, missing: 0 },
    identity_review: { needs_review: 0 },
    failed_actions: { count: 0 },
    drilldown_items: [],
    work: {
      overdue: 0,
      within_seven_days: dated.reduce((sum, r) => sum + r.people_count, 0),
      dated: dated.reduce((sum, r) => sum + r.people_count, 0),
      dated_rows: dated.length,
      undated: rows.filter((r) => !r.due_on).reduce((sum, r) => sum + r.people_count, 0),
      rows,
      steps,
      places: [],
      complete: ["birth"],
    },
  };
}

const employee = (n: number) => ({ id: id(n), name: NAMES[n], employee_number: `1000${n}`, status: "ACTIVE", company: "Saeon", hire_date: "2026-11-03", job: job[n] ?? null, updated_at: `2026-11-10T00:00:0${sent.length}Z`, legal_entity_id: null, workplace_id: null, org_unit_id: null });

beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startHarness("data-health", `
    import {createElement as h} from "react"; import {createRoot} from "react-dom/client";
    import {QueryClient,QueryClientProvider} from "@tanstack/react-query";
    import {createMemoryHistory,createRootRoute,createRouter,RouterContextProvider} from "@tanstack/react-router";
    import {configure} from "@console/api"; import {loadCatalog} from "@console/i18n";
    import {DataHealthConsole} from "/apps/web/src/features/people/ui/data-health-console.tsx";
    import "/apps/web/src/app.css";
    await loadCatalog("ko");
    configure({baseUrl:location.origin,refresh:{kind:"cookie"},passkeys:{get:async()=>null,create:async()=>null}});
    const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
    const router=createRouter({routeTree:createRootRoute(),history:createMemoryHistory({initialEntries:["/people/data-health"]})});
    createRoot(document.getElementById("root")).render(h(QueryClientProvider,{client},h(RouterContextProvider,{router},h(DataHealthConsole))));
  `);
  await harness.page.setViewportSize({ width: 1440, height: 900 });
}, 120_000);
afterAll(() => harness?.close(), 60_000);

beforeEach(async () => {
  visa = {};
  job = {};
  sent = [];
  asked = [];
  await dropRoutes(harness.page);
  await harness.page.route("**/api/v1/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    const person = Number(/\/employees\/[0-9a-f-]+?(\d)(?:\/|$)/.exec(path)?.[1] ?? 0);
    if (route.request().method() === "PATCH") {
      const body = route.request().postDataJSON() as { changes: { residence_status?: string; job?: string }; reason_code?: string };
      sent.push({ person, changes: body.changes, ...(body.reason_code ? { reason: body.reason_code } : {}) });
      if (body.changes.residence_status) visa[person] = body.changes.residence_status;
      if (body.changes.job) job[person] = body.changes.job;
      return route.fulfill({ json: employee(person) });
    }
    if (path === "/api/v1/hr/people/data-health") {
      asked.push(url.searchParams);
      return route.fulfill({ json: health() });
    }
    const answer = path === "/api/v1/me/authz" ? { capabilities: [{ feature: "employee_directory_manage", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }] }
      : path === "/api/v1/access/me" ? { is_ops: true, entries: [] }
      : path.endsWith("/personal-facts") ? { updated_at: `2026-11-10T00:00:0${sent.length}Z`, nationality: "VNM", residence_status: null, countries: [], residence_statuses: [{ code: "E-9", label_ko: "E9 work", label_en: "E9 work" }] }
      : person && path === `/api/v1/employees/${id(person)}` ? { employee: employee(person), classification: {}, allowed_events: [], allowed_scheduled_events: [], schedule_after: null }
      : path === "/api/v1/employees" ? { items: [1, 2, 3].map(employee) }
      : { items: [], entities: [] };
    return route.fulfill({ json: answer });
  });
  await harness.page.goto(harness.url);
  await harness.page.getByRole("grid", { name: t("dataHealth.list.title") }).waitFor();
});

const pane = () => harness.page.getByRole("complementary", { name: t("dataHealth.pane.label") });
const grid = () => harness.page.getByRole("grid", { name: t("dataHealth.list.title") });
const fill = (field: string, action: string) => grid().getByRole("button", { name: `${field} ${action}` });

test("filling a detail records it at once and brings up the next person, then the next detail", async () => {
  const visaName = t("dataHealth.field.residence_missing");
  await fill(visaName, t("dataHealth.list.view", { people: t("dataHealth.people", { count: 2 }) })).click();
  await element(pane().getByRole("link", { name: NAMES[1], exact: true })).toBeVisible();
  const choice = pane().getByRole("combobox", { name: visaName });
  await element(choice).toBeFocused();
  await choice.selectOption("E-9");
  await pane().getByRole("button", { name: commitLabel({ kind: "profile", mode: "save" }), exact: true }).click();

  // The next person is up with the same detail to fill, the keyboard already in it and nothing carried over.
  await element(pane().getByRole("link", { name: NAMES[2], exact: true })).toBeVisible();
  await element(choice).toBeFocused();
  await element(choice).toHaveValue("");
  await choice.selectOption("E-9");
  await pane().getByRole("button", { name: commitLabel({ kind: "profile", mode: "save" }), exact: true }).click();

  // That detail is done: the pane goes on to the one after it.
  await element(pane().getByRole("link", { name: NAMES[3], exact: true })).toBeVisible();
  await element(grid()).not.toContainText(visaName);
  await pane().getByRole("textbox").fill("Welding");
  await pane().getByRole("button", { name: commitLabel({ kind: "profile", mode: "save" }), exact: true }).click();
  await element(pane()).toHaveCount(0);
  await element(harness.page.getByText(t("dataHealth.list.empty"))).toBeVisible();
  expect(sent).toEqual([
    { person: 1, changes: { residence_status: "E-9" } },
    { person: 2, changes: { residence_status: "E-9" } },
    { person: 3, changes: { job: "Welding" } },
  ]);
}, 60_000);

test("the next person can be opened without filling this one, and a row selected to look at keeps the focus", async () => {
  await grid().getByRole("row", { name: new RegExp(NAMES[1]!) }).click();
  await element(pane().getByRole("link", { name: NAMES[1], exact: true })).toBeVisible();
  await element(pane().getByRole("combobox")).toBeVisible();
  await element(pane().getByRole("combobox")).not.toBeFocused();
  await pane().getByRole("button", { name: t("dataHealth.pane.next"), exact: true }).click();
  await element(pane().getByRole("link", { name: NAMES[2], exact: true })).toBeVisible();
  await element(pane().getByRole("combobox")).toBeFocused();
  expect(sent).toEqual([]);
}, 60_000);

test("a step can be left out, a status is asked of the server, and clearing brings everything back", async () => {
  const rail = harness.page.getByRole("navigation", { name: t("dataHealth.rail.label") });
  await rail.getByRole("checkbox", { name: t("dataHealth.step.ENROLMENT") }).uncheck();
  await element(grid()).not.toContainText(t("dataHealth.field.residence_missing"));
  await element(grid()).toContainText(t("dataHealth.field.job"));
  await rail.getByRole("checkbox", { name: t("enum.employeeStatus.ON_LEAVE") }).uncheck();
  await expect.poll(() => asked.at(-1)?.get("status")).toBe("ACTIVE,PRE_HIRE");
  await rail.getByRole("button", { name: t("dataHealth.rail.clear") }).click();
  await element(grid()).toContainText(t("dataHealth.field.residence_missing"));
  await element(rail.getByRole("checkbox", { name: t("enum.employeeStatus.ON_LEAVE") })).toBeChecked();
}, 60_000);

test("a figure keeps its own group of the list", async () => {
  const press = (name: string) => harness.page.getByRole("button", { name, exact: true }).click();
  await press(t("dataHealth.stat.undated"));
  await element(grid()).not.toContainText(t("dataHealth.field.residence_missing"));
  await element(grid()).toContainText(t("dataHealth.list.register"));
  await press(t("dataHealth.stat.overdue"));
  await element(harness.page.getByText(t("dataHealth.list.empty"))).toBeVisible();
  await press(t("dataHealth.stat.overdue"));
  await element(grid()).toContainText(t("dataHealth.field.residence_missing"));
}, 60_000);
