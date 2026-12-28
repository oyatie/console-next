import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Network } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Composer } from "../../../ui/composer/composer";
import { applySetup, removePlace, setupRemovalQuery, STRUCTURE_READS } from "../../../reference/org/api";
import { byProposal } from "../../../reference/org/domain/reader-rights";
import { depts, descendants, direct, type Place } from "../../../reference/org/domain/structure";
import { ownRefusal, refusalText } from "../../../reference/crud/present";
import { deletePlan, type ChildrenChoice } from "../domain/structure-plans";
import { dissolveUnit, eraseUnit, unitEndQuery } from "../api";
import css from "../../../reference/org/ui/structure.module.css";
import { Muted } from "../../../ui/muted/muted";

type Plan = "erase" | "dissolve" | "raise" | "unplace";

/**
 * How a department ends (CRUD; design-language §6.4): the server decides by use, not by phase. A department nobody was ever
 * placed in or moved through is delete — it and its sub-departments leave the record (one audit row each says what went). One
 * that was used is dissolution — closed now, kept in the history. The sheet offers the one that applies and says why the other is
 * not offered, with the server's code; people still in it are moved first (or with the dissolution proposal, which moves them).
 * In setup, a department with sub-departments and no direct members asks first, nothing preselected (S6-delete): end them with
 * it, or move them one level up (then this one is dissolved in the same undoable batch, since they sat under it).
 * In setup, people still in it do not hold it (owner): it is dissolved with them, and they keep their workplace and wait in
 * Unplaced under its name; only a transfer scheduled into it still holds it.
 */
export function DeptEndSheet({ place: initialPlace, setup, onClose, onDone, onPropose }: { place: Place; setup: boolean; onClose: () => void; onDone: () => Promise<void>; onPropose: () => void }) {
  const [place] = useState(initialPlace);
  const d = place.node;
  const subs = depts(d);
  const q = useQuery({ ...unitEndQuery(d.id), refetchOnMount: "always" });
  const [children, setChildren] = useState<ChildrenChoice | null>(null);
  const done = { invalidates: STRUCTURE_READS, settle: true, onSuccess: onDone };
  const erase = useCommand({
    ...done,
    run: async (v: number, key: string) => {
      const result = await eraseUnit(key, d.id, v);
      // Leave the erased unit's panel and sheet before invalidation re-reads their resources.
      await onDone();
      return result;
    },
    onSuccess: undefined,
    announce: () => t("crud.unit.erased", { name: d.name }),
  });
  const dissolve = useCommand({ ...done, run: (v: number, key: string) => dissolveUnit(key, d.id, v), announce: () => t("crud.unit.dissolved", { name: d.name }) });
  const raise = useCommand({ ...done, run: (_: number, key: string) => applySetup(key, deletePlan(place, "raise").ops), announce: () => t("crud.unit.dissolved", { name: d.name }) });
  const o = q.data;
  const crowded = Boolean(setup && o && !o.delete.allowed && o.dissolve.refusal === "org_unit_has_members");
  const stayingQ = useQuery({ ...setupRemovalQuery({ org_unit_id: d.id }), enabled: crowded, refetchOnMount: "always" });
  const staying = stayingQ.data;
  const unplacing = crowded && staying?.scheduled_in === 0;
  const unplace = useCommand({
    ...done,
    run: (v: number) => removePlace({ org_unit_id: d.id, expected_version: v, people: staying?.people ?? 0 }),
    announce: () => t("crud.unit.dissolved", { name: d.name }),
  });
  // org-15: after go-live a used department ends one way, the dated dissolve sheet that settles its members, head and grants;
  // this sheet hands over to it rather than refusing with "move them first". A held one stays here to name its change.
  // Who may propose changes only has no other way to end it.
  const handOff = byProposal(d) || Boolean(o && o.phase === "OPERATING" && o.can_manage && !o.delete.allowed && !o.held_by);
  const handed = useRef(false);
  useEffect(() => {
    if (!handOff || handed.current) return;
    handed.current = true;
    onPropose();
  }, [handOff, onPropose]);
  // The sheet opens once the server has answered, so its actions land with it (no shift under the pointer).
  if (handOff) return null;
  const pending = erase.isPending || dissolve.isPending || raise.isPending || unplace.isPending;
  const sub = descendants(d).map((c) => c.name);
  const ask = setup && subs.length > 0 && direct(d) === 0;
  const whole: Plan | null = !o ? null : o.delete.allowed ? "erase" : o.dissolve.allowed ? "dissolve" : unplacing ? "unplace" : null;
  const plan: Plan | null = ask ? (children === "raise" ? "raise" : children === "cascade" ? whole : null) : whole;
  // Ending the sub-departments with it does what ending it alone does; when nothing does, it says why, as the way below.
  const togetherText = whole === "erase" ? t("crud.unit.cascadeHint") : whole === "dissolve" ? t("crud.unit.dissolveText") : whole === "unplace" ? t("crud.unit.unplaceText", { count: staying?.people ?? 0 }) : undefined;
  const refusal = crowded && staying?.scheduled_in ? "org_unit_scheduled_moves" : o?.dissolve.refusal;
  const run = { erase, dissolve, raise, unplace };
  const deleting = plan === "erase" || plan === "raise" || (ask && !children);
  // Until the reads its ways depend on answer, the sheet names no effect and no reason: it would take them back.
  const settling = !o || (crowded && stayingQ.isPending);
  const consequence = settling
    ? null
    : plan === "raise"
      ? t("orgUnit.delete.consequenceRaise", { name: d.name, sub: subs.map((c) => c.name).join("·"), parent: place.parent!.name })
      : ask && !children
        ? t("crud.unit.chooseChildren")
        : plan === "erase"
          ? t("crud.unit.eraseConsequence", { name: d.name, count: sub.length })
          : plan === "dissolve" || plan === "unplace"
            ? t("crud.unit.dissolveConsequence", { name: d.name })
            : t("crud.unit.noneConsequence");
  return (
    <Composer
      commitId={plan === "dissolve" || plan === "unplace" ? "crud-unit-dissolve" : "crud-unit-erase"}
      kicker={<><Network size={14} aria-hidden />{[place.entity.name, place.workplace?.name].filter(Boolean).join(" › ")}</>}
      title={t("crud.unit.title", { name: d.name })}
      subtitle={t("crud.unit.subtitle")}
      onClose={onClose}
      pending={pending}
      error={erase.error ?? dissolve.error ?? raise.error ?? unplace.error}
      notice={<CommandError error={erase.error ?? dissolve.error ?? raise.error ?? unplace.error ?? stayingQ.error} own={ownRefusal} />}
      consequence={<span id="crud-unit-consequence">{consequence}</span>}
      action={{ kind: deleting ? "orgDelete" : "orgDissolve", mode: deleting ? "remove" : "apply", count: 1 }}
      tone="danger"
      onSubmit={() => { if (o?.can_manage && plan) run[plan].mutate(Number(o.version)); }}
      loading={settling}
      blocked={settling ? undefined : !o?.can_manage || !plan ? { reason: consequence ?? t("crud.noPermission") } : undefined}

    >
      {/* A crowded department's ways depend on whom its removal moves: none is drawn while that read is out. A failed one
          leaves them refused, its error above. */}
      <QueryState q={readGroup(crowded && stayingQ.isPending ? [q, stayingQ] : [q])}>
        {() => o && (
          <>
            {ask && (
              <ChoiceField
                label={t("orgUnit.delete.childrenLabel", { count: subs.length, list: subs.map((c) => t("orgUnit.delete.childItem", { name: c.name, n: c.headcount })).join(" · ") })}
                required
                columns={2}
                options={[
                  { value: "raise", label: t("orgUnit.delete.raise"), description: t("orgUnit.delete.raiseHint", { parent: place.parent!.name, n: subs.reduce((n, c) => n + c.headcount, 0) }) },
                  { value: "cascade", label: t("orgUnit.delete.cascade"), description: togetherText, disabled: whole ? undefined : refusalText(refusal, { count: o.members }) },
                ]}
                value={children}
                onChange={(v) => setChildren(v as ChildrenChoice)}
              />
            )}
            {o.held_by && (
              // org-16: the change that holds the unit is its one blocker, linked.
              <Banner tone="warn" actions={<Link to="/org/changes/$id" params={{ id: o.held_by.id }}>{t("crud.unit.openHeld", { code: o.held_by.code })}</Link>}>
                {t("crud.unit.heldBy", { code: o.held_by.code })}
              </Banner>
            )}
            {!o.held_by && <ul className={css.list} aria-label={t("crud.unit.ways")}>
              <Way
                label={t("crud.way.erase")}
                offered={o.delete.allowed}
                text={o.delete.allowed ? (sub.length ? t("crud.unit.eraseWith", { list: sub.join(" · ") }) : t("crud.unit.eraseAlone")) : refusalText(o.delete.refusal, { count: o.people_ever })}
                remedy={!o.delete.allowed && <Muted>{t("crud.unit.eraseNo")}</Muted>}
              />
              <Way
                label={t("crud.way.dissolve")}
                offered={o.dissolve.allowed || unplacing}
                text={o.dissolve.allowed ? t("crud.unit.dissolveText") : unplacing ? t("crud.unit.unplaceText", { count: staying?.people ?? 0 }) : refusalText(refusal, { count: o.members })}
                remedy={
                  o.dissolve.refusal === "org_unit_has_members" ? (
                    <span className="row">
                      <Link to="/people" search={{ unit: d.id }}>{t("crud.unit.seeMembers", { count: o.members })}</Link>
                      {o.phase === "OPERATING" && <Button variant="ghost" className="btn--sm" id="crud-unit-propose" onClick={onPropose}>{t("crud.unit.moveAndDissolve")}</Button>}
                    </span>
                  ) : o.dissolve.refusal === "org_change_routed" || o.dissolve.refusal === "org_unit_has_access" ? (
                    <Button variant="ghost" className="btn--sm" id="crud-unit-propose" onClick={onPropose}>{t("crud.unit.propose")}</Button>
                  ) : null
                }
              />
              {!o.can_manage && <li className="muted">{t("crud.noPermission")}</li>}
            </ul>}
          </>
        )}
      </QueryState>
    </Composer>
  );
}

/** One way to end it: offered (what happens) or not (why), with the way on when there is one. */
function Way({ label, offered, text, remedy }: { label: string; offered: boolean; text?: string; remedy?: ReactNode }) {
  return (
    <li className={css.stack}>
      <strong>{label} · {t(offered ? "crud.offered" : "crud.notOffered")}</strong>
      <span className={offered ? undefined : "muted"}>{text ?? t("crud.refused.unknown")}</span>
      {remedy}
    </li>
  );
}
