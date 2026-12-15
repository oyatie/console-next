// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactElement } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ApiError } from "../api";
import { entitiesRef } from "../../../reference/entity/api";
import { NewDepartments } from "./new-departments";

const command = vi.hoisted(() => ({ options: {} as { run?: (input: undefined, key: string) => unknown; onSuccess?: () => void }, error: null as unknown }));
const batches = vi.hoisted(() => ({ calls: [] as unknown[][] }));
vi.mock("../../../lib/react/command", async (actual) => ({ ...(await actual<object>()), useCommand: (options: typeof command.options) => {
  command.options = options;
  return { isPending: false, error: command.error, mutate: vi.fn() };
} }));
vi.mock("../../../reference/org/api", () => ({ STRUCTURE_READS: [], applySetup: (...args: unknown[]) => batches.calls.push(args) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: unknown }) => <span data-to={to}>{children as string}</span> }));
beforeAll(() => loadCatalog("en"));
beforeEach(() => { command.error = null; batches.calls = []; });

const SITE = "00000000-0000-4000-8000-000000000001";
const PLANT = "00000000-0000-4000-8000-000000000002";
const item = (name: string, rows: number, at = SITE): ReviewItem => ({
  id: `unit_map#${name}@${at}`, reason: "unit_to_create", blocking: false, sheet: "Roster", row: 6, field: "org_unit", value: name, rows,
  workplace_id: at, resolution: { decision: "unit_map", key: `${at}/${name}`, choices: [] },
});
const dry = { review: { count: 3, blocking: 0, items: [item("Synthetic Team", 2), item("Synthetic Crew Team", 1), item("Synthetic Team", 1, PLANT)] } } as unknown as ImportDryRun;
const workplace = (id: string, name: string) => ({ id, closed_on: null, current: { name } });
const entities = { items: [{ id: "e", current: { name: "Synthetic Entity" }, workplaces: [workplace(SITE, "Synthetic Site"), workplace(PLANT, "Synthetic Plant")] }] };
/** Static markup with the tenant's legal entities already read. */
const render = (ui: ReactElement) => {
  const client = new QueryClient();
  client.setQueryData(entitiesRef.queryKey, entities);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
};

test("the departments are created at each row's own workplace in one batch, then the file is checked again", () => {
  const answered: unknown[] = [];
  const html = render(<NewDepartments dry={dry} picks={initialPicks()} busy={false} onResolve={(c) => answered.push(c)} />);
  expect(html).toContain(t("importReview.newUnits.title", { count: 3 }));
  expect(html).toContain(`<caption class="sr-only">${t("importReview.newUnits.list")}</caption>`);
  expect(html).toMatch(new RegExp(`<th[^>]*>${t("importReview.newUnits.col.name")}</th><th[^>]*>${t("importReview.newUnits.col.workplace")}</th><th[^>]*>${t("importReview.newUnits.col.people")}</th>`));
  // One name new at two workplaces is two departments, each said with its own workplace.
  expect(html).toMatch(/<td[^>]*>Synthetic Team<\/td><td[^>]*>Synthetic Site · Synthetic Entity<\/td><td[^>]*>2<\/td>/);
  expect(html).toMatch(/<td[^>]*>Synthetic Team<\/td><td[^>]*>Synthetic Plant · Synthetic Entity<\/td><td[^>]*>1<\/td>/);
  expect(html).not.toContain("<li");
  expect(html).toContain(t("importReview.newUnits.create", { count: 3 }));
  command.options.run!(undefined, "key-1");
  expect(batches.calls).toEqual([["key-1", [
    { op: "CREATE", name: "Synthetic Team", workplace_id: SITE },
    { op: "CREATE", name: "Synthetic Crew Team", workplace_id: SITE },
    { op: "CREATE", name: "Synthetic Team", workplace_id: PLANT },
  ]]]);
  const heading = { focus: vi.fn() };
  vi.stubGlobal("document", { getElementById: (id: string) => (id === "import-dry" ? heading : null) });
  command.options.onSuccess!();
  vi.unstubAllGlobals();
  expect(heading.focus).toHaveBeenCalled();
  expect(answered).toEqual([initialPicks()]);
});

test("after go-live the list links to the org chart and still lets the people in without a department", () => {
  command.error = new ApiError(409, "phase_not_setup", "after go-live");
  const html = render(<NewDepartments dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} />);
  expect(html).not.toContain(t("importReview.newUnits.create", { count: 3 }));
  expect(html).toContain('data-to="/org"');
  expect(html).toContain(t("importReview.newUnits.without"));
  expect(html).toContain(t("importReview.checkAgain"));
});

test("nothing shows when the file names no department to create", () => {
  const none = { review: { count: 0, blocking: 0, items: [] } } as unknown as ImportDryRun;
  expect(render(<NewDepartments dry={none} picks={initialPicks()} busy={false} onResolve={() => undefined} />)).toBe("");
});

test("one name at one workplace is created once, however many questions led to it", () => {
  const twice = { ...item("Synthetic Team", 1), id: "unit_map#other", resolution: { decision: "unit_map", key: `other/${SITE}/Synthetic Team`, choices: [] } } as ReviewItem;
  const both = { review: { count: 4, blocking: 0, items: [...dry.review.items, twice] } } as unknown as ImportDryRun;
  render(<NewDepartments dry={both} picks={initialPicks()} busy={false} onResolve={() => undefined} />);
  command.options.run!(undefined, "key-2");
  expect(batches.calls[0]![1]).toHaveLength(3);
});
