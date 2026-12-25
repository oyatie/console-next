// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { myAccessQuery } from "../../../reference/authz/api";
import { readDelimited } from "../../../lib/pure/sheet-text";
import type { HeldChange } from "../domain/contract";
import { appointmentLines } from "../domain/changes";
import { routeLabel } from "../present";
import { HeldChanges } from "./held-changes";

beforeAll(() => loadCatalog("ko"));

const change = (name: string, field: string, to: string, route: HeldChange["route"], number: string | null = `E-${name}`): HeldChange =>
  ({ source_key: name, name: `Synthetic ${name}`, employee_id: `id-${name}`, employee_number: number, field, from: "Sales", to, route });
const held = [
  change("a", "org_unit", "HQ > Finance", "lifecycle_transfer"),
  change("b", "org_unit", "Legal, Audit", "lifecycle_transfer"),
  change("c", "position", "Manager", "lifecycle_transfer"),
  // Another legal entity is never an appointment, and neither is a place of work or a date.
  change("d", "org_unit", "Ops", "entity_transfer"),
  change("e", "worksite_name", "Plant 2", "lifecycle_transfer"),
  change("f", "contract_end_date", "2028-03-03", "lifecycle"),
  // The appointment sheet reads people by number: without one, the change stays listed.
  change("g", "org_unit", "Ops", "lifecycle_transfer", null),
];

async function drawn(changes: HeldChange[], may: boolean) {
  const client = new QueryClient();
  await client.prefetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [], decisions: { bulk_appointment: may } }) as never });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><HeldChanges changes={changes} /></QueryClientProvider></RouterContextProvider>);
}

test("a held department and a held title become the lines the bulk appointment reads, one person a line", () => {
  const rows = (kind: "TRANSFER" | "PROMOTE") => readDelimited(appointmentLines(held, kind).paste, { delimiter: "mixed" });
  const [header, ...people] = rows("TRANSFER");
  // The first line names the columns: a number with no digit in it would otherwise be read as the header.
  expect(header!.join("")).not.toMatch(/\d/);
  expect(people).toEqual([["E-a", "HQ › Finance", "Synthetic a"], ["E-b", "Legal, Audit", "Synthetic b"]]);
  expect(rows("PROMOTE").slice(1)).toEqual([["E-c", "Manager", "Synthetic c"]]);
  expect(appointmentLines(held, "TRANSFER").count).toBe(2);
});

test("the result names every held change, links the person and offers the appointments it can draft", async () => {
  const all = await drawn(held, true);
  expect(all).toContain(t("import.done.held", { count: 7 }));
  expect(all).toContain(routeLabel("lifecycle_transfer"));
  expect(all).toContain("Sales → HQ &gt; Finance");
  expect(all).toContain('href="/people/id-a"');
  expect(all).toContain(t("importChanges.order.TRANSFER", { n: 2 }));
  expect(all).toContain(t("importChanges.order.PROMOTE", { n: 1 }));
  // Nothing to draft, or nobody who may: the list alone.
  expect(await drawn(held.slice(3), true)).not.toContain("<button");
  expect(await drawn(held, false)).not.toContain("<button");
  expect(await drawn([], true)).toBe("");
});

test("each date that was answered to be no exit is listed apart from the tasks, with its person, its own heading and the date", async () => {
  const date = (from: string, to: string) => ({ ...change("a", "exit_date", to, "not_exit"), from });
  const out = await drawn([date("Insurance ended", "2026-03-31"), date("Contract end", "2026-12-31")], false);
  const cells = [...out.matchAll(/<tr[^>]*>(.*?)<\/tr>/g)].slice(1).map((line) => [...line[1]!.matchAll(/<td[^>]*>(.*?)<\/td>/g)].map((cell) => cell[1]!.replace(/<[^>]*>/g, "")));
  const listed = (heading: string, day: string) => ["Synthetic a", heading, `${t("import.rows.blank")} → ${fmtDate(day)}`, routeLabel("not_exit")];
  expect(cells).toEqual([listed("Insurance ended", "2026-03-31"), listed("Contract end", "2026-12-31")]);
  expect(out).toContain('id="import-held-exits"');
  expect(out).not.toContain('id="import-held"');
});

test("a held value that is never sent here is a dash, not a blank", async () => {
  const out = await drawn([{ ...change("a", "address", "", "own_record"), from: null, to: null }], false);
  expect(out).toContain("— → —");
  expect(out).toContain(routeLabel("own_record"));
  expect(out).not.toContain(t("import.rows.blank"));
});
