// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { modulesQuery } from "../../../reference/onboarding/api";
import { employeeQuery, eventsQuery } from "../api";
import { certificatesQuery } from "../api/certificates";
import { personalFactsQuery, registerFactsQuery, rrnStatusQuery } from "../api/record";
import { RosterConsolePanel } from "./roster-console-panel";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
// Every optional tab and the record's end actions are granted; only whether a read has answered varies.
vi.mock("../../../reference/authz/ui/use-can", () => ({ useMayInvite: () => true, useCan: () => (permission: string) => permission === "user_manage" || permission === "employee_directory_manage" }));
vi.mock("../../../reference/authz/domain/access", async original => ({ ...await original<object>(), accessRefusal: () => null }));
vi.mock("../../../reference/onboarding/domain/modules", async original => ({ ...await original<object>(), moduleReady: () => true }));

beforeAll(() => loadCatalog("ko"));

const detail = {
  employee: { id: "emp-1", person_id: "emp-1", company: "", name: "Ada Kim", employee_number: "E-1", org_unit_id: null, legal_entity_id: null, workplace_id: null, status: "ACTIVE", next_event: null },
  classification: {},
  allowed_events: [],
  allowed_scheduled_events: [],
  warnings: [],
} as unknown as components["schemas"]["EmployeeDetail"];

// The reads that add a row above the record's end actions, answered for a person with an address, a nationality, a
// resident number and a hire on record.
const rows = {
  register: [registerFactsQuery("emp-1"), { address: "1 Hangang-daero" }],
  personal: [personalFactsQuery("emp-1"), { nationality: "KR" }],
  rrn: [rrnStatusQuery("emp-1"), { recorded: true, masked: "900101-1******" }],
  events: [eventsQuery("emp-1"), { items: [{ id: "ev-1", event_type: "ONBOARD", state: "APPLIED", effective_date: "2026-01-02" }] }],
} as const;

async function pane({ modules, certificates, answer = [], person = {}, facts = {} }: { modules: boolean; certificates?: number; answer?: readonly (keyof typeof rows)[]; person?: object; facts?: Partial<Record<keyof typeof rows, object>> }) {
  const client = new QueryClient();
  // Each read answered as the server would, before the pane draws.
  const answered = (query: object, data: unknown) => client.fetchQuery({ ...query, queryFn: async () => data } as never);
  await answered(employeeQuery("emp-1"), { ...detail, ...person });
  await answered(myAccessQuery, {});
  if (modules) await answered(modulesQuery, {});
  if (certificates !== undefined) await answered(certificatesQuery("emp-1"), { items: Array.from({ length: certificates }, (_, n) => ({ id: `c${n}` })) });
  for (const read of answer) {
    const [query, data] = rows[read];
    await answered(query, facts[read] ?? data);
  }
  return renderToStaticMarkup(<QueryClientProvider client={client}><RosterConsolePanel id="emp-1" today="2026-12-01" /></QueryClientProvider>);
}

async function tabs(reads: { modules: boolean; certificates?: number }) {
  const html = await pane(reads);
  return [...html.matchAll(/role="tab"[^>]*>(.*?)<\/div>/g)].map(([, inner]) => inner!.replace(/<span[^>]*><\/span>/, "[ ]").replace(/<[^>]+>/g, ""));
}

// The pane's tabs never move under the pointer: an optional tab waits until the module read that may put attendance
// and pay before it has answered, and the documents count keeps its slot while its read is pending.
test("the record pane's optional tabs come together and keep their count slots", async () => {
  const [basic, history, attendance, payroll, docs, account] = (["basic", "history", "attendance", "payroll", "docs", "account"] as const).map(id => t(`people.panel.tab.${id}`));
  expect(await tabs({ modules: false })).toEqual([basic, history]);
  expect(await tabs({ modules: true })).toEqual([basic, history, attendance, payroll, `${docs}[ ]`, account]);
  expect(await tabs({ modules: true, certificates: 2 })).toEqual([basic, history, attendance, payroll, `${docs}2`, account]);
});

// The end actions sit under the tab body. Drawn while a read that adds a row above them was pending, they moved down
// under a press as the row landed (the register read's pending line once lifted them 16 px as it answered).
test("the record pane draws its end actions once every row above them has landed, and only then", async () => {
  const ends = `aria-label="${t("crud.person.ends")}"`;
  const all = Object.keys(rows) as (keyof typeof rows)[];
  const settled = await pane({ modules: true, certificates: 0, answer: all });
  expect(settled).toContain(ends);
  for (const pending of all) {
    expect(await pane({ modules: true, certificates: 0, answer: all.filter(read => read !== pending) }), `${pending} pending`).not.toContain(ends);
  }
  expect(await pane({ modules: true, answer: all }), "certificates pending").not.toContain(ends);
});

test.each([
  [{}, { sex: "FEMALE" }, "empCard.f.sex"],
  [{ nationality: "KR" }, {}, "import.target.nationality"],
] as const)("the record pane names the one fact it shows, nationality or sex", async (personal, register, label) => {
  const html = await pane({ modules: true, certificates: 0, answer: Object.keys(rows) as (keyof typeof rows)[], facts: { personal, register } });
  const other = label === "empCard.f.sex" ? "import.target.nationality" : "empCard.f.sex";
  expect(html).toContain(t(label));
  expect(html).not.toContain(t(other));
});

test("the record pane shows a phone kept on the person when there is no employment profile", async () => {
  const html = await pane({ modules: true, certificates: 0, answer: Object.keys(rows) as (keyof typeof rows)[], person: { employment: null, pending_employment: null, phone_e164: "010-••••-5678" } });
  expect(html).toContain("010-••••-5678");
});
