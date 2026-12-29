// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { authzQuery, myAccessQuery } from "../../../reference/authz/api";
import type { MenuEntry } from "../../../ui/menu/menu-button";
import { CardConsole } from "./card-console";

type Detail = components["schemas"]["EmployeeDetail"];

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useParams: () => ({ id: "emp-1" }), useSearch: () => ({}), useNavigate: () => () => {} }),
  useNavigate: () => () => {},
  useRouter: () => ({ routesByPath: new Proxy({}, { get: () => ({ options: {} }) }) }),
  Link: ({ children }: { children: React.ReactNode }) => <bdi data-link>{children}</bdi>,
}));
vi.mock("../../../experience/dom", async original => ({ ...await original<typeof import("../../../experience/dom")>(), useActiveExperienceId: () => "console" as const }));
vi.mock("../../../ui/menu/menu-button", () => ({ MenuButton: ({ label, items }: { label: string; items: MenuEntry[] }) => <menu aria-label={label}>{items.map(i => i.id).join(" ")}</menu> }));
beforeAll(() => loadCatalog("ko"));

/** What the card of an active person offers to record, for a reader whose right to edit covers `scope`. */
async function offered(legal_entity_id: string | null, allowed: string[], scope = "TENANT") {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  const answer = (query: object, data: object) => client.fetchQuery({ ...query, queryFn: async () => data } as never);
  await answer(authzQuery, { capabilities: [{ feature: "employee_directory_manage", permission: "allow", scoped: true }] });
  await answer(myAccessQuery, { phase: "OPERATING", is_ops: false, entries: [{ grant_id: "g", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: scope } }] });
  const detail = {
    employee: { id: "emp-1", name: "Test Employee", status: "ACTIVE", legal_entity_id, updated_at: "2026-01-01T00:00:00Z" },
    classification: {}, allowed_events: allowed.map(event_type => ({ event_type, required_signoffs: [] })), allowed_scheduled_events: [], warnings: [],
  } as unknown as Detail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CardConsole id="emp-1" detail={{ isPending: false, error: null, data: detail, refetch: () => {} }} loading={false} opened="emp-1" />
    </QueryClientProvider>,
  );
  client.clear();
  return html.split(`<menu aria-label="${t("empCard.verb.act")}">`)[1]?.split("</menu>")[0]?.split(" ") ?? [];
}

test("somebody without a legal entity is offered their placement first, where they may be transferred", async () => {
  expect((await offered(null, ["TRANSFER"])).slice(0, 2)).toEqual(["unplaced", "TRANSFER"]);
  expect(await offered(null, [])).not.toContain("unplaced");
  expect((await offered("entity", ["TRANSFER"]))[0]).toBe("TRANSFER");
});

test("whoever holds a department or a place of work only is not sent to the page they cannot open", async () => {
  for (const scope of ["ORG_UNIT", "WORKPLACE"]) expect((await offered(null, ["TRANSFER"], scope))[0]).toBe("TRANSFER");
});
