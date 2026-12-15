// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { authzQuery, myAccessQuery } from "../../../reference/authz/api";
import { certificatesQuery } from "../api/certificates";
import { CardConsole } from "./card-console";

type Detail = components["schemas"]["EmployeeDetail"];

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({
    useParams: () => ({ id: "emp-1" }),
    useSearch: () => ({}),
    useNavigate: () => () => {},
  }),
  useNavigate: () => () => {},
  useRouter: () => ({ routesByPath: new Proxy({}, { get: () => ({ options: {} }) }) }),
  Link: ({ children }: { children: React.ReactNode }) => <bdi data-link>{children}</bdi>,
}));

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console" as const,
}));

beforeAll(() => loadCatalog("ko"));

const detail: Detail = {
  employee: {
    id: "emp-1", person_id: "emp-1", company: "Saeon Precision", name: "Test Employee", employee_number: "99001",
    org_unit_id: null, legal_entity_id: null, workplace_id: null, status: "ACTIVE", home_branch_review_required: false,
    identity_resolution_strategy: "employee_number", identity_resolution_confidence: "high", identity_review_required: false,
    identity_name_only_merge: false, next_event: null, failed_event: null, created_at: "2026-01-01T00:00:00Z", updated_at: "2026-01-01T00:00:00Z",
  },
  classification: {}, allowed_events: [], allowed_scheduled_events: [], warnings: [],
} as unknown as Detail;

/** The card as drawn, with the access and certificate reads in the given states. */
async function card({ access, certs }: { access: "pending" | "ops" | "refused"; certs: "pending" | number }) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [{ feature: "documents", permission: "read" }] }) } as never);
  if (access !== "pending") await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ phase: "OPERATING", is_ops: access === "ops", entries: [] }) } as never);
  if (certs !== "pending") await client.fetchQuery({ ...certificatesQuery("emp-1"), queryFn: async () => ({ items: Array.from({ length: certs }, (_, i) => ({ id: `c${i}` })) }) } as never);
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CardConsole id="emp-1" detail={{ isPending: false, error: null, data: detail, refetch: () => {} }} loading={false} opened="emp-1" />
    </QueryClientProvider>,
  );
  client.clear();
  return html;
}

/** The documents tab as drawn, with the access and certificate reads in the given states. */
async function docsTab(reads: Parameters<typeof card>[0]) {
  const html = await card(reads);
  const nav = html.match(new RegExp(`<nav aria-label="${t("empCard.tabs")}"[^>]*>(.*?)</nav>`))?.[1] ?? "";
  return nav.match(new RegExp(`<bdi data-link="true">${t("empCard.tab.docs")}(.*?)</bdi>`))?.[1];
}

// Drawn only once the certificates answered, the count moved every tab after it 36 px right.
test("the documents tab keeps its count's place while the access or certificates read is out", async () => {
  const slot = /^<span class="[^"]*">(\d*)<\/span>$/;
  expect(await docsTab({ access: "ops", certs: 2 })).toMatch(slot);
  expect((await docsTab({ access: "ops", certs: 2 }))!.match(slot)![1]).toBe("2");
  expect(await docsTab({ access: "ops", certs: "pending" })).toMatch(slot);
  expect(await docsTab({ access: "pending", certs: "pending" })).toMatch(slot);
  // A reader the access read refuses the certificates gets no count at all.
  expect(await docsTab({ access: "refused", certs: "pending" })).toBe("");
});

// Drawn only once the certificates answered, the head's count chip widened its name row, and the card's actions wrapped
// under it, moving the page below.
test("the head keeps the certificate count chip's place while the certificates read is out", async () => {
  const chip = `<span class="chip chip--outline">${t("people.panel.certsCount", { count: 0 })}</span>`;
  const held = new RegExp(`<span class="chip chip--outline [^"]+">${t("people.panel.certsCount", { count: 0 })}</span>`);
  expect(await card({ access: "ops", certs: "pending" })).toMatch(held);
  const answered = await card({ access: "ops", certs: 0 });
  expect(answered).toContain(chip);
  expect(answered).not.toMatch(held);
});
