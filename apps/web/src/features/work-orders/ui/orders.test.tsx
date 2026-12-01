// SPDX-License-Identifier: LicenseRef-Proprietary
// oxlint-disable react/forbid-elements -- The router mock keeps the row's link as the anchor a person opens.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { ordersQuery } from "../api/queries";
import { WorkOrders } from "./orders";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
  Link: ({ children, to, params }: { children: ReactNode; to: string; params: Record<string, string> }) => <a href={Object.entries(params).reduce((path, [k, v]) => path.replace(`$${k}`, v), to)}>{children}</a>,
}));

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console" as const,
}));

beforeAll(() => loadCatalog("ko"));

// A row opens its order from the row, and its number is a link to it: the address a person can open in a new tab,
// copy or bookmark.
test("each order's number links to the order", async () => {
  const client = new QueryClient();
  const order = { id: "order-1", request_no: "WO-2026-0001", equipment: { equipment_no: "EQ-0001" }, site: { name: "Synthetic site" }, priority: "NORMAL", status: "OPEN" };
  await client.fetchQuery({ ...ordersQuery(0, false), queryFn: async () => ({ items: [order], total: 1 }) });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><WorkOrders /></QueryClientProvider>);
  expect(html).toMatch(/<a href="\/work-orders\/order-1">WO-2026-0001<\/a>/);
});
