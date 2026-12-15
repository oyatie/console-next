import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { Warnings } from "./go-live-items";

// The legal entity names that tell same-named records apart are not this file's subject: none are read.
vi.mock("@tanstack/react-query", async (original) => ({ ...(await original<typeof import("@tanstack/react-query")>()), useQuery: () => ({ data: undefined }) }));

beforeAll(() => loadCatalog("ko"));
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });

test.each([null, "place_people"])("unknown record kinds stay named without a guessed link (%s)", (remedy) => {
  const html = renderToStaticMarkup(<RouterContextProvider router={router}><Warnings items={[{
    code: "future_warning", count: 1, remedy,
    records: [{ kind: "future_kind", id: "record", name: "Visible record", legal_entity_id: "entity" }],
  }]} /></RouterContextProvider>);
  expect(html).toContain("Visible record");
  expect(html).not.toContain("/org/entities/entity");
  expect(html).not.toContain("/people/record");
});

test("a missing department names the gap and opens the bulk remedy", () => {
  const html = renderToStaticMarkup(<RouterContextProvider router={router}><Warnings items={[{
    code: "unresolved_departments", count: 1, remedy: "assign_departments",
    records: [{ kind: "employee", id: "00000000-0000-4000-8000-000000000001", name: "김직원", legal_entity_id: "entity" }],
  }]} /></RouterContextProvider>);
  expect(html).toContain("부서 없음");
  expect(html).toContain("지정");
  expect(html).toContain('href="/people/unplaced"');
  expect(html).not.toContain('href="/people/00000000-0000-4000-8000-000000000001?act=TRANSFER"');
});
