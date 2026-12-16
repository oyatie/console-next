// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Node, Place } from "../../../reference/org/domain/structure";
import { DeptEndSheet } from "./dept-end-sheet";

// The end-options read answers `end`; the setup-removal read (the one sent with `enabled`) answers `people` once enabled.
const state = vi.hoisted(() => ({ end: {} as unknown, people: undefined as unknown, blocked: undefined as unknown }));
vi.mock("@tanstack/react-query", () => ({
  useQuery: (q: { enabled?: boolean }) => ({ data: "enabled" in q ? (q.enabled ? state.people : undefined) : state.end }),
}));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../lib/react/command-error", () => ({ CommandError: () => null }));
vi.mock("../../../lib/react/query-state", () => ({ QueryState: ({ children }: { children: (d: unknown) => ReactNode }) => children(state.end) }));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children, consequence, blocked }: { children: ReactNode; consequence: ReactNode; blocked?: unknown }) => {
    state.blocked = blocked;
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
const render = (setup: boolean) => renderToStaticMarkup(<DeptEndSheet place={place} setup={setup} onClose={() => undefined} onDone={async () => undefined} onPropose={() => undefined} />);

test("in setup a department with people is dissolved with them: they keep their workplace and wait in Unplaced", () => {
  state.end = crowded("SETUP");
  state.people = { people: 2, former_in_register: 0, scheduled_in: 0 };
  const html = render(true);
  expect(html).toContain(t("crud.unit.unplaceText", { count: 2 }));
  expect(html).toContain(t("crud.unit.dissolveConsequence", { name: dept.name }));
  expect(state.blocked).toBeUndefined();
});

test("a transfer scheduled into it still holds it", () => {
  state.end = crowded("SETUP");
  state.people = { people: 2, former_in_register: 0, scheduled_in: 1 };
  const html = render(true);
  expect(html).toContain(t("crud.refused.org_unit_scheduled_moves"));
  expect(state.blocked).toBeDefined();
});
