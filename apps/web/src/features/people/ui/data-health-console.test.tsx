// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { IMPORT_RUN_STATUS, INSURER, label } from "../../../lib/labels";
import { shownRows, type Bucket, type PeopleDataHealthResponse } from "../domain/data-health";
import { DataHealthConsole } from "./data-health-console";
import { HealthList } from "./data-health-list";

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const state = vi.hoisted(() => ({
  health: undefined as PeopleDataHealthResponse | undefined,
  access: { tenant: { hr_basic: "edit" } } as unknown,
}));

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to, ...rest }: { children: React.ReactNode; to: string; [k: string]: unknown }) => (
    <span data-to={to} className={typeof rest.className === "string" ? rest.className : undefined}>{children}</span>
  ),
}));

vi.mock("../../../reference/authz/api", () => ({
  myAccessQuery: { kind: "access" },
}));

vi.mock("../api/data-health", () => ({
  peopleDataHealthQuery: () => ({ kind: "health" }),
}));

vi.mock("@tanstack/react-query", () => ({
  keepPreviousData: (prev: unknown) => prev,
  useQuery: (opts: { kind?: string }) => {
    if (opts?.kind === "access") {
      return { data: state.access, isPending: false, isSuccess: true, isError: false, error: null, refetch: () => Promise.resolve() };
    }
    return { data: state.health, dataUpdatedAt: Date.parse("2026-11-10T00:40:00Z"), isPending: false, isSuccess: true, isError: false, error: null, refetch: () => Promise.resolve() };
  },
}));

vi.mock("../../../reference/authz/domain/access", () => ({
  accessRefusal: () => null,
}));

vi.mock("../../../ui/status-bar/status-bar-store", () => ({
  useScreenStatusBar: () => undefined,
}));

beforeAll(() => loadCatalog("ko"));

function makeHealth(status: "PREVIEWED" | "FAILED" | "APPLIED"): PeopleDataHealthResponse {
  return {
    cohort: { total: 2056, active: 2054, on_leave: 1, pre_hire: 1 },
    statutory_register: {
      complete_count: 2050,
      incomplete_count: 6,
      missing_by_category: { birth: 1, job: 1, hire: 1, contract_end: 1, sex: 1, address: 2, career: 1 },
    },
    id_summary: {
      rrn_recorded: 2054,
      not_issued: 1,
      missing: 1,
      by_type: { rrn: 2050, arc: 2, domestic_residence: 2, not_issued: 1, unset: 1 },
    },
    placement_summary: { placed: 2054, unplaced: 1, department_missing: 1 },
    bank_account: { registered: 2055, missing: 1 },
    emergency_contacts_pending: 1,
    identity_review: { needs_review: 1 },
    failed_actions: { count: 1 },
    foreign_worker: { nationality_missing: 1, residence_missing: 1 },
    drilldown_items: [
      {
        employee_id: "00000000-0000-4000-8000-000000000001",
        employee_number: "10701",
        employment_status: "PRE_HIRE",
        missing_categories: ["address", "career"],
      },
    ],
    work: {
      overdue: { rows: 0, people: 0 },
      week: { rows: 1, people: 1 },
      dated: { rows: 2, people: 3 },
      undated: { rows: 1, people: 2 },
      rows: [
        { step: "ENROLMENT", field: "residence_missing", due_on: "2026-11-17", due_in_days: 7, window: "WEEK", statutory: true, insurer: "NHIS", people_count: 1, first: { employee_id: id(1), employee_number: "10926", name: "Le" }, employee_ids: [id(1)], recordable_ids: [id(1)] },
        { step: "PAYDAY", field: "bank_account_missing", due_on: "2026-11-25", due_in_days: 15, window: "LATER", statutory: false, pay_group: "Saeon monthly", pay_month: "2026-10", people_count: 2, first: { employee_id: id(2), employee_number: "10416", name: "Kim" }, employee_ids: [id(2), id(3)], recordable_ids: [id(2), id(3)] },
        { step: "REGISTER", field: "address", window: "UNDATED", statutory: true, people_count: 2, first: { employee_id: id(2), employee_number: "10416", name: "Kim" }, employee_ids: [id(2), id(3)], recordable_ids: [id(2), id(3)] },
      ],
      steps: [{ step: "ENROLMENT", people: 1 }, { step: "PAYDAY", people: 2 }, { step: "REGISTER", people: 2 }],
      places: [],
      complete: ["hire"],
    },
    latest_import: {
      run_id: "00000000-0000-4000-8990-000000000001",
      status,
      candidate_rows: 18,
      created_at: "2026-11-10T01:00:00Z",
      applied_at: status === "APPLIED" ? "2026-11-10T01:05:00Z" : undefined,
    },
  };
}

beforeEach(() => {
  state.health = makeHealth("APPLIED");
});

test.each(["PREVIEWED", "FAILED"] as const)("latest_import banner maps %s via IMPORT_RUN_STATUS without exposing raw i18n keys", (status) => {
  state.health = makeHealth(status);
  const html = renderToStaticMarkup(<DataHealthConsole />);
  expect(html).not.toContain(`import.status.${status}`);
  expect(html).toContain(label(IMPORT_RUN_STATUS, status));
});

test("a register detail someone lacks is never said to be all filled", () => {
  const html = renderToStaticMarkup(<DataHealthConsole />);
  expect(html).toContain(t("dataHealth.list.filled", { share: 99.9 }));
  expect(html).not.toContain(t("dataHealth.list.filled", { share: 100 }));
});

test("the screen says when its figures were read", () => {
  expect(renderToStaticMarkup(<DataHealthConsole />)).toContain(t("dataHealth.asOf", { time: "09:40 KST" }));
});

test("dated work says its step, its day and where the day comes from", () => {
  const html = renderToStaticMarkup(<DataHealthConsole />);
  expect(html).toContain(t("dataHealth.stepIn.PAYDAY", { month: fmtMonth("2026-10", "name") }));
  expect(html).toContain("11-17");
  expect(html).toContain("Saeon monthly");
  expect(html).toContain(t("dataHealth.list.others", { who: "Kim 10416", count: 1 }));
  expect(html).toContain(label(INSURER, "NHIS"));
});

const list = (work: NonNullable<PeopleDataHealthResponse["work"]>, bucket: Bucket | null = null) =>
  renderToStaticMarkup(<HealthList rows={shownRows(work.rows, bucket)} work={work} bucket={bucket} total={2056} onOpen={() => undefined} />);
const heading = (key: "week" | "dated", rows: number, who: number) =>
  t("dataHealth.list.group", { title: t(`dataHealth.stat.${key}`), items: t("dataHealth.items", { count: rows }), people: t("dataHealth.people", { count: who }) });

test("a group is headed by the figure that was pressed for it, and says when only its soonest rows are here", () => {
  const work = state.health!.work!;
  expect(list(work)).toContain(heading("dated", 2, 3));
  expect(list(work, "week")).toContain(heading("week", 1, 1));
  expect(list(work, "week")).not.toContain(heading("dated", 2, 3));
  const more = { ...work, week: { rows: 140, people: 200 } };
  expect(list(more, "week")).toContain(t("dataHealth.list.soonest", { shown: 1, total: 140 }));
});

test("a row offers only what can be done with it", () => {
  const work = state.health!.work!;
  const of = (field: string, recordable_ids: string[]) => list({ ...work, rows: [{ ...work.rows[0]!, field, recordable_ids }] });
  const view = t("dataHealth.list.view", { people: t("dataHealth.people", { count: 1 }) });
  expect(of("residence_missing", [id(1)])).toContain(t("dataHealth.list.fill"));
  expect(of("residence_missing", [])).not.toContain(t("dataHealth.list.fill"));
  expect(of("residence_missing", [])).toContain(view);
  expect(of("contract_ending", [id(1)])).toMatch(new RegExp(`data-to="/people/\\$id"[^>]*>${t("dataHealth.pane.renew")}`));
  expect(of("contract_ending", [id(1)])).not.toContain(t("dataHealth.list.fill"));
  expect(of("contract_ending", [])).toContain(view);
  expect(of("identity_review", [])).toContain(t("dataHealth.list.review"));
});

test("an answer without the dated work claims nothing about it", () => {
  delete state.health!.work;
  const html = renderToStaticMarkup(<DataHealthConsole />);
  expect(html).toContain(t("dataHealth.list.unavailable"));
  expect(html).not.toContain(t("dataHealth.stat.overdue"));
  expect(html).not.toContain(t("dataHealth.list.empty"));
});
