// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { StatutoryConsole } from "./statutory-console";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useSearch: () => ({}),
  useNavigate: () => () => {},
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
vi.mock("../../../ui/patterns/pattern-shell", async original => ({
  ...await original<object>(),
  ExperienceSwitch: ({ children }: { children: () => ReactNode }) => <>{children()}</>,
}));
vi.mock("../../../ui/patterns/list-record", () => ({ ListRecord: ({ views }: ListRecordProps) => <header>{views}</header> }));

beforeAll(() => loadCatalog("ko"));

// The pending view keeps its count's room while the filings read is pending (on arrival, a linked filing included), so the
// filters beside it never slide when the count lands.
test("the pending view holds its count slot until the filings answer", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><StatutoryConsole baseline={() => null} /></QueryClientProvider>);
  const views = [...html.matchAll(/<button[^>]*aria-pressed[^>]*>(.*?)<\/button>/g)].map(([, inner]) => inner!);
  expect(views).toHaveLength(2);
  expect(views[0]).toContain('class="btn__count"');
});
