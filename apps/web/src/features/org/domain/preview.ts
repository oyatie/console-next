// Before/after of a proposed unit change, from today's tree: what the proposal card's preview draws.
// The ops are the ones the card sends, replayed by applyOps, so the preview and the request cannot drift.
import type { components } from "@console/api/schema";
import { applyOps, parentOf, rollupHeadcount, type OpMark } from "../../../reference/org/present";

type Unit = components["schemas"]["OrgUnitHead"];
type Op = components["schemas"]["OrgProposalOp"];
export type Mark = "created" | "renamed" | "moved" | "dissolved";
export type PreviewNode = { id: string; name: string; kind: Unit["kind"]; count: number; mark?: Mark; delta?: number; children: PreviewNode[] };

/** The units each side shows: the parent (both parents for a move, both units for a member move). */
function focus(units: Unit[], op: Op): { ids: string[]; flat: boolean } {
  const rootId = units.find((u) => u.kind === "COMPANY")?.id;
  const parent = (id: string) => {
    const u = units.find((x) => x.id === id);
    return u ? parentOf(u, rootId) : null;
  };
  const ids =
    op.op === "CREATE_ORG_UNIT" ? [op.parentId ?? rootId ?? null]
    : op.op === "MOVE_ORG_UNIT" ? [parent(op.orgUnitId), op.parentId]
    : op.op === "REASSIGN_ORG_UNIT" ? [op.fromOrgUnit, op.toOrgUnit]
    : op.op === "RENAME_ORG_UNIT" || op.op === "DISSOLVE_ORG_UNIT" ? [parent(op.orgUnitId)]
    : [];
  return { ids: ids.filter((x): x is string => Boolean(x)), flat: op.op === "REASSIGN_ORG_UNIT" };
}

/** The units to draw from, and those drawn with what is under them: one that sits under another is drawn inside it. */
function forest(units: Unit[], ids: string[], rootId?: string) {
  const named = new Set(ids), open = new Set(ids);
  const parent = new Map(units.map((u) => [u.id, parentOf(u, rootId)]));
  const roots = ids.filter((id) => {
    const way: string[] = [];
    for (let at = parent.get(id); at && way.length < units.length; at = parent.get(at)) {
      if (named.has(at)) {
        way.forEach((x) => open.add(x));
        return false;
      }
      way.push(at);
    }
    return true;
  });
  return { roots, open };
}

function tree(units: Unit[], ids: string[], flat: boolean, marks: Map<string, OpMark[]>, delta: (id: string) => number | undefined): PreviewNode[] {
  const rootId = units.find((u) => u.kind === "COMPANY")?.id;
  // Whoever is left in a unit the change dissolves is still one of the people above it.
  const counts = rollupHeadcount(units.map((u) => (marks.has(u.id) ? { ...u, status: "ACTIVE" } : u)));
  const { roots, open } = flat ? { roots: ids, open: new Set<string>() } : forest(units, ids, rootId);
  const shown = (u: Unit) => u.status === "ACTIVE" || marks.has(u.id);
  const node = (u: Unit): PreviewNode => ({
    id: u.id,
    name: u.name,
    kind: u.kind,
    count: counts.get(u.id) ?? u.headcount,
    mark: marks.get(u.id)?.find((m): m is Mark => m !== "gained" && m !== "lost"),
    delta: delta(u.id),
    children: open.has(u.id) ? units.filter((c) => c.kind !== "COMPANY" && shown(c) && parentOf(c, rootId) === u.id).map(node) : [],
  });
  return roots.flatMap((id) => {
    const u = units.find((x) => x.id === id);
    return u ? [node(u)] : [];
  });
}

const drawn = (units: Unit[], ops: Op[], ids: string[], flat: boolean) => {
  const next = applyOps(units, ops);
  // The chip says who moves: the direct change. The roll-up of a unit receiving from its own sub-unit does not move.
  const direct = (list: Unit[], id: string) => list.find((u) => u.id === id)?.headcount ?? 0;
  const moved = (id: string) => (next.marks.get(id)?.some((m) => m === "gained" || m === "lost") ? direct(next.units, id) - direct(units, id) : undefined);
  return { before: tree(units, ids, flat, new Map(), () => undefined), after: tree(next.units, ids, flat, next.marks, moved) };
};

/** Today's and the proposed structure around `op`, with roll-up headcounts, the changed node marked and members moved as ±n. */
export function preview(units: Unit[], op: Op): { before: PreviewNode[]; after: PreviewNode[] } {
  const { ids, flat } = focus(units, op);
  return drawn(units, [op], ids, flat);
}

/** The same for a whole change: its ops replayed in order, under every parent they touch. */
export function previewChange(units: Unit[], ops: Op[]): { before: PreviewNode[]; after: PreviewNode[] } {
  const rootId = units.find((u) => u.kind === "COMPANY")?.id;
  const above = (id: string) => {
    const u = units.find((x) => x.id === id);
    return u ? parentOf(u, rootId) : null;
  };
  const ids = ops.flatMap((op) => (op.op === "REASSIGN_ORG_UNIT" ? [above(op.fromOrgUnit), above(op.toOrgUnit)] : focus(units, op).ids));
  return drawn(units, ops, [...new Set(ids)].filter((x): x is string => Boolean(x)), false);
}

/** Where a unit sits, for a reader: its parent (unless that is the whole company) and its name. */
export function unitPath(units: Unit[], id: string): string[] | undefined {
  const u = units.find((x) => x.id === id);
  const parent = u && units.find((x) => x.id === u.parentId);
  return u && [...(parent && parent.kind !== "COMPANY" ? [parent.name] : []), u.name];
}

/** The people a change transfers: whose unit they are in, how many, and the paths they leave and join. */
export const transfers = (units: Unit[], ops: Op[]) => ops.flatMap((op) => {
  if (op.op !== "REASSIGN_ORG_UNIT") return [];
  const from = unitPath(units, op.fromOrgUnit), to = unitPath(units, op.toOrgUnit);
  return from && to ? [{ unit: op.fromOrgUnit, count: op.employeeIds?.length ?? units.find((u) => u.id === op.fromOrgUnit)!.headcount, from, to }] : [];
});
