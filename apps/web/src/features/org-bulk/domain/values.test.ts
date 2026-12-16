// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, it } from "vitest";
import type { LegalEntity, OrgStructureNodeServed as Node } from "@console/api/pending";
import type { SheetRow } from "./columns";
import { importPlan } from "./import-plan";
import { entityValues, openPicks, rowEntity, withDefaults, workplaceValues, type Pick, type ValueItem } from "./values";

const node = (kind: Node["kind"], id: string, name: string, children: Node[] = []): Node => ({ kind, id, name, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], children });
const ents = [node("LEGAL_ENTITY", "E1", "Demo Ga Co.", [node("WORKPLACE", "W1", "Head Office")]), node("LEGAL_ENTITY", "E2", "Demo Na Co.")];
// A legal entity added by its name in setup: a draft with no certificate, so its legal name is unconfirmed.
const draft = (id: string, name: string, problems: string[] = ["legal_name_unconfirmed"]) =>
  ({ id, needs_confirmation: true, current: { name }, workplaces: [], registrations: [], identity_problems: problems.map((code) => ({ field: "name", code })) }) as unknown as LegalEntity;
const records = [draft("E1", "Demo Ga Co."), draft("E2", "Demo Na Co.")];
const row = (line: number, workplace: string, path: string[], entity = "Demo Ga Co."): SheetRow => ({ line, entity, workplace, path, parent: "", code: "", head: "" });
const ROWS = [row(2, "Head Office", ["HR"]), row(3, "Busan Branch", ["Sales 1"]), row(4, "Busan Branch", ["Sales 2"])];

/** The values step as the wizard settles it: the entity defaults first, then the workplaces they place. */
function settle(rows: SheetRow[], recs: readonly LegalEntity[], picks: Record<string, Pick> = {}) {
  const eItems = entityValues(rows, ents, recs);
  const ePicks = withDefaults(eItems, picks);
  const items: ValueItem[] = [...eItems, ...workplaceValues(rows, ents, (r) => rowEntity(r, ents, ePicks, eItems))];
  const answered = withDefaults(items, picks);
  return { items, answered, plan: importPlan(rows, ents, items, answered) };
}

describe("a legal entity the sheet names exactly once", () => {
  it("is the default answer though it has no certificate, and nothing is left to choose", () => {
    const { items, answered } = settle(ROWS, records);
    const entity = items.find((i) => i.column === "entity")!;
    expect(entity).toMatchObject({ value: "Demo Ga Co.", fallback: { to: "id", id: "E1" } });
    expect(entity.problem).toBeUndefined();
    expect(answered[entity.key]).toEqual({ to: "id", id: "E1" });
    expect(openPicks(items, answered)).toBe(0);
  });
  it("places its new workplaces and departments, which are created rather than refused", () => {
    const { items, plan } = settle(ROWS, records);
    expect(items.filter((i) => i.column === "workplace").map((i) => [i.value, i.match ?? i.problem, i.fallback])).toEqual([
      ["Head Office", "W1", undefined],
      ["Busan Branch", "unknown", { to: "create" }],
    ]);
    expect(plan.errors).toEqual([]);
    expect(plan.byEntity[0]!.rows.map((r) => `${r.name}:${r.status}`)).toEqual(["Head Office:link", "HR:create", "Busan Branch:create", "Sales 1:create", "Sales 2:create"]);
  });
  it("is changed by picking another answer, which places the rows there instead", () => {
    const eKey = entityValues(ROWS, ents, records)[0]!.key;
    const moved = settle(ROWS, records, { [eKey]: { to: "id", id: "E2" } });
    expect(moved.plan.byEntity.map((b) => b.entity.id)).toEqual(["E2"]);
    expect(settle(ROWS, records, { [eKey]: { to: "skip" } }).plan.lines).toEqual({ total: 3, apply: 0, error: 0, skipped: 3 });
  });
});

describe("a legal entity the system cannot decide", () => {
  it("is asked with nothing chosen when two legal entities share the name", () => {
    const twins = [draft("E1", "Demo Ga Co."), draft("E2", "Demo Ga Co.")];
    const { items, answered } = settle(ROWS, twins);
    expect(items.find((i) => i.column === "entity")).toMatchObject({ problem: "ambiguous", candidates: [{ id: "E1" }, { id: "E2" }] });
    expect(Object.keys(answered)).toEqual([]);
  });
  it("is asked when its only match is another of the legal entity's names, and never matches a closed one", () => {
    const alias = { ...draft("E1", "Demo Ga Co."), current: { name: "Demo Ga Co.", english_name: "DEMOGA" } } as unknown as LegalEntity;
    expect(settle(ROWS.map((r) => ({ ...r, entity: "DEMOGA" })), [alias]).items[0]).toMatchObject({ problem: "alias", candidates: [{ id: "E1" }] });
    expect(settle(ROWS, [{ ...draft("E1", "Demo Ga Co."), closed_on: "2026-01-31" } as LegalEntity]).items[0]).toMatchObject({ problem: "unknown", candidates: [] });
  });
  it("is asked when no legal entity has the name, or the only one reads as a person's name", () => {
    expect(settle(ROWS, [draft("E1", "Other Name Co.")]).items[0]).toMatchObject({ problem: "unknown", candidates: [] });
    expect(settle(ROWS, [draft("E1", "Demo Ga Co.", ["legal_name_unconfirmed", "legal_name_is_person"])]).items[0]).toMatchObject({ problem: "unknown", candidates: [] });
  });
  it("holds its new workplaces until it is answered, rather than saying its company cell is empty", () => {
    const { items } = settle(ROWS, [draft("E1", "Other Name Co.")]);
    expect(items.filter((i) => i.column === "workplace").map((i) => i.match ?? i.problem)).toEqual(["W1"]);
    expect(items.some((i) => i.problem === "noEntity")).toBe(false);
  });
});
