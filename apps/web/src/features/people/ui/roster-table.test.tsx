// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog } from "@console/i18n";
import type { components } from "@console/api/schema";
import { useQuery } from "@tanstack/react-query";
import { LongTable } from "../../../ui/long-table/long-table";
import { RosterTable } from "./roster-table";

type Employee = components["schemas"]["Employee"] & { custom_fields?: Record<string, string> };

const toggleState = vi.hoisted(() => ({ customFields: false }));

vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => (name === "hr-custom-fields" ? toggleState.customFields : false),
}));
vi.mock("@tanstack/react-query", () => ({
  useQuery: vi.fn((options: { queryKey?: readonly unknown[] }) => {
    const key = String(options.queryKey?.[0] ?? "");
    if (key.includes("/roster-fields")) {
      return { data: { items: [{ id: "cf-1", label: "Badge", active: true }] } };
    }
    return { data: { items: [{ id: "entity", workplaces: [{ id: "workplace", current: { name: "본사" } }] }] } };
  }),
}));
vi.mock("../../../ui/long-table/long-table", () => ({ LongTable: vi.fn(({ rows, columns }: Parameters<typeof LongTable<Employee>>[0]) => <>{rows.map((e) => <div key={e.id}>{columns.find((c) => c.id === "unit")?.cell(e)}</div>)}</>) }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  toggleState.customFields = false;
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
  const offFieldCall = vi.mocked(useQuery).mock.calls.find(([options]) => String(options.queryKey?.[0] ?? "").includes("/roster-fields"));
  expect(offFieldCall?.[0].enabled).toBe(false);
  const offColumns = vi.mocked(LongTable).mock.calls.at(-1)![0].columns;
  expect(offColumns.some(col => col.id.startsWith("rf:"))).toBe(false);

  vi.mocked(useQuery).mockClear();
  toggleState.customFields = true;
  renderToStaticMarkup(<RosterTable rows={[employee]} today="2026-10-25" shown={["unit"]} density="regular" label="people" hasMore={false} onLoadMore={() => undefined} empty={null} consoleMode={consoleMode} />);
  const onFieldCall = vi.mocked(useQuery).mock.calls.find(([options]) => String(options.queryKey?.[0] ?? "").includes("/roster-fields"));
  expect(onFieldCall?.[0].enabled).toBe(true);
  const onColumns = vi.mocked(LongTable).mock.calls.at(-1)![0].columns;
  const customCol = onColumns.find(col => col.id === "rf:cf-1");
  expect(customCol?.header).toBe("Badge");
  expect(renderToStaticMarkup(<>{customCol?.cell(employee)}</>)).toContain("B-101");
});
