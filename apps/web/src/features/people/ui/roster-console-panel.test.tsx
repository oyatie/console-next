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
import { RosterConsolePanel } from "./roster-console-panel";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
}));
// Every optional tab is granted; only whether its read has answered varies.
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => (permission: string) => permission === "user_manage" }));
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

function tabs({ modules, certificates }: { modules: boolean; certificates?: number }) {
  const client = new QueryClient();
  client.setQueryData(employeeQuery("emp-1").queryKey, detail);
  client.setQueryData(myAccessQuery.queryKey, {});
  if (modules) client.setQueryData(modulesQuery.queryKey, {});
  if (certificates !== undefined) client.setQueryData(certificatesQuery("emp-1").queryKey, { items: Array.from({ length: certificates }, (_, n) => ({ id: `c${n}` })) });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RosterConsolePanel id="emp-1" today="2026-12-01" /></QueryClientProvider>);
  return [...html.matchAll(/role="tab"[^>]*>(.*?)<\/div>/g)].map(([, inner]) => inner!.replace(/<span[^>]*><\/span>/, "[ ]").replace(/<[^>]+>/g, ""));
}

// The pane's tabs never move under the pointer: an optional tab waits until the module read that may put attendance
// and pay before it has answered, and the documents count keeps its slot while its read is pending.
test("the record pane's optional tabs come together and keep their count slots", () => {
  const [basic, history, attendance, payroll, docs, account] = (["basic", "history", "attendance", "payroll", "docs", "account"] as const).map(id => t(`people.panel.tab.${id}`));
  expect(tabs({ modules: false })).toEqual([basic, history]);
  expect(tabs({ modules: true })).toEqual([basic, history, attendance, payroll, `${docs}[ ]`, account]);
  expect(tabs({ modules: true, certificates: 2 })).toEqual([basic, history, attendance, payroll, `${docs}2`, account]);
});
