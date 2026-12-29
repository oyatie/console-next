import { useContext, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { CornerDownRight, GitMerge, Plus, Trash2, UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { useCan } from "../../../reference/authz/ui/use-can";
import { focusSoon } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import { byProposal, changeable } from "../../../reference/org/domain/reader-rights";
import type { Place } from "../../../reference/org/domain/structure";
import { SetupDelete, useUnitEdit } from "../../../reference/org/ui/use-unit-edit";
import { DeptNameInline } from "../../../reference/org/ui/dept-name-inline";
import { Actions, Sec } from "../../../reference/org/ui/panel-shell";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { changesByStatusQuery, OPEN_CHANGE_STATUSES, unitEndQuery } from "../api";
import css from "../../../reference/org/ui/structure.module.css";

const route = getRouteApi("/app/org");

/** The actions of a department with its details (`children`): all where its reader may change it, else only the registration, if theirs. */
export function DeptActionSection({ place, setup, children }: { place: Place; setup: boolean; children: ReactNode }) {
  const registers = useCan()("employee_directory_manage", "all");
  const mine = changeable(place.node);
  if (!mine && !registers) return null;
  return <Sec id="dept-actions" title={t("orgStructure.tab.actions")}><DeptActions place={place} setup={setup} registers={registers} />{place.node.can_manage !== false && children}</Sec>;
}

/**
 * A department's actions, each with what it does: add a department under it, register someone here, move it (S8), merge it into
 * another department, or end it: delete when it was never used, dissolution when it was (CRUD: the server decides by use, in either phase).
 * Setup applies at once; after go-live adding and renaming open a proposal.
 */
export function DeptActions({ place, setup, registers }: { place: Place; setup: boolean; registers: boolean }) {
  // What the server says of the department's own place; in setup moving and merging are batches, for a company-wide right.
  const mine = changeable(place.node);
  const proposes = byProposal(place.node);
  const canEdit = useUnitEdit(setup, !mine);
  const moves = mine && (!setup || canEdit);
  const navigate = route.useNavigate();
  const [adding, setAdding] = useState(false);
  const n = place.node;
  const go = (act: "dept-add" | "dept-rename" | "dept-delete" | "dept-dissolve" | "dept-merge") => navigate({ search: (s) => ({ ...s, act }) });
  const ending = useQuery(unitEndQuery(n.id));
  const end = ending.data;
  const endLabel = proposes ? "orgUnit.act.dissolve" : !end ? "crud.unit.end" : end.delete.allowed ? "orgUnit.act.delete" : "orgUnit.act.dissolve";
  // org-06: after go-live a used department closes through the one dissolution sheet (members, sub-department, grants, head), not two.
  // org-02: a unit held by an open change links to it, where it can be finished, moved or cancelled. The change is looked up
  // after go-live whatever the end read says first (its members' refusal outranks the open change there).
  const open = useQuery({ ...changesByStatusQuery(OPEN_CHANGE_STATUSES, { limit: 200 }), enabled: !setup });
  const blocking = end?.held_by ?? open.data?.items.find((c) => c.target.kind === "ORG_UNIT" && c.target.ref === n.id);
  const locked = Boolean(blocking) || end?.dissolve.refusal === "org_unit_change_open" || end?.delete.refusal === "org_unit_change_open";
  const governedEnd = !setup && (proposes || (!!end && !end.delete.allowed)) && !locked;
  // In setup the structure page decides from fresh end options: at once with an undo, or this department's end sheet.
  const erase = useContext(SetupDelete);
  const onEnd = setup && erase ? () => erase(n.id) : () => go(governedEnd ? "dept-dissolve" : "dept-delete");
  return (
    <Actions>
      {canEdit && (adding ? (
        <div><DeptNameInline parent={n} setup={setup} onDone={() => { setAdding(false); focusSoon("act-dept-add"); }} /></div>
      ) : (
        <div><Button variant="primary" id="act-dept-add" className={css.actBtn} onClick={() => setAdding(true)}><Plus size={16} aria-hidden />{t("orgUnit.add.child")}</Button></div>
      ))}
      {registers && (
        <div><Link className={`btn btn--ghost ${css.actBtn}`} to="/people/new" search={{ unit: n.id }}><UserPlus size={16} aria-hidden />{t("orgTree.act.register", { name: n.name })}</Link></div>
      )}
      {moves && <>
      <div><Button variant="ghost" id="act-dept-move-row" className={css.actBtn} onClick={() => navigate({ to: "/org/move", search: { ids: n.id } })}><CornerDownRight size={16} aria-hidden />{t("orgUnit.act.move")}</Button></div>
      <div><Button variant="ghost" id="act-dept-merge" className={css.actBtn} onClick={() => go("dept-merge")}><GitMerge size={16} aria-hidden />{t("orgUnit.act.merge")}</Button></div>
      </>}
      {mine && !locked && <div>{proposes || end || ending.isError ? (
        <Button variant="ghost" id="act-dept-delete" className={`${css.actBtn} ${css.danger}`} onClick={onEnd}>
          <Trash2 size={16} aria-hidden />{t(endLabel)}
        </Button>
      ) : (
        <DisabledReason layout="disclosure" reason={t("crud.loading")} control={(p) => <Button variant="ghost" id="act-dept-delete" {...p}><Trash2 size={16} aria-hidden />{t(endLabel)}</Button>} />
      )}</div>}
      {locked && blocking && (
        <div><span>{t("orgUnit.act.blocking", { code: blocking.code })}</span><Link to="/org/changes/$id" params={{ id: blocking.id }} id="act-dept-blocking">{t("crud.unit.openHeld", { code: blocking.code })}</Link></div>
      )}
    </Actions>
  );
}
