// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { onlineManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery, type AccessEffective } from "../reference/authz/api";
import { requirementText } from "../reference/authz/present";
import { AccessGate } from "../reference/authz/ui/access-gate";
import { OrgScreen } from "./org-screen";

vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => ({ act: "wp-create" }) }),
  Link: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock("../features/structure/ui/structure-page", () => ({ StructurePage: () => <div data-page /> }));

beforeAll(() => loadCatalog("ko"));
afterEach(() => onlineManager.setOnline(true));

const grants = (level: "view" | "edit") => ({
  is_ops: false, entries: [{ grant_id: "grant", role_name_ko: "held", domain: "org", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } }],
}) as AccessEffective;

// The page under its route's own gate, as the route guard composes it, with a workplace sheet named in the address.
async function render(level: "view" | "edit", online = true) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => grants(level) });
  onlineManager.setOnline(online);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}><AccessGate domain="org" level="view" layout="list"><OrgScreen /></AccessGate></QueryClientProvider>,
  );
}

test("offline, a page with a workplace sheet says so once, as the page without one does", async () => {
  const html = await render("edit", false);
  expect(html).toContain("data-page");
  expect(html.split(t("common.read.offline")).length - 1).toBe(1);
});

test("without the edit grant, a workplace sheet's page is refused in its place", async () => {
  const html = await render("view");
  expect(html).not.toContain("data-page");
  expect(html).toContain(requirementText({ domain: "org", level: "edit" }));
});
