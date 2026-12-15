// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ApiError } from "../api";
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
const item = (name: string, rows: number): ReviewItem => ({
  id: `unit_map#${name}`, reason: "unit_to_create", blocking: false, sheet: "Roster", row: 6, field: "org_unit", value: name, rows,
  workplace_id: SITE, resolution: { decision: "unit_map", key: name, choices: [] },
});
const dry = { review: { count: 2, blocking: 0, items: [item("Synthetic Team", 2), item("Synthetic Crew Team", 1)] } } as unknown as ImportDryRun;

test("the departments are created at the file's workplace in one batch, then the file is checked again", () => {
  const answered: unknown[] = [];
  const html = renderToStaticMarkup(<NewDepartments dry={dry} picks={initialPicks()} busy={false} onResolve={(c) => answered.push(c)} />);
  expect(html).toContain(t("importReview.newUnits.title", { count: 2 }));
  expect(html).toContain(`<caption class="sr-only">${t("importReview.newUnits.list")}</caption>`);
  expect(html).toMatch(new RegExp(`<th[^>]*>${t("importReview.newUnits.col.name")}</th>.*<th[^>]*>${t("importReview.newUnits.col.people")}</th>`));
  expect(html).toMatch(/<td[^>]*>Synthetic Team<\/td><td[^>]*>2<\/td>/);
  expect(html).not.toContain("<li");
  expect(html).toContain(t("importReview.newUnits.create", { count: 2 }));
  command.options.run!(undefined, "key-1");
  expect(batches.calls).toEqual([["key-1", [{ op: "CREATE", name: "Synthetic Team", workplace_id: SITE }, { op: "CREATE", name: "Synthetic Crew Team", workplace_id: SITE }]]]);
  const heading = { focus: vi.fn() };
  vi.stubGlobal("document", { getElementById: (id: string) => (id === "import-dry" ? heading : null) });
  command.options.onSuccess!();
  vi.unstubAllGlobals();
  expect(heading.focus).toHaveBeenCalled();
  expect(answered).toEqual([initialPicks()]);
});

test("after go-live the list links to the org chart and still lets the people in without a department", () => {
  command.error = new ApiError(409, "phase_not_setup", "after go-live");
  const html = renderToStaticMarkup(<NewDepartments dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} />);
  expect(html).not.toContain(t("importReview.newUnits.create", { count: 2 }));
  expect(html).toContain('data-to="/org"');
  expect(html).toContain(t("importReview.newUnits.without"));
  expect(html).toContain(t("importReview.checkAgain"));
});

test("nothing shows when the file names no department to create", () => {
  const none = { review: { count: 0, blocking: 0, items: [] } } as unknown as ImportDryRun;
  expect(renderToStaticMarkup(<NewDepartments dry={none} picks={initialPicks()} busy={false} onResolve={() => undefined} />)).toBe("");
});
