import { useContext } from "react";
import { useNavigate, getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { useCan } from "../../../reference/authz/ui/use-can";
import { SetupDelete, useUnitEdit } from "../../../reference/org/ui/use-unit-edit";
import { setupDated, type InlineUnitValues } from "../../../reference/org/api";
import type { SetupOp } from "../api";
import type { ChartNode, Structure } from "../domain/model";
import { movable, orderStep, reorderedByDrag } from "../domain/rules";
import type { ChartState } from "./use-chart-state";
import type { Commands } from "./use-structure-commands";
import { useStructureGesturesBare } from "./use-outline-edit";

const route = getRouteApi("/app/org");
const pin = (n: ChartNode) => ({ org_unit_id: n.id, expected_version: n.version ?? 1 });

/** One server-derived draft decision, shared by the structure page's editing surfaces. `locked`: the whole chart is (a setup batch takes a company-wide right). */
export function useStructureEdit(setup: boolean, readOnly = false, locked = false) {
  const can = useCan();
  return !readOnly && (setup ? !locked : can("org_change_draft"));
}

/**
 * What each gesture does in the current phase. In setup a change is one batch, applied at once and
 * undoable. After go-live the same gesture opens the structure sheet for that unit (`?act=`: an org change with its
 * date and reason, applied or scheduled per the tenant's approval policy, decisions #26); moving opens the bulk move
 * page (S8). A department deleted in setup goes at once when its undo restores it whole, else its delete sheet asks.
 */
export function useStructureGestures(s: Structure, c: ChartState, cmd: Commands, ui: { move: (n: ChartNode[]) => void; remove: (n: ChartNode[]) => void; onFocus: (id: string | undefined) => void }) {
  const navigate = useNavigate();
  const nav = route.useNavigate();
  const setup = s.phase === "SETUP";
  const readOnly = s.readOnly || cmd.readOnly;
  const canEdit = useUnitEdit(setup, readOnly);
  const bare = useStructureGesturesBare(s, cmd);
  const propose = (n: ChartNode, act: "create" | "rename" | "move" | "dissolve") => {
    if (readOnly || n.locked) return;
    if (act === "move") return void navigate({ to: "/org/move", search: { ids: n.id } });
    // The sheet names the selection: a workplace or a department by its own id.
    const sheet = { create: "dept-add", rename: "dept-rename", dissolve: n.kind === "site" ? (setup ? "wp-delete" : "wp-close") : "dept-delete" } as const;
    void nav({ search: (q) => ({ ...q, sel: n.id, act: sheet[act], kind: undefined }) });
  };

  const add = (n: ChartNode) => {
    if (!canEdit || n.locked) return;
    if (n.kind === "tenant") return void navigate({ to: "/org/entities/new" });
    if (n.kind === "entity") return void navigate({ to: "/org/entities/$id/workplaces/new", params: { id: n.id } });
    c.toggle(n.id, true);
    // The box added under becomes the keyboard's box (as in the outline), so its editor comes into view beside it.
    c.setCursor(n.id);
    c.setAdding(n.id);
  };
  const create = (parentId: string, name: string, values: InlineUnitValues, done?: () => void) => {
    if (!canEdit) return;
    const p = s.byId.get(parentId);
    if (!p) return;
    if (!setup) {
      return cmd.propose({ kind: "create", parentUnitId: p.unitId ?? p.id, name, ...values, onDone: (ids) => { done?.(); if (ids[0]) { c.setCursor(ids[0]); void nav({ search: (q) => ({ ...q, sel: ids[0], act: undefined }) }); } } });
    }
    const op: SetupOp = { op: "CREATE", name, ...(p.kind === "site" ? { workplace_id: p.id } : { parent_org_unit_id: p.id }) };
    // The new box comes into view (the add box stays open under it for the next name), unless the cursor has moved
    // while the save settled (a find, a box chosen): it stays where the person put it, and so does the keyboard focus.
    const moves = c.moves.current;
    cmd.apply({ ops: [op], ...setupDated(t("structure.receipt.created", { name }), values.effectiveDate), onDone: (ids) => { done?.(); if (ids[0] && c.moves.current === moves) c.setCursor(ids[0]); } });
  };
  const rename = (n: ChartNode) => (!canEdit || !movable(n) ? undefined : c.setRenaming(n.id));
  const saveName = (id: string, name: string, values: InlineUnitValues, at: number) => {
    if (!canEdit) return;
    const n = s.byId.get(id);
    if (!n) return;
    if (!setup) return cmd.propose({ kind: "rename", orgUnitId: n.id, fromName: n.name, name, ...values, onDone: () => c.setRenaming(null) });
    c.setRenaming(null);
    cmd.apply({ ops: [{ op: "RENAME", org_unit_id: n.id, expected_version: at, name }], ...setupDated(t("structure.receipt.renamed", { from: n.name, name }), values.effectiveDate) });
  };
  /** `day`: the move's effective date in setup (the picker asks; a drag applies today). */
  const moveTo = (nodes: ChartNode[], target: ChartNode, day = todayKst()) => {
    // The new parent opens, so the moved boxes are in view where they landed once the tree is read again.
    if (!readOnly && setup && nodes[0] && !reorderedByDrag(nodes[0])) c.toggle(target.id, true);
    bare.moveTo(nodes, target, day);
  };
  const dissolve = (nodes: ChartNode[]) => {
    if (readOnly || !nodes.length) return;
    if (!setup) return propose(nodes[0]!, "dissolve");
    const name = nodes.length === 1 ? nodes[0]!.name : t("structure.move.many", { count: nodes.length });
    c.setSel(new Set());
    cmd.apply({ ops: nodes.map((n) => ({ op: "DISSOLVE", ...pin(n) })), message: t("structure.receipt.deleted", { name }) });
  };
  // Setup asks where and applies; after go-live the proposal card asks, so it opens directly.
  const move = (nodes: ChartNode[]) => (readOnly ? undefined : setup ? ui.move(nodes) : nodes[0] && propose(nodes[0], "move"));
  // In setup one department goes through the structure page's delete, which reads its end options and either deletes
  // it at once with an undo or opens its sheet; several ask in the dialog.
  const erase = useContext(SetupDelete);
  const remove = (nodes: ChartNode[]) => {
    if (readOnly || !nodes.length) return;
    if (erase && nodes.length === 1 && nodes[0]!.kind === "dept") return erase(nodes[0]!.id);
    return nodes.length > 1 ? ui.remove(nodes) : propose(nodes[0]!, "dissolve");
  };
  const dissolveOne = (n: ChartNode) => (readOnly ? undefined : propose(n, "dissolve"));
  const order = (n: ChartNode, step: -1 | 1) => {
    if (readOnly) return;
    const body = orderStep(s, n, step);
    return body && (() => cmd.order(body, t(step < 0 ? "orgStructure.order.upDone" : "orgStructure.order.downDone", { name: n.name })));
  };
  const merge = (n: ChartNode) => {
    if (readOnly) return;
    void nav({ search: (q) => ({ ...q, sel: n.id, act: "dept-merge", kind: undefined }) });
  };
  // Showing one unit makes it the chart's root: the choice is let go, so no side panel narrows the focused chart (S2).
  const focusOn = (n: ChartNode) => {
    c.setSel(new Set());
    ui.onFocus(n.kind === "tenant" ? undefined : n.id);
  };
  return { canEdit, setup, add, create, rename, saveName, move, remove, moveTo, dissolve, dissolveOne, focusOn, merge, order, effect: bare.effect };
}
