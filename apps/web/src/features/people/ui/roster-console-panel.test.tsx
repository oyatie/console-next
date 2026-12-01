// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { modulesQuery } from "../../../reference/onboarding/api";
import { employeeQuery } from "../api";
import { certificatesQuery } from "../api/certificates";
import { registerFactsQuery } from "../api/record";
import { RosterConsolePanel } from "./roster-console-panel";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
}));
// Every optional tab and the record's end actions are granted; only whether a read has answered varies.
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => (permission: string) => permission === "user_manage" || permission === "employee_directory_manage" }));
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

async function pane({ modules, certificates, register }: { modules: boolean; certificates?: number; register?: boolean }) {
  const client = new QueryClient();
  // Each read answered as the server would, before the pane draws.
  const answered = (query: object, data: unknown) => client.fetchQuery({ ...query, queryFn: async () => data } as never);
  await answered(employeeQuery("emp-1"), detail);
  await answered(myAccessQuery, {});
  if (modules) await answered(modulesQuery, {});
  if (certificates !== undefined) await answered(certificatesQuery("emp-1"), { items: Array.from({ length: certificates }, (_, n) => ({ id: `c${n}` })) });
  if (register) await answered(registerFactsQuery("emp-1"), {});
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

// The end actions stay where they are drawn: nothing above them grows or shrinks when the register read answers.
test("the record pane's end actions keep their place while the register read is pending", async () => {
  const ends = `<nav class="row" aria-label="${t("crud.person.ends")}"`;
  const above = (html: string) => {
    expect(html).toContain(ends);
    return html.slice(0, html.indexOf(ends));
  };
  expect(above(await pane({ modules: true }))).toBe(above(await pane({ modules: true, register: true })));
});
