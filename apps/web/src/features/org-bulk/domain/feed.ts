// org chart change history (S9-history) from the three records the server keeps today: setup department batches (MR-12), bulk
// legal entity · workplace batches (MR-29) and governed org changes. Pure. A unified audit feed with before/after and the method is
// not served, so a row says what kind of record it is and how many units it touched, never a guessed diff.
import type { components } from "@console/api/schema";
import type { EntitySetupBatchView, OrgSetupBatchView } from "@console/api/pending";
import { todayKst } from "../../../lib/pure/today";

type Change = components["schemas"]["OrgChangeSummary"];

/** Why a row cannot be undone here, each with its own words (R27). */
export type UndoBlock = "isUndo" | "undone" | "governed" | "phase" | "registration" | "departments" | "workplaces" | "people" | "later";
export type FeedSource = "org" | "entity" | "change";
export type FeedRow = {
  id: string;
  source: FeedSource;
  at: string;
  /** org/entity: APPLY or UNDO; change: the change's status. */
  kind: string;
  actions?: string[];
  mode?: string;
  registration?: string;
  /** The row this one undid. */
  undoes?: string;
  /** org: the units the batch wrote. */
  unitIds?: string[];
  /** org: the units the batch wrote, by name where they still stand; entity: the record count. */
  units: string[];
  count: number;
  /** null when the record does not say who (entity batches). */
  actor: { id?: string; mine: boolean; name: string | null } | null;
  change?: Change;
  undo: { batchId: string } | { block: UndoBlock };
};

const WAITS: Record<string, UndoBlock> = { DEPARTMENTS: "departments", WORKPLACES: "workplaces", PEOPLE: "people" };
type Batch = { id: string; kind: string; undone_by?: string | null; undoable: boolean; undo_blocked_by?: string };
const undoOf = (b: Batch): FeedRow["undo"] =>
  b.kind === "UNDO" ? { block: "isUndo" }
    : b.undone_by ? { block: "undone" }
      : !b.undoable ? { block: "phase" }
        : b.undo_blocked_by ? { block: WAITS[b.undo_blocked_by] ?? "later" } : { batchId: b.id };

export function feedRows(input: {
  org: OrgSetupBatchView[];
  entity: EntitySetupBatchView[];
  changes: Change[];
  /** A unit's current name, when it still stands. */
  nameOf: (unitId: string) => string | undefined;
  me: string | undefined;
}): FeedRow[] {
  const rows: FeedRow[] = [
    ...input.org.map((b): FeedRow => {
      const ids = [...new Set(b.units.map((u) => u.org_unit_id))];
      return {
        id: `org:${b.id}`,
        source: "org",
        at: b.created_at,
        kind: b.kind,
        actions: b.actions ?? undefined,
        mode: b.change_mode ?? undefined,
        units: b.unit_names ?? ids.map(input.nameOf).filter((n): n is string => Boolean(n)),
        count: ids.length,
        actor: { id: b.actor_id, mine: b.actor_id === input.me, name: b.actor_name ?? null },
        undoes: b.undoes ? `org:${b.undoes}` : undefined,
        unitIds: ids,
        undo: undoOf(b),
      };
    }),
    ...input.entity.map((b): FeedRow => ({
      id: `${b.registration_action ? "registration" : "entity"}:${b.id}`,
      source: "entity",
      at: b.created_at,
      kind: b.kind,
      actions: b.actions ?? undefined,
      mode: b.change_mode,
      registration: b.registration_action ?? undefined,
      units: b.target_names ?? [],
      count: b.records,
      actor: b.actor_id || b.actor_name ? { id: b.actor_id ?? undefined, mine: b.actor_id === input.me, name: b.actor_name ?? null } : null,
      undoes: b.undoes ? `entity:${b.undoes}` : undefined,
      undo: b.registration_action ? { block: "registration" } : undoOf(b),
    })),
    ...input.changes.map((c): FeedRow => ({
      id: `change:${c.id}`,
      source: "change",
      at: c.createdAt,
      kind: c.status,
      units: [c.target.label],
      count: c.headcount,
      actor: { id: c.draftedBy, mine: c.draftedBy === input.me, name: c.draftedByName },
      change: c,
      undo: { block: "governed" },
    })),
  ];
  return rows.sort((a, b) => b.at.localeCompare(a.at));
}

/** Recorded dates use the same business calendar as the displayed timestamp. */
// shortcut: existing server caps bound these filters; move them server-side when feed pagination is added.
export function filterRows(rows: FeedRow[], filter: { source: FeedSource | "all"; undoable: boolean; from: string; to: string; actorId: string }): FeedRow[] {
  return rows.filter(r => {
    const date = todayKst(new Date(r.at));
    return (filter.source === "all" || r.source === filter.source)
      && (!filter.undoable || "batchId" in r.undo)
      && (!filter.from || date >= filter.from)
      && (!filter.to || date <= filter.to)
      && (!filter.actorId || r.actor?.id === filter.actorId);
  });
}

export const sourceCounts = (rows: readonly FeedRow[]) => {
  const of = (source: FeedSource) => rows.filter(r => r.source === source).length;
  return { all: rows.length, org: of("org"), entity: of("entity"), change: of("change") };
};

/** Rows under the business day each was recorded, in the order they come. */
export function byDay(rows: readonly FeedRow[]): { id: string; rows: FeedRow[] }[] {
  const days = new Map<string, FeedRow[]>();
  for (const r of rows) {
    const day = todayKst(new Date(r.at));
    days.set(day, [...(days.get(day) ?? []), r]);
  }
  return [...days].map(([id, of]) => ({ id, rows: of }));
}

/** The batch to undo before `row`: the newest one of the kind standing in its way that can go now. */
export function undoFirst(row: FeedRow, rows: readonly FeedRow[]): FeedRow | undefined {
  const block = "block" in row.undo ? row.undo.block : undefined;
  const source = block === "departments" ? "org" : block === "workplaces" ? "entity" : block === "later" ? row.source : undefined;
  return source && rows.find(r => r.source === source && r.at > row.at && "batchId" in r.undo);
}

type TreeNode = { id: string; kind: string; name: string; children: readonly unknown[] };
/** Where a batch's departments stand now: each company's, by name, and how many stand nowhere any more. */
export function byCompany(unitIds: readonly string[], entities: readonly TreeNode[]) {
  const wanted = new Set(unitIds);
  const companies = entities.flatMap(e => {
    const units: string[] = [];
    const walk = (nodes: readonly TreeNode[]) => nodes.forEach(n => { if (wanted.has(n.id)) units.push(n.name); walk(n.children as TreeNode[]); });
    walk(e.children as TreeNode[]);
    return units.length ? [{ id: e.id, name: e.name, units }] : [];
  });
  return { companies, gone: wanted.size - companies.reduce((n, c) => n + c.units.length, 0) };
}

/** Approved changes dated after today: the "scheduled changes" banner, nearest first. */
export function scheduled(changes: Change[], today: string): Change[] {
  return changes.filter((c) => c.status === "APPROVED" && c.effectiveDate > today).sort((a, b) => a.effectiveDate.localeCompare(b.effectiveDate));
}

/** Every unit id → its current name, from the org structure tree (a workplace by its own unit too). */
export function unitNames(nodes: readonly { id: string; name: string; org_unit_id?: string; children: readonly unknown[] }[]): Map<string, string> {
  const out = new Map<string, string>();
  const walk = (ns: readonly { id: string; name: string; org_unit_id?: string; children: readonly unknown[] }[]) => {
    for (const n of ns) {
      out.set(n.id, n.name);
      if (n.org_unit_id) out.set(n.org_unit_id, n.name);
      walk(n.children as typeof ns);
    }
  };
  walk(nodes);
  return out;
}
