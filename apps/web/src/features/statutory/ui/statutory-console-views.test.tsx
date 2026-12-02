// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { filingsQuery, type FilingTask } from "../../../reference/statutory/api";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { StatutoryConsole } from "./statutory-console";

const search: { filing?: string } = {};

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useSearch: () => search,
  useNavigate: () => () => {},
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
// A static render reads the Classic look by default; these screens are the Console look's.
vi.mock("../../../experience/dom", async original => ({ ...await original<object>(), useActiveExperienceId: () => "console" }));
vi.mock("../../../ui/patterns/list-record", () => ({ ListRecord: ({ views, record }: ListRecordProps) => <header>{views}{record ? <aside data-record="" /> : null}</header> }));

beforeAll(() => loadCatalog("ko"));

// The pending view keeps its count's room while the filings read is pending (on arrival, a linked filing included), so the
// filters beside it never slide when the count lands.
test("the pending view holds its count slot until the filings answer", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><StatutoryConsole baseline={() => null} /></QueryClientProvider>);
  const views = [...html.matchAll(/<button[^>]*aria-pressed[^>]*>(.*?)<\/button>/g)].map(([, inner]) => inner!);
  expect(views).toHaveLength(2);
  expect(views[0]).toContain('class="btn__count"');
});

// A linked filing (from a person's trail, `?filing=`) opens its pane in the same render its row first appears in: a
// pane opened a frame later narrows a list already drawn wide, and every column slides under the reader.
test("a linked filing's pane is open in the first render its read answers", async () => {
  const task = filingTask as FilingTask & { filing_obligation_id: string };
  search.filing = task.filing_obligation_id;
  const client = new QueryClient();
  await client.fetchQuery({ ...filingsQuery({ filing_id: task.filing_obligation_id, search: "" }), queryFn: async () => ({ items: [task], pending: 1 }) });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><StatutoryConsole baseline={() => null} /></QueryClientProvider>);
  delete search.filing;
  expect(html).toContain("data-record");
});

// A filing under legal review is not one to act on from a link: arriving at it opens no pane.
test("a linked filing under legal review opens no pane", async () => {
  const task = { ...filingTask, state: "LEGAL_REVIEW" } as FilingTask & { filing_obligation_id: string };
  search.filing = task.filing_obligation_id;
  const client = new QueryClient();
  await client.fetchQuery({ ...filingsQuery({ filing_id: task.filing_obligation_id, search: "" }), queryFn: async () => ({ items: [task], pending: 1 }) });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><StatutoryConsole baseline={() => null} /></QueryClientProvider>);
  delete search.filing;
  expect(html).not.toContain("data-record");
});
