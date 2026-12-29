import { useEffect, useMemo, useState } from "react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { ATTENDANCE_EVIDENCE, label as enumLabel } from "../../../lib/labels";
import { useLiveHold } from "../../../lib/live/hold";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReadAgain } from "../../../lib/react/read-again";
import { Checks } from "../../../ui/choice/checks";
import { Button } from "../../../ui/button/button";
import { ConflictPanel, type ConflictChoice } from "../../../ui/conflict/field-conflict";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { DockSheet } from "../../../ui/dock-sheet/dock-sheet";
import { ItemList } from "../../../ui/item-list/item-list";
import { MonthGridPaneBody } from "../../../ui/patterns/month-grid-parts";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { approvalChanged, conflictsOf, previewEntries, refusedOf, saveEntries, type CellInput, type Conflict, type SaveReceipt } from "../api";
import { confirmationKey } from "../domain/confirmation";
import { parseDraft } from "../domain/grammar";
import { cellKey, draftState, splitKey, type Draft, type Drafts } from "../domain/grid";
import { dateText, entryText, monthText, refusalText, useDeclaredHours } from "../present";
import { EMPTY_EVIDENCE, evidenceOf } from "../domain/evidence";
import { ApprovesLine } from "./approves-line";
import { EvidenceField } from "./evidence-field";
import { useOnline } from "../../../lib/react/use-online";
import { usePreview } from "./use-preview";
import styles from "./records.module.css";

/**
 * The save sheet (A3-save), docked beside the grid. evidence starts empty (G7). The server previews every cell: what it
 * saves, what it leaves as a draft and why, and which marks it opens or clears; the groups add up to the toolbar's
 * count. One transaction: if one cell is refused or was changed by someone else meanwhile, nothing is saved, and a
 * 409 shows each conflicting cell with its three values and no choice made (A12-conflict).
 */
type Props = {
  drafts: Drafts;
  /** Who each cell belongs to (names for the lines). */
  rows: readonly { employee_id: string; name: string }[];
  kindOf: (key: string) => string | undefined;
  month: string;
  variant?: "dock" | "pane";
  onClose: () => void;
  /** `settled`: the drafts of the press that are saved, or given up for the value already there. */
  onSaved: (receipt: SaveReceipt, settled: Drafts) => void;
  onFocusCell: (key: string) => void;
};

const keyOf = (c: Conflict) => cellKey(c.employee_id, c.work_date);

export function SaveDock(p: Props) {
  return Object.keys(p.drafts).length ? <SaveDockOpen {...p} /> : null;
}

function SaveDockOpen({ drafts, rows, kindOf, month, variant = "dock", onClose, onSaved, onFocusCell }: Props) {
  useLiveHold(variant === "pane");
  const online = useOnline();
  const declaredHours = useDeclaredHours();
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const [evidence, setEvidence] = useState(EMPTY_EVIDENCE);
  const [chosen, setChosen] = useState<Record<string, { choice: ConflictChoice; draft?: Draft }>>({});
  const [found, setFound] = useState<Conflict[]>([]);
  // A day whose draft was taken out again has nothing left to decide.
  const conflicts = found.filter((c) => drafts[keyOf(c)]);
  const names = useMemo(() => new Map(rows.map((r) => [r.employee_id, r.name])), [rows]);
  // The saved value was preferred to the draft of that moment: one typed after that is the person's own again.
  const choices: Record<string, ConflictChoice | undefined> = Object.fromEntries(Object.entries(chosen).map(([k, c]) => [k, c.draft === drafts[k] ? c.choice : "mine"]));
  const entries = Object.entries(drafts);
  const local = entries.filter(([k, d]) => !draftState(d, kindOf(k), declaredHours).ok);
  const sendable = entries.filter(([k, d]) => draftState(d, kindOf(k), declaredHours).ok);
  const cells: CellInput[] = sendable.map(([k, d]) => {
    const c = conflicts.find((x) => keyOf(x) === k);
    const base = c && choices[k] === "mine" ? (c.current?.id ?? null) : d.base;
    const cell = { ...splitKey(k), value: d.value, base_entry_id: base ?? undefined };
    return { ...cell, long_span_confirmed: confirmed.includes(confirmationKey(cell)) || undefined };
  }).filter((c) => choices[`${c.employee_id}|${c.work_date}`] !== "theirs");
  const [round, setRound] = useState(0);
  const preview = usePreview(cells.length ? cells : null, previewEntries, round);
  const p = preview.data ?? preview.stale;
  // The initial preview can insert a confirmation above the evidence choices.
  const loading = preview.pending && !p;
  useEffect(() => {
    // Opened by a key from the table: the next key answers the first question, once the preview has drawn it.
    const title = document.activeElement;
    if (!loading && title?.matches("[data-pane] h2")) title.closest("[data-pane]")!.querySelector<HTMLElement>("input:enabled")?.focus();
  }, [loading]);
  const byKey = new Map(cells.map((cell) => [`${cell.employee_id}|${cell.work_date}`, cell]));
  const shownOf = (c: CellInput) => preview.data?.cells.find((x) => x.employee_id === c.employee_id && x.work_date === c.work_date)?.approves_minutes ?? 0;
  const longSpans = (p?.cells ?? []).flatMap((c) => {
    const cell = byKey.get(`${c.employee_id}|${c.work_date}`);
    if (!cell || c.long_span_minutes === undefined) return [];
    const parsed = parseDraft(cell.value, c.long_span_minutes);
    return !parsed.ok && parsed.code === "span_too_long" ? [{ cell, threshold: c.long_span_minutes }] : [];
  });
  const refused = (p?.cells ?? []).filter((c) => c.status === "REFUSED");
  const ev = evidenceOf(evidence);
  const run = useCommand({
    // Each cell carries the approval its preview showed: the server refuses the save if it would approve another.
    run: (_: Drafts, key: string) => saveEntries({ cells: cells.map((c) => ({ ...c, approves_minutes: shownOf(c) || undefined })), source: cells.length > 1 ? "BULK" : "MANUAL", evidence: ev! }, key),
    invalidates: ["/api/v1/attendance"],
    settle: true,
    onSuccess: onSaved,
  });
  const save = () => run.mutate(Object.fromEntries(entries.filter(([k]) => byKey.has(k) || choices[k] === "theirs")));
  // A 409 replaces the conflicts of the days it names; the others stay while the person chooses and saves again.
  const [seen, setSeen] = useState<unknown>(null);
  if (run.error !== seen) {
    setSeen(run.error);
    const c = conflictsOf(run.error);
    if (c.length) {
      setFound([...found.filter((f) => !c.some((x) => keyOf(x) === keyOf(f))), ...c]);
      // Somebody saved another value meanwhile: what was chosen against the value before says nothing about this one.
      setChosen(Object.fromEntries(Object.entries(chosen).filter(([k]) => !c.some((x) => keyOf(x) === k))));
    }
    if (approvalChanged(run.error)) setRound(round + 1);
  }
  const serverRefused = refusedOf(run.error);
  // The page was read before somebody else could record one's own day, or before the month closed: it is read again.
  useReadAgain(refused.concat(serverRefused).some((c) => c.code === "own_row" || c.code === "entry_month_closed"), "/api/v1/attendance");
  const saving = cells.length - refused.length;
  const left = local.length + refused.length;
  const unresolved = conflicts.some((c) => !choices[keyOf(c)]);
  const why = !online ? t("attendanceRecords.save.offline")
    : !saving ? t("attendanceRecords.save.nothing")
    : unresolved ? t("attendanceRecords.save.chooseConflict")
    : !ev ? t("attendanceRecords.save.needsEvidence")
    : preview.error ? t("attendanceRecords.save.previewFailed")
    : preview.pending || !preview.data ? t("attendanceRecords.save.previewing")
    : refused.length ? t("attendanceRecords.save.refusedFirst", { count: refused.length })
    : null;
  const label = left ? t("attendanceRecords.save.commitSome", { left, count: saving }) : t("attendanceRecords.save.commit", { count: saving });
  const who = (k: string) => {
    const { employee_id, work_date } = splitKey(k);
    return t("attendanceRecords.save.cellOf", { name: names.get(employee_id) ?? "", date: dateText(work_date) });
  };

  const notice = <CommandError error={preview.error ?? (conflictsOf(run.error).length ? null : run.error)} own={refusalText} />;
  // The save approves typed overtime in the saver's name where the server allows it: its preview says how much.
  const approves = (p?.cells ?? []).reduce((n, c) => n + (c.approves_minutes ?? 0), 0);
  const consequence = <>
    <div>{t("attendanceRecords.save.consequence", { month: monthText(month) })}</div>
    <ApprovesLine minutes={approves} pending={preview.pending} />
  </>;
  const actions = !loading && (
    <>
      <Button onClick={onClose} disabled={run.isPending}>{t("attendance.close")}</Button>
      {why ? (
        <DisabledReason reason={why} control={(dp) => <Button {...dp} variant="primary">{run.isPending ? t("attendanceRecords.save.saving") : label}</Button>} />
      ) : (
        <Button variant="primary" disabled={run.isPending} onClick={save}>{run.isPending ? t("attendanceRecords.save.saving") : label}</Button>
      )}
    </>
  );
  const body = loading ? <Skeleton bones={["title", "row", "row", "row"]} label={t("attendanceRecords.save.previewing")} /> : (
    <>
      {conflicts.length > 0 && (
        <ConflictPanel
          kind="field_conflict"
          conflicts={conflicts.map((c) => {
            const k = `${c.employee_id}|${c.work_date}`;
            return {
              field: k,
              label: who(k),
              base: c.base_entry_id ? t("attendanceRecords.conflict.baseSaved") : t("attendanceRecords.conflict.baseEmpty"),
              current: c.current ? t("attendanceRecords.conflict.current", { value: entryText(c.current.kind, c.current.segments, c.current.declared), evidence: enumLabel(ATTENDANCE_EVIDENCE, c.current.evidence_kind) }) : t("attendanceRecords.conflict.baseEmpty"),
              mine: drafts[k]!.value,
              actor: c.current?.created_by_name,
              at: c.current ? fmtDateTime(c.current.created_at) : "",
            };
          })}
          choices={choices}
          onChoose={(field, choice) => setChosen({ ...chosen, [field]: { choice, draft: drafts[field] } })}
        />
      )}
      {longSpans.length > 0 && <Checks label={t("attendanceRecords.longSpan.title")}
        items={longSpans.map(({ cell, threshold }) => ({ id: confirmationKey(cell), label: t("attendanceRecords.longSpan.confirm", { cell: who(`${cell.employee_id}|${cell.work_date}`), value: cell.value, minutes: threshold }) }))}
        value={confirmed} onChange={setConfirmed} isDisabled={run.isPending} />}
      <EvidenceField value={evidence} onChange={setEvidence} disabled={run.isPending} />
      {p && (
        <ItemList
          label={t("attendanceRecords.save.groups", { total: cells.length })}
          items={[
            { key: "ok", text: t("attendanceRecords.save.groupOk", { count: p.ok }) },
            { key: "unchanged", text: t("attendanceRecords.save.groupUnchanged", { count: p.unchanged }) },
            ...(p.opens.blocking || p.opens.decision ? [{ key: "opens", text: t("attendanceRecords.save.opens", { blocking: p.opens.blocking, decision: p.opens.decision }) }] : []),
            ...(p.closes.blocking || p.closes.decision ? [{ key: "closes", text: t("attendanceRecords.save.closes", { blocking: p.closes.blocking, decision: p.closes.decision }) }] : []),
          ]}
        />
      )}
      {(left > 0 || serverRefused.length > 0) && (
        <ItemList
          label={t("attendanceRecords.save.left", { count: left + serverRefused.length })}
          items={[
            ...local.map(([k, d]) => {
              const s = draftState(d, kindOf(k), declaredHours);
              return { key: k, text: <>{who(k)} · {d.value} · {!s.ok && refusalText(s.code)}</>, end: <Button size="sm" onClick={() => onFocusCell(k)}>{t("attendanceRecords.save.goTo")}</Button> };
            }),
            ...refused.concat(serverRefused).map((c) => {
              const k = `${c.employee_id}|${c.work_date}`;
              return { key: k, text: <>{who(k)} · {drafts[k]?.value} · {c.code && refusalText(c.code)}</>, end: <Button size="sm" onClick={() => onFocusCell(k)}>{t("attendanceRecords.save.goTo")}</Button> };
            }),
          ]}
        />
      )}
    </>
  );

  if (variant === "pane") {
    return (
      <MonthGridPaneBody
        pending={run.isPending}
        footer={
          <>
            {notice}
            <div className="t-xs muted">{consequence}</div>
            <div className={styles.dayActions} inert={run.isPending || undefined}>{actions}</div>
          </>
        }
      >
        {body}
      </MonthGridPaneBody>
    );
  }

  return (
    <DockSheet
      open
      kicker={monthText(month)}
      title={t("attendanceRecords.save.title", { count: entries.length })}
      onClose={onClose}
      pending={run.isPending}
      notice={notice}
      consequence={consequence}
      actions={actions}
    >
      {body}
    </DockSheet>
  );
}
