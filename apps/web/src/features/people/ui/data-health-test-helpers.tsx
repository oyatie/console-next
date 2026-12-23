// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, startHarness } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";
import { RECORD_FIELD, type PeopleDataHealthResponse, type WorkRow } from "../domain/data-health";

export const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
export const NAMES = ["", "Han One", "Kim Two", "Lee Three"];
type Gap = Pick<WorkRow, "step" | "field"> & Partial<WorkRow> & { who: number[] };
export const VISA: Gap = { step: "ENROLMENT", field: "residence_missing", due_on: "2026-11-17", due_in_days: 7, window: "WEEK", statutory: true, insurer: "NPS", who: [1, 2] };
export const JOB: Gap = { step: "REGISTER", field: "job", statutory: true, who: [3] };
export const WAGE: Gap = { step: "PAYDAY", field: "contract_wage_missing", due_on: "2026-11-25", due_in_days: 15, window: "LATER", pay_group: "Monthly", pay_month: "2026-11", who: [1, 2] };

function health(query: URLSearchParams, gaps: readonly Gap[], mine: readonly number[]): PeopleDataHealthResponse {
  const only = Number(query.get("employee_id")?.at(-1) ?? 0);
  const all = gaps
    .map((gap) => ({ ...gap, who: only ? gap.who.filter((n) => n === only) : gap.who }))
    .filter((gap) => gap.who.length > 0)
    .map(({ who, ...gap }): WorkRow => ({
      statutory: false,
      window: "UNDATED",
      people_count: who.length,
      first: { employee_id: id(who[0]!), employee_number: `1000${who[0]}`, name: NAMES[who[0]!]! },
      employee_ids: who.map(id),
      recordable_ids: who.filter((n) => mine.includes(n)).map(id),
      ...gap,
    }));
  const steps = query.get("steps")?.split(",");
  const rows = all.filter((row) => !steps || steps.includes(row.step));
  const tally = (...windows: string[]) => {
    const counted = rows.filter((row) => windows.includes(row.window));
    return { rows: counted.length, people: new Set(counted.flatMap((row) => row.employee_ids)).size };
  };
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
      overdue: tally("OVERDUE"),
      week: tally("WEEK"),
      dated: tally("OVERDUE", "WEEK", "LATER"),
      undated: tally("UNDATED"),
      rows,
      steps: [...new Set(all.map((row) => row.step))].map((step) => ({ step, people: new Set(all.filter((row) => row.step === step).flatMap((row) => row.employee_ids)).size })),
      places: [],
      complete: ["birth"],
    },
  };
}

const employee = (n: number, saves: number) => ({ id: id(n), name: NAMES[n], employee_number: `1000${n}`, status: "ACTIVE", company: "Saeon", hire_date: "2026-11-03", job: null, updated_at: `2026-11-10T00:00:0${saves}Z`, legal_entity_id: null, workplace_id: null, org_unit_id: null });

/** The data check over a small company kept in memory; a second screen beside it reads the filing list and Home. */
export async function startDataHealth(name: string) {
  await loadCatalog("ko");
  const harness = await startHarness(name, `
    import {createElement as h} from "react"; import {createRoot} from "react-dom/client";
    import {QueryClient,QueryClientProvider,useQuery} from "@tanstack/react-query";
    import {createMemoryHistory,createRootRoute,createRouter,RouterContextProvider,useRouterState} from "@tanstack/react-router";
    import {configure} from "@console/api"; import {loadCatalog} from "@console/i18n";
    import {installDirtyTracker} from "/apps/web/src/experience/dirty-guard.ts";
    import {get} from "/apps/web/src/lib/query.ts";
    import {DataHealthConsole} from "/apps/web/src/features/people/ui/data-health-console.tsx";
    import {GridPage} from "/apps/web/src/features/people/ui/grid-page.tsx";
    import "/apps/web/src/app.css";
    await loadCatalog("ko");
    // The app shell installs the tracker when it mounts.
    installDirtyTracker(document);
    configure({baseUrl:location.origin,refresh:{kind:"cookie"},passkeys:{get:async()=>null,create:async()=>null}});
    const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
    const router=createRouter({routeTree:createRootRoute(),history:createMemoryHistory({initialEntries:["/people/data-health"]})});
    const Screen=()=>h(useRouterState({select:(s)=>s.location.pathname})==="/people/grid"?GridPage:DataHealthConsole);
    // The other screens a saved detail shows on, open beside this one.
    const Beside=()=>{useQuery(get("/api/v1/statutory/insurance-filings"));useQuery(get("/api/v1/me/action-inbox"));return null;};
    createRoot(document.getElementById("root")).render(h(QueryClientProvider,{client},h(RouterContextProvider,{router},h(Screen),h(Beside))));
  `);
  const { page } = harness;
  const now = {
    /** What is missing and of whom: the answers are read from it at each request, and a save takes its person out. */
    gaps: [] as Gap[],
    /** Whom the reader may record details of. */
    mine: [] as number[],
    sent: [] as { person: number; changes: Record<string, unknown>; reason?: string }[],
    asked: [] as URL[],
    /** Reads by a part of their address, held until released. */
    held: new Map<string, Promise<void>>(),
  };
  const grid = () => page.getByRole("grid", { name: t("dataHealth.list.title") });
  const pane = () => page.getByRole("complementary", { name: t("dataHealth.pane.label") });
  /** Loads the page again, for what the test has set. */
  const open = async (set: Partial<Pick<typeof now, "gaps" | "mine">> = {}) => {
    Object.assign(now, set);
    await page.goto(harness.url);
    await grid().waitFor();
  };
  const reset = async () => {
    Object.assign(now, { gaps: [VISA, JOB], mine: [1, 2, 3], sent: [], asked: [], held: new Map() });
    await dropRoutes(page);
    await page.route("**/api/v1/**", async (route) => {
      const url = new URL(route.request().url());
      const path = url.pathname;
      const person = Number(/\/employees\/[0-9a-f-]+?(\d)(?:\/|$)/.exec(path)?.[1] ?? 0);
      if (route.request().method() === "PATCH") {
        const body = route.request().postDataJSON() as { changes: Record<string, unknown>; reason_code?: string };
        now.sent.push({ person, changes: body.changes, ...(body.reason_code ? { reason: body.reason_code } : {}) });
        now.gaps = now.gaps.map((gap) => (RECORD_FIELD[gap.field as keyof typeof RECORD_FIELD] in body.changes ? { ...gap, who: gap.who.filter((n) => n !== person) } : gap));
        return route.fulfill({ json: employee(person, now.sent.length) });
      }
      now.asked.push(url);
      for (const [part, until] of now.held) if (url.href.includes(part)) await until;
      if (path === "/api/v1/hr/people/data-health") return route.fulfill({ json: health(url.searchParams, now.gaps, now.mine) });
      const answer = path === "/api/v1/me/authz" ? { capabilities: [{ feature: "employee_directory_manage", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }] }
        : path === "/api/v1/access/me" ? { is_ops: true, entries: [] }
        : path.endsWith("/personal-facts") ? { updated_at: `2026-11-10T00:00:0${now.sent.length}Z`, nationality: "VNM", residence_status: null, countries: [], residence_statuses: [{ code: "E-9", label_ko: "E9 work", label_en: "E9 work" }] }
        : person && path === `/api/v1/employees/${id(person)}` ? { employee: employee(person, now.sent.length), classification: {}, allowed_events: [], allowed_scheduled_events: [], schedule_after: null }
        : path === "/api/v1/employees" ? { items: [1, 2, 3].map((n) => employee(n, now.sent.length)) }
        : { items: [], entities: [] };
      return route.fulfill({ json: answer });
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await open();
  };
  return {
    page, now, open, reset, grid, pane, close: harness.close,
    rail: () => page.getByRole("navigation", { name: t("dataHealth.rail.label") }),
    act: (field: string, action: string) => grid().getByRole("button", { name: `${field} ${action}` }),
    figure: (key: "overdue" | "week" | "undated") => page.getByRole("button", { name: t(`dataHealth.stat.${key}`), exact: true }),
    save: () => pane().getByRole("button", { name: commitLabel({ kind: "profile", mode: "save" }), exact: true }),
    next: () => pane().getByRole("button", { name: t("dataHealth.pane.next"), exact: true }),
    person: (n: number) => pane().getByRole("link", { name: NAMES[n], exact: true }),
    /** Holds the reads whose address has `part`; the returned call lets them go. */
    hold: (part: string) => {
      let release = () => {};
      now.held.set(part, new Promise<void>((resolve) => { release = () => (now.held.delete(part), resolve()); }));
      return release;
    },
  };
}

export const listed = (count: number) => t("dataHealth.list.view", { people: t("dataHealth.people", { count }) });
export const visaName = () => t("dataHealth.field.residence_missing");
