// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ScheduleTree } from "../api";
import { EntitySummaryStrip } from "./entity-summary-strip";
import { ScopePicker } from "./scope-picker";

const treeData: ScheduleTree = {
  date: "2026-10-06",
  people_total: 12,
  people_unscheduled: 0,
  holidays_loaded: true,
  nodes: [
    { id: "entity-1", kind: "LEGAL_ENTITY", name: "Alpha Corp", people: 7, unscheduled: 0 },
    { id: "entity-2", kind: "LEGAL_ENTITY", name: "Beta Corp", people: 5, unscheduled: 0 },
    { id: "wp-1", kind: "WORKPLACE", parent_id: "entity-1", name: "Seoul HQ", people: 7, unscheduled: 0 },
    { id: "wp-2", kind: "WORKPLACE", parent_id: "entity-2", name: "Busan Plant", people: 5, unscheduled: 0 },
  ],
};

vi.mock("@tanstack/react-query", async original => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (descriptor: unknown) => {
      if (JSON.stringify(descriptor).includes("schedule/tree")) {
        return { isPending: false, error: null, data: treeData, refetch: () => {} };
      }
      return { isPending: false, error: null, data: JSON.stringify(descriptor).includes("access/me") ? { is_ops: true, entries: [] } : [], refetch: () => {} };
    },
  };
});

beforeAll(() => loadCatalog("en"));

test("ScopePicker exposes legal-entity selections when includeEntities is enabled", () => {
  const html = renderToStaticMarkup(
    <ScopePicker includeEntities entityId="entity-1" onChange={() => {}} onSelectScope={() => {}} />,
  );
  expect(html).toContain('data-form-value="entity:entity-1"');
  expect(html).toContain(t("attendance.scope.entityOption", { name: "Alpha Corp", count: 7 }));
});

test("EntitySummaryStrip renders all-entity and per-entity summary chips with active state", () => {
  const entities = treeData.nodes.filter(n => n.kind === "LEGAL_ENTITY");
  const allHtml = renderToStaticMarkup(
    <EntitySummaryStrip entities={entities} onSelect={() => {}} />,
  );
  expect(allHtml).toContain(t("attendance.scope.entitiesLabel"));
  expect(allHtml).toContain(t("attendance.scope.allEntities", { count: 12 }));
  expect(allHtml).toContain(t("attendanceRecords.scope.place", { name: "Alpha Corp", count: 7 }));
  expect(allHtml).toContain(t("attendanceRecords.scope.place", { name: "Beta Corp", count: 5 }));

  const filteredHtml = renderToStaticMarkup(
    <EntitySummaryStrip entities={entities} activeEntityId="entity-2" onSelect={() => {}} />,
  );
  expect(filteredHtml).toContain(`aria-pressed="true"`);
});

test("EntitySummaryStrip draws nothing for a single entity, which the scope picker already names", () => {
  const one = treeData.nodes.filter(n => n.kind === "LEGAL_ENTITY").slice(0, 1);
  expect(renderToStaticMarkup(<EntitySummaryStrip entities={one} onSelect={() => {}} />)).toBe("");
});
