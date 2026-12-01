// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { exitCaseCountsQuery } from "../api";
import { ExitCaseListContent } from "./exit-list";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({}),
  useNavigate: () => () => {},
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
// A static render reads the Classic look by default; these screens are the Console look's.
vi.mock("../../../experience/dom", async original => ({ ...await original<object>(), useActiveExperienceId: () => "console" }));
vi.mock("../../../ui/patterns/list-record", () => ({ ListRecord: ({ views }: ListRecordProps) => <header>{views}</header> }));

beforeAll(() => loadCatalog("ko"));

const chips = async (counts?: Record<string, number>) => {
  const client = new QueryClient();
  if (counts) await client.fetchQuery({ ...exitCaseCountsQuery(""), queryFn: async () => counts as never });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><ExitCaseListContent onStatus={() => {}} /></QueryClientProvider>);
  return [...html.matchAll(/<button[^>]*aria-pressed[^>]*>(.*?)<\/button>/g)].map(([, inner]) => inner!);
};

// Each status chip keeps its count's room while the counts read is pending (on arrival and after each search), so
// the chips beside it never slide when the counts land.
test("the exit status chips hold their count slots until the counts answer", async () => {
  const pending = await chips();
  expect(pending.length).toBeGreaterThan(1);
  for (const chip of pending) expect(chip).toContain('<span class="btn__count"></span>');
  const zero = { all: 0, open: 0, closed: 0, reported: 0, hr_confirmed: 0, hq_confirmed: 0, settlement_ready: 0, approval_drafted: 0 };
  for (const chip of await chips(zero)) expect(chip).toContain('<span class="btn__count">0</span>');
});
