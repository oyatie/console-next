// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Node, Place } from "../../../reference/org/domain/structure";
import { DeptEndSheet } from "./dept-end-sheet";

// The end-options read answers `end`; the setup-removal read (the one sent with `enabled`) answers `people` once enabled.
const state = vi.hoisted(() => ({ end: {} as unknown, people: undefined as unknown, blocked: undefined as unknown, loading: undefined as unknown }));
vi.mock("@tanstack/react-query", () => ({
  useQuery: (q: { enabled?: boolean }) => {
    const data = "enabled" in q ? (q.enabled ? state.people : undefined) : state.end;
    return { data, isPending: data === undefined };
  },
}));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../lib/react/command-error", () => ({ CommandError: () => null }));
// Draws its body only once every read it is given has answered, as the real one does.
vi.mock("../../../lib/react/query-state", () => ({
  QueryState: ({ q, children }: { q: { data: unknown }; children: (d: unknown) => ReactNode }) => (q.data === undefined ? null : children(q.data)),
}));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children, consequence, blocked, loading }: { children: ReactNode; consequence: ReactNode; blocked?: unknown; loading?: boolean }) => {
    state.blocked = blocked;
    state.loading = loading;
    return <section>{children}<footer>{consequence}</footer></section>;
  },
}));
beforeAll(() => loadCatalog("ko"));

const dept: Node = { id: "d-1", kind: "DEPARTMENT", name: "Synthetic Team", children: [], headcount: 2, direct_headcount: 2, dispatched_headcount: 0, chips: [] };
const entity: Node = { ...dept, id: "le-1", kind: "LEGAL_ENTITY", name: "Example Corp" };
const place: Place = { node: dept, parent: entity, entity, workplace: undefined, path: [] };
const crowded = (phase: string) => ({
  phase,
  can_manage: true,
  version: 3,
  members: 2,
  people_ever: 2,
  delete: { allowed: false, refusal: "org_unit_has_people_history" },
  dissolve: { allowed: false, refusal: "org_unit_has_members" },
});
const render = (setup: boolean, at: Place = place) => renderToStaticMarkup(<DeptEndSheet place={at} setup={setup} onClose={() => undefined} onDone={async () => undefined} onPropose={() => undefined} />);
// A department with no one of its own whose sub-department holds a person: the sheet asks what happens to the sub-department.
const sub: Node = { ...dept, id: "d-2", name: "Synthetic Sub", headcount: 1, direct_headcount: 1 };
const parentOfSubs: Place = { ...place, node: { ...dept, headcount: 1, direct_headcount: 0, children: [sub] } };
// The "together" option alone: its radio, label, and what it does or why it is refused.
const together = (html: string) => {
  const at = html.indexOf('value="cascade"');
  return at < 0 ? "" : html.slice(html.lastIndexOf("<label", at), html.indexOf("</label>", at));
};

test("in setup a department with people is dissolved with them: they keep their workplace and wait in Unplaced", () => {
  state.end = crowded("SETUP");
  state.people = { people: 2, former_in_register: 0, scheduled_in: 0 };
  const html = render(true);
  expect(html).toContain(t("crud.unit.unplaceText", { count: 2 }));
  expect(html).toContain(t("crud.unit.dissolveConsequence", { name: dept.name }));
  expect(state.blocked).toBeUndefined();
});

test("who may only propose changes there is handed to the proposal at once", () => {
  // The server closes this read to somebody whose rights name departments only.
  state.end = undefined;
  expect(render(false, { ...place, node: { ...dept, can_manage: false, can_propose: true } })).toBe("");
});

test("a transfer scheduled into it still holds it", () => {
  state.end = crowded("SETUP");
  state.people = { people: 2, former_in_register: 0, scheduled_in: 1 };
  const html = render(true);
  expect(html).toContain(t("crud.refused.org_unit_scheduled_moves"));
  expect(state.blocked).toBeDefined();
});

test("a department whose sub-department holds people asks nothing until it knows whom the removal moves", () => {
  state.end = { ...crowded("SETUP"), members: 1, people_ever: 1 };
  state.people = undefined;
  const html = render(true, parentOfSubs);
  expect(html).not.toContain(t("orgUnit.delete.cascade"));
  expect(html).not.toContain(t("crud.refused.org_unit_has_members", { count: 1 }));
  // Neither the effect line nor the commit names a reason meanwhile: it waits, and says nothing it may take back.
  expect(html).toContain('<span id="crud-unit-consequence"></span>');
  expect(state.blocked).toBeUndefined();
  expect(state.loading).toBe(true);
});

test("a department with people of its own says nothing about ending it until it knows whom the removal moves", () => {
  state.end = crowded("SETUP");
  state.people = undefined;
  const html = render(true);
  expect(html).not.toContain(t("crud.unit.noneConsequence"));
  expect(html).toContain('<span id="crud-unit-consequence"></span>');
  expect(state.blocked).toBeUndefined();
  expect(state.loading).toBe(true);
});

test("in setup its sub-departments can end with it: their people keep their workplace and wait in Unplaced", () => {
  state.end = { ...crowded("SETUP"), members: 1, people_ever: 1 };
  state.people = { people: 1, former_in_register: 0, scheduled_in: 0 };
  const html = together(render(true, parentOfSubs));
  expect(html).toContain(t("crud.unit.unplaceText", { count: 1 }));
  expect(html).not.toContain(t("crud.unit.cascadeHint"));
  expect(html).not.toContain("disabled");
});

test("a transfer scheduled into it refuses ending its sub-departments with it, naming the transfer", () => {
  state.end = { ...crowded("SETUP"), members: 1, people_ever: 1 };
  state.people = { people: 1, former_in_register: 0, scheduled_in: 1 };
  const html = together(render(true, parentOfSubs));
  expect(html).toContain("disabled");
  expect(html).toContain(t("crud.refused.org_unit_scheduled_moves"));
  expect(html).not.toContain(t("crud.refused.org_unit_has_members", { count: 1 }));
});

test("ending them together says what happens: erased when never used, dissolved into the history once used", () => {
  const empty = { phase: "SETUP", can_manage: true, version: 3, members: 0, people_ever: 0, dissolve: { allowed: false, refusal: "org_unit_never_used" } };
  state.people = undefined;
  state.end = { ...empty, delete: { allowed: true } };
  expect(together(render(true, parentOfSubs))).toContain(t("crud.unit.cascadeHint"));
  state.end = { ...empty, people_ever: 1, delete: { allowed: false, refusal: "org_unit_has_people_history" }, dissolve: { allowed: true } };
  const used = together(render(true, parentOfSubs));
  expect(used).toContain(t("crud.unit.dissolveText"));
  expect(used).not.toContain(t("crud.unit.cascadeHint"));
});

test("a department with access on it says so to a reader who may not close it, and leads to the org change", () => {
  state.end = { ...crowded("OPERATING"), can_manage: false, members: 0, dissolve: { allowed: false, refusal: "org_unit_has_access" } };
  const html = render(false);
  expect(html).toContain(t("crud.refused.org_unit_has_access"));
  // The refusal holds the button's words too, so the button is found by its id.
  expect(html).toContain('id="crud-unit-propose"');
});
