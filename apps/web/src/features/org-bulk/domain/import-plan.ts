// Org sheet import, preview step (S7): the settled rows as one outline per legal entity, planned against the
// tree the same way a pasted list is (planOutline), and the row funnel (rows = applied + error + left out). Pure.
// Departments missing from the file are untouched: an import creates, and gives a unit the head and code its row names.
import type { OrgStructureNodeServed as Node } from "@console/api/pending";
import type { SheetRow } from "./columns";
import { inTree, PATH_SEP, type OutlineRow } from "./outline";
import { sheetParents, withParents } from "./parents";
import { planOutline, type PlanChange, type PlanRow } from "./plan";
import { rowEntity, type Pick, type ValueItem } from "./values";

/** The ref prefix that keeps one legal entity's new rows apart from another's in the shared batch. */
export const entityPrefix = (i: number) => `e${i}:`;

/**
 * `name`: the parent (noParent) or head employee number (headUnknown) the row names that could not be placed, the
 * department cell that holds a whole path (pathInName), as the org sheet's download writes one, or the unit whose rows
 * (`lines`) name different heads or codes (headTwice, codeTwice).
 */
export type RowError = { line: number; kind: "noWorkplace" | "noEntity" | "noParent" | "headUnknown" | "pathInName" | "headTwice" | "codeTwice"; name?: string; lines?: number[] };
/** The people a sheet's head employee numbers name (null: no such person; absent: not looked up yet). */
export type Heads = ReadonlyMap<string, { id: string; name: string } | null>;
/** What a person ticks off to leave a unit's present head or code. */
export const keepKey = (unit: string, field: PlanChange["field"]) => `${unit}:${field}`;
export type ImportPlan = {
  byEntity: { entity: Node; rows: PlanRow[] }[];
  lines: { total: number; apply: number; error: number; skipped: number };
  errors: RowError[];
};

/** What a planned unit gets from its own row: nothing where it has it already. */
function changesOf(r: PlanRow, heads: Heads, kept: ReadonlySet<string>): PlanChange[] {
  if (r.status !== "link" && r.status !== "create") return [];
  const { head: had, code } = r.existing ?? {};
  const head = r.head ? heads.get(r.head) : undefined;
  const changes: PlanChange[] = [];
  if (head && head.id !== had?.employee_id) changes.push({ field: "head", ...(had ? { from: { id: had.employee_id, label: had.name ?? "" } } : {}), to: { id: head.id, label: `${head.name} (${r.head})` } });
  if (r.code && r.code !== code) changes.push({ field: "code", ...(code ? { from: { id: code, label: code } } : {}), to: { id: r.code, label: r.code } });
  return changes.map((c) => (c.from && kept.has(keepKey(r.existing!.id, c.field)) ? { ...c, kept: true } : c));
}

/** `kept`: the present heads and codes the person leaves (`keepKey`). */
export function importPlan(rows: SheetRow[], ents: Node[], items: ValueItem[], picks: Record<string, Pick>, heads: Heads = new Map(), kept: ReadonlySet<string> = new Set()): ImportPlan {
  const byId = new Map(ents.flatMap((e) => [[e.id, { entity: e, name: e.name }], ...e.children.map((w) => [w.id, { entity: e, name: w.name }] as const)]));
  const outlines = new Map<string, Map<string, { path: string[]; row: OutlineRow }>>();
  // The rows that hold, by the unit each names.
  const placed = new Map<string, { r: SheetRow; ent: string; path: string[] }[]>();
  const errors: RowError[] = [];
  const parents = sheetParents(rows);
  const nodeOf = new Map(ents.flatMap((e) => e.children.map((w) => [w.id, w] as const)));
  let skipped = 0;
  for (const r of rows) {
    let ent = rowEntity(r, ents, picks, items);
    if (ent === "skip") {
      skipped++;
      continue;
    }
    if (!r.workplace) {
      // A known legal entity's own line, as the org sheet's download writes one, names nothing to create.
      if (ent && r.path.length === 0 && !r.parent && !r.head && !r.code) continue;
      errors.push({ line: r.line, kind: "noWorkplace" });
      continue;
    }
    const item = items.find((i) => i.column === "workplace" && i.value === r.workplace && (i.entityId ?? null) === (ent ?? null));
    const pick = item ? picks[item.key] : undefined;
    if (pick?.to === "skip") {
      skipped++;
      continue;
    }
    // A department is one level: a cell holding a path would create one department named after it.
    const asPath = [...r.path, r.parent].find((name) => PATH_SEP.test(name));
    if (asPath) {
      errors.push({ line: r.line, kind: "pathInName", name: asPath });
      continue;
    }
    const target = item?.match ?? (pick?.to === "id" ? pick.id : undefined);
    // A workplace settles the entity a row without one belongs to.
    if (target) ent = byId.get(target)!.entity.id;
    const site = target ? byId.get(target)!.name : pick?.to === "create" ? r.workplace : undefined;
    if (!ent || !site) {
      errors.push({ line: r.line, kind: "noEntity" });
      continue;
    }
    const path = withParents(r, parents, target ? nodeOf.get(target) : undefined);
    if (!Array.isArray(path)) {
      errors.push({ line: r.line, kind: "noParent", name: path.refused });
      continue;
    }
    if (r.head && heads.get(r.head) === null) {
      errors.push({ line: r.line, kind: "headUnknown", name: r.head });
      continue;
    }
    const unit = [ent, site, ...path].join("\u0000");
    placed.set(unit, [...(placed.get(unit) ?? []), { r, ent, path: [site, ...path] }]);
  }
  // One unit has one head and one code: rows that disagree are named together, and none of them wins.
  for (const own of placed.values())
    for (const field of ["head", "code"] as const) {
      const told = own.filter((p) => p.r[field]);
      const lines = told.map((p) => p.r.line);
      if (new Set(told.map((p) => p.r[field])).size > 1) errors.push({ line: lines[0]!, kind: `${field}Twice`, name: own[0]!.path.at(-1)!, lines });
    }
  const refused = new Set(errors.flatMap((e) => e.lines ?? [e.line]));
  for (const { r, ent, path } of [...placed.values()].flat().sort((a, b) => a.r.line - b.r.line)) {
    if (refused.has(r.line)) continue;
    const o = outlines.get(ent) ?? outlines.set(ent, new Map()).get(ent)!;
    path.forEach((name, depth) => {
      const key = path.slice(0, depth + 1).join("\u0000");
      const { row } = o.get(key) ?? o.set(key, { path: path.slice(0, depth + 1), row: { line: r.line, depth, name } }).get(key)!;
      // The unit's own row may come after the rows that name it as their parent.
      if (depth < path.length - 1) return;
      if (r.code) row.code ??= r.code;
      if (r.head) row.head ??= r.head;
    });
  }
  const byEntity = ents.filter((e) => outlines.has(e.id)).map((e) => ({
    entity: e,
    rows: planOutline({ kind: "entity", node: e }, inTree([...outlines.get(e.id)!.values()])).map((r) => {
      const changes = changesOf(r, heads, kept);
      return changes.length ? { ...r, changes } : r;
    }),
  }));
  errors.sort((a, b) => a.line - b.line);
  return { byEntity, errors, lines: { total: rows.length, apply: rows.length - refused.size - skipped, error: refused.size, skipped } };
}
