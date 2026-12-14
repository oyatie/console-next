// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { TagGroup } from "../../../ui/tag-group/tag-group";
import { EXTRAS, amountOf, bucketsOf, durationOf, lineRefusal, totals, type Buckets, type HoursDraft, type Line } from "../domain/buckets";
import { duration } from "../domain/minutes";
import { refusalText } from "../present";

const FLAGS = ["overtime", "night", "holiday"] as const;

/**
 * Hours without clock times as work lines: each line an amount (a duration, or the times, which bring their own night
 * minutes) with its overtime, night and holiday chips; lines with the same chips add up in what is sent. Below, the totals per kind, from
 * the server's classification once its preview answers (`classified`), with what it moves past the day's limit into
 * overtime, marked pending while a newer answer is on its way; then the minutes not worked.
 */
export function HoursEditor({ draft, onChange, classified, pending, disabled }: {
  draft: HoursDraft;
  onChange: (draft: HoursDraft) => void;
  classified?: { buckets: Buckets; split: number };
  pending?: boolean;
  disabled?: boolean;
}) {
  const setLines = (lines: Line[]) => onChange({ ...draft, lines });
  const entered = bucketsOf(draft.lines);
  const sum = totals(classified?.buckets ?? entered ?? {});
  const split = classified?.split ?? 0;
  const add = () => setLines([...draft.lines, { id: Math.max(...draft.lines.map((l) => l.id)) + 1, amount: "", overtime: false, night: false, holiday: false }]);
  return (
    <>
      <RecordPaneSection title={t("attendance.hours.lines")} trailing={<Button size="sm" disabled={disabled} onClick={add}>{t("attendance.hours.line.add")}</Button>}>
        {draft.lines.map((line, i) => {
          const a = amountOf(line.amount);
          const range = a !== null && a.night !== null;
          return (
            <div key={line.id} className="row">
              <Field
                label={t("attendance.hours.line.label", { n: i + 1 })}
                required={i === 0}
                error={line.amount.trim() && !a ? (lineRefusal(line.amount) === "overnight_without_marker" ? refusalText("overnight_without_marker") : t("attendance.hours.line.unreadable")) : undefined}
              >
                {(p) => <TextInput {...p} value={line.amount} maxLength={40} placeholder={t("attendance.hours.line.placeholder")} disabled={disabled} onChange={(e) => setLines(draft.lines.map((l) => (l.id === line.id ? { ...l, amount: e.target.value } : l)))} />}
              </Field>
              <TagGroup
                aria-label={t("attendance.hours.line.chips", { n: i + 1 })}
                selectionMode="multiple"
                items={FLAGS.map((f) => ({ id: f, label: t(`attendance.hours.flag.${f}`), disabled: disabled || (f === "night" && range) }))}
                selectedIds={FLAGS.filter((f) => (f === "night" && range ? (a?.night ?? 0) > 0 : line[f]))}
                onSelectionChange={(ids) =>
                  setLines(draft.lines.map((l) => (l.id === line.id ? { ...l, overtime: ids.includes("overtime"), night: !range && ids.includes("night"), holiday: ids.includes("holiday") } : l)))
                }
              />
              {draft.lines.length > 1 && (
                <Button size="sm" variant="ghost" aria-label={t("attendance.hours.line.remove", { n: i + 1 })} disabled={disabled} onClick={() => setLines(draft.lines.filter((l) => l.id !== line.id))}>
                  {t("attendance.hours.line.drop")}
                </Button>
              )}
            </div>
          );
        })}
      </RecordPaneSection>
      <RecordPaneSection title={t("attendance.hours.totals")}>
        <div aria-busy={pending || undefined} className={pending ? "muted" : undefined}>
          <KeyValue
            label={t("attendance.hours.totals")}
            density="dense"
            columns={2}
            items={[
              { key: "worked", label: t("attendance.hours.total.worked"), value: duration(sum.worked) },
              ...FLAGS.map((f) => ({ key: f, label: t(`attendance.hours.flag.${f}`), value: duration(sum[f]) })),
              ...(split > 0 ? [{ key: "split", label: t("attendance.hours.split"), value: duration(split) }] : []),
            ]}
          />
        </div>
      </RecordPaneSection>
      <RecordPaneSection title={t("attendance.hours.extra.title")}>
        <div className="row">
          {EXTRAS.map((k) => (
            <Field key={k} label={t(`attendance.hours.extra.${k}`)} unit={t("attendance.hours.extra.unit")} required={false} error={draft.extras[k].trim() && durationOf(draft.extras[k]) === null ? t("attendance.hours.extra.unreadable") : undefined}>
              {(p) => <TextInput {...p} value={draft.extras[k]} maxLength={20} disabled={disabled} onChange={(e) => onChange({ ...draft, extras: { ...draft.extras, [k]: e.target.value } })} />}
            </Field>
          ))}
        </div>
      </RecordPaneSection>
    </>
  );
}
