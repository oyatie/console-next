// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { useQuery } from "@tanstack/react-query";
import { LongTable } from "../../../ui/long-table/long-table";
import { RosterTable } from "./roster-table";

type Employee = components["schemas"]["Employee"] & { custom_fields?: Record<string, string> };

const toggleState = vi.hoisted(() => ({ customFields: false }));
const entityState = vi.hoisted(() => ({ current: undefined as { name: string; display_name?: string } | undefined }));

vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => (name === "hr-custom-fields" ? toggleState.customFields : false),
}));
vi.mock("@tanstack/react-query", () => ({
  useQuery: vi.fn((options: object) => {
    if (JSON.stringify(options).includes("/roster-fields")) {
      return { data: { items: [{ id: "cf-1", label: "Badge", active: true }] } };
    }
    return { data: { items: [{ id: "entity", current: entityState.current, workplaces: [{ id: "workplace", current: { name: "본사" } }] }] } };
  }),
}));
vi.mock("../../../ui/long-table/long-table", () => ({ LongTable: vi.fn(({ rows, columns }: Parameters<typeof LongTable<Employee>>[0]) => <>{rows.map((e) => <div key={e.id}>{columns.find((c) => c.id === "unit")?.cell(e)}</div>)}</>) }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  toggleState.customFields = false;
  entityState.current = undefined;
  vi.mocked(useQuery).mockClear();
  vi.mocked(LongTable).mockClear();
});

test.each([true, false])("placement comes from the workplace, even without a department (placed: %s)", (placed) => {
  const employee = { id: "person", name: "직원", legal_entity_id: "entity", workplace_id: placed ? "workplace" : null, org_unit: null, org_unit_id: null } as Employee;
  const html = renderToStaticMarkup(<RosterTable soonDays={60} rows={[employee]} today="2026-10-25" shown={["unit"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} />);
  expect(vi.mocked(useQuery).mock.calls.slice(-2).map(([options]) => options.enabled)).toEqual([false, true]);
  expect(html).toContain(placed ? "본사 · 사업장 직속" : "미배치");
  expect(html).not.toContain(placed ? "미배치" : "본사");
});

test.each([false, true])("the table reads reference catalogs only for linked employees (%s)", linked => {
  const employee = { id: "person", company: "imported", legal_entity_id: linked ? "entity" : null, workplace_id: linked ? "workplace" : null, org_unit_id: linked ? "unit" : null } as Employee;
  renderToStaticMarkup(<RosterTable rows={[employee]} today="2026-10-25" shown={["entity", "unit"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} />);
  expect(vi.mocked(useQuery).mock.calls.slice(-2).map(([options]) => options.enabled)).toEqual([linked, linked]);
});

test.each([false, true])("only server-supported columns sort, including the exited roster (%s)", exited => {
  const onSort = vi.fn();
  renderToStaticMarkup(<RosterTable soonDays={60} rows={[]} today="2026-10-25" exited={exited} shown={["unit", "hired", "type"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} sort="-employee_number" onSort={onSort} />);
  const props = vi.mocked(LongTable).mock.calls.at(-1)![0];
  expect(props.sortDescriptor).toEqual({ column: "number", direction: "descending" });
  expect(props.columns.filter(c => c.allowsSorting).map(c => c.id)).toEqual(exited ? ["number", "name", "unit"] : ["number", "name", "unit", "hired"]);
  for (const [column, key] of [["unit", "org_unit"], ["name", "name"], ["number", "employee_number"], ["hired", "hire_date"]]) {
    props.onSortChange!({ column: column!, direction: "ascending" });
    expect(onSort).toHaveBeenLastCalledWith(key);
    props.onSortChange!({ column: column!, direction: "descending" });
    expect(onSort).toHaveBeenLastCalledWith(`-${key}`);
  }
  onSort.mockClear();
  props.onSortChange!({ column: "type", direction: "ascending" });
  expect(onSort).not.toHaveBeenCalled();
});

test("a roster without a sort handler offers no sortable columns", () => {
  renderToStaticMarkup(<RosterTable soonDays={60} rows={[]} today="2026-10-25" shown={["unit", "hired", "type"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} />);
  const props = vi.mocked(LongTable).mock.calls.at(-1)![0];
  expect(props.columns.filter(column => column.allowsSorting)).toEqual([]);
  expect(props.sortDescriptor).toBeUndefined();
  expect(props.onSortChange).toBeUndefined();
});

test.each([false, true])("hr-custom-fields toggle gates roster-fields query and custom columns (consoleMode: %s)", (consoleMode) => {
  const employee = { id: "person", name: "Alice", legal_entity_id: null, workplace_id: null, org_unit: null, org_unit_id: null, custom_fields: { "cf-1": "B-101" } } as unknown as Employee;

  toggleState.customFields = false;
  renderToStaticMarkup(<RosterTable rows={[employee]} today="2026-10-25" shown={["unit"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} consoleMode={consoleMode} />);
  const offFieldCall = vi.mocked(useQuery).mock.calls.find(([options]) => JSON.stringify(options).includes("/roster-fields"));
  expect(offFieldCall?.[0].enabled).toBe(false);
  const offColumns = vi.mocked(LongTable).mock.calls.at(-1)![0].columns;
  expect(offColumns.some(col => col.id.startsWith("rf:"))).toBe(false);

  vi.mocked(useQuery).mockClear();
  toggleState.customFields = true;
  renderToStaticMarkup(<RosterTable rows={[employee]} today="2026-10-25" shown={["unit"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} consoleMode={consoleMode} />);
  const onFieldCall = vi.mocked(useQuery).mock.calls.find(([options]) => JSON.stringify(options).includes("/roster-fields"));
  expect(onFieldCall?.[0].enabled).toBe(true);
  const onColumns = vi.mocked(LongTable).mock.calls.at(-1)![0].columns;
  const customCol = onColumns.find(col => col.id === "rf:cf-1");
  expect(customCol?.header).toBe("Badge");
  expect(renderToStaticMarkup(<>{customCol?.cell(employee)}</>)).toContain("B-101");
});

const consoleColumns = (rows: Employee[], extra: Partial<Parameters<typeof RosterTable>[0]> = {}) => {
  renderToStaticMarkup(<RosterTable consoleMode rows={rows} today="2026-10-25" shown={["entity", "unit", "position", "type", "hired", "status"]} density="compact" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} {...extra} />);
  return vi.mocked(LongTable).mock.calls.at(-1)![0].columns;
};
const cellOf = (columns: ReturnType<typeof consoleColumns>, id: string, e: Employee) => renderToStaticMarkup(<>{columns.find(c => c.id === id)!.cell(e)}</>);
const text = (html: string) => html.replace(/<[^>]+>/g, "");
const TITLES = ["position", "role", "grade"];

test("the title, position-kind and grade columns each read their own field, so a position kind alone never shifts under the title", () => {
  const full = { id: "full", name: "A", grade_label: "G3", job_title_label: "Manager", position_kind_label: "Lead", position: "Staff" } as Employee;
  const leadOnly = { id: "lead", name: "B", position_kind_label: "Lead", position: "Lead" } as Employee;
  const none = { id: "none", name: "C" } as Employee;
  const columns = consoleColumns([full, leadOnly, none]);
  expect(columns.filter(c => TITLES.includes(c.id)).map(c => [c.id, c.header])).toEqual([
    ["position", t("enum.jobTitleKind.TITLE")], ["role", t("enum.jobTitleKind.POSITION")], ["grade", t("enum.jobTitleKind.GRADE")],
  ]);
  expect(TITLES.map(id => text(cellOf(columns, id, full)))).toEqual(["Manager", "Lead", "G3"]);
  // The free-text twin is the server's to resolve: the list shows the labels it sends, nothing parsed from `position`.
  expect(TITLES.map(id => text(cellOf(columns, id, leadOnly)))).toEqual(["", "Lead", ""]);
  expect(TITLES.map(id => text(cellOf(columns, id, none)))).toEqual(["", "", ""]);
});

test("a missing employment type is muted like every other empty cell, never a link or accent colour", () => {
  const e = { id: "x", name: "A", hire_date: null, employment_type: null } as unknown as Employee;
  const columns = consoleColumns([e]);
  const missing = cellOf(columns, "type", e);
  expect(text(missing)).toBe(t("roster.type.missing"));
  const classOf = (html: string) => /class="([^"]*)"/.exec(html)?.[1];
  expect(classOf(missing)).toBe(classOf(cellOf(columns, "hired", e)));
  expect(text(cellOf(columns, "hired", e))).toBe("—");
});

test("the legal-entity column drops out while the list is scoped to one entity, its workplace or a department", () => {
  const e = { id: "x", name: "A" } as Employee;
  expect(consoleColumns([e]).some(c => c.id === "entity")).toBe(true);
  for (const unit of ["le:entity", "wp:workplace", "unit-id"]) expect(consoleColumns([e], { scope: unit }).some(c => c.id === "entity"), unit).toBe(false);
});

test("names keep a fixed width; the placement is the one column that takes the rest", () => {
  const columns = consoleColumns([{ id: "x", name: "A" } as Employee]);
  const flexible = columns.filter(c => typeof c.width === "string" || c.width === undefined).map(c => c.id);
  expect(flexible).toEqual(["unit"]);
  expect(columns.find(c => c.id === "name")!.width).toEqual(columns.find(c => c.id === "name")!.minWidth);
});

test("with the record open beside the list, the entity and grade give way so the rest still fits", () => {
  const e = { id: "x", name: "A" } as Employee;
  const ids = consoleColumns([e], { activeRowId: "x" }).map(c => c.id);
  expect(ids).not.toContain("entity");
  expect(ids).not.toContain("grade");
  expect(ids).toEqual(expect.arrayContaining(["name", "number", "unit", "position", "role", "type", "hired", "status"]));
});

test("a legal entity's name too long for its column ends in an ellipsis and keeps the whole name in its tooltip", () => {
  entityState.current = { name: "Journey Holdings Incorporated", display_name: "Journey" };
  const e = { id: "x", name: "A", legal_entity_id: "entity" } as Employee;
  const cell = cellOf(consoleColumns([e]), "entity", e);
  // One text item, so the cell's ellipsis rule applies to it (the long-table cell styles its bdi child).
  expect(cell.startsWith("<bdi")).toBe(true);
  expect(/title="([^"]*)"/.exec(cell)?.[1]).toBe(text(cell));
});
