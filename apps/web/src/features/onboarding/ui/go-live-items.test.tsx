import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { Blockers, Warnings } from "./go-live-items";

// The legal entity names that tell same-named records apart are not this file's subject: none are read.
vi.mock("@tanstack/react-query", async (original) => ({ ...(await original<typeof import("@tanstack/react-query")>()), useQuery: () => ({ data: undefined }) }));
vi.mock("./terms", () => ({ AcceptTerms: () => "accept the terms here" }));

const signedIn = vi.hoisted(() => ({ id: "colleague" }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), signedInId: () => signedIn.id }));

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

test.each(["blocker", "warning"])("a %s that counts people keeps their names behind a closed disclosure that says how many", (kind) => {
  const records = [1, 2].map((i) => ({ kind: "employee", id: `00000000-0000-4000-8000-00000000000${i}`, name: `Person ${i}`, legal_entity_id: "entity" }));
  const line = { code: "people_without_department", count: 2, remedy: "assign_department", records };
  const html = renderToStaticMarkup(<RouterContextProvider router={router}>
    {kind === "blocker" ? <Blockers items={[line]} /> : <Warnings items={[{ ...line, code: "unresolved_departments" }]} />}
  </RouterContextProvider>);
  const people = `<details><summary>${t("setup.golive.people.show", { count: 2 })}</summary>`;
  const at = html.indexOf(people);
  expect(at).toBeGreaterThan(-1);
  const names = html.slice(at, html.indexOf("</details>", at));
  expect(names).toContain("Person 1");
  expect(names).toContain("Person 2");
  expect(html.replace(names, "")).not.toContain("Person 1");
});

test("the open service terms name the owner account to a colleague, and offer the act only to that owner", () => {
  const terms = { code: "terms_not_accepted", count: 0, remedy: "accept_terms", records: [] };
  const row = (owners?: { id: string; name: string }[]) =>
    renderToStaticMarkup(<RouterContextProvider router={router}><Blockers items={[terms]} owners={owners} /></RouterContextProvider>);
  const colleague = row([{ id: "owner", name: "Owner account" }]);
  expect(colleague).toContain("Owner account");
  expect(colleague).toContain(t("setup.terms.ownerOnly"));
  expect(colleague).not.toContain("accept the terms here");
  signedIn.id = "owner";
  expect(row([{ id: "owner", name: "Owner account" }])).toContain("accept the terms here");
});
