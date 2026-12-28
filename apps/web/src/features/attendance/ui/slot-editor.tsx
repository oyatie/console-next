import { useRef, useState } from "react";
import { ChevronDown, ChevronUp, Plus, Trash2 } from "lucide-react";
import { t } from "@console/i18n";
import { useAfterPress } from "../../../lib/react/after-press";
import { Button, IconButton } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { MAX_CODE, MAX_SLOTS, blankSlot, moveItem, toSpec, tooManyCodes, typeCodes, type SlotForm } from "../domain/day-form";
import { DayEditor } from "./day-editor";
import { useCopyDay, useWayBack } from "./use-copy-day";
import { useKeys } from "./use-keys";
import s from "./attendance.module.css";

type Row = { slot: SlotForm; i: number; count: number; error?: string; onChange: (x: SlotForm) => void; onCodes: (text: string) => void; undoCodes?: () => void; copy?: { run: () => void; undo?: () => void }; onMove: (by: number) => void; onRemove?: () => void };

/** One rotation slot; Alt+Up / Alt+Down move it while focus is inside. Its code field also takes the codes of a whole cycle. */
function SlotRow({ slot, i, count, error, onChange, onCodes, undoCodes, copy, onMove, onRemove }: Row) {
  const day = t("attendancePatterns.slots.day", { n: i + 1 });
  const [typing, setTyping] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  // Codes left as they were, taken back ones too, are not read again.
  const changed = useRef(false);
  const refused = useAfterPress(typing || [...slot.code.trim()].length <= MAX_CODE ? undefined : tooManyCodes(slot.code, i) ? t("attendancePatterns.slots.tooMany", { max: MAX_SLOTS }) : t("attendancePatterns.slots.tooLong", { max: MAX_CODE }));
  const keys = useKeys<HTMLDivElement>((e) => (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown") ? (onMove(e.key === "ArrowUp" ? -1 : 1), true) : false));
  return (
    <div ref={keys} className="form__group" role="group" aria-label={t("attendancePatterns.slots.nth", { n: i + 1 })}>
      <div className={s.listHead}>
        <Field label={t("attendancePatterns.slots.code", { n: i + 1 })} required error={refused}>
          {(p) => <TextInput {...p} ref={field} placeholder={i ? undefined : t("attendancePatterns.slots.codeExample")} value={slot.code} maxLength={MAX_SLOTS * (MAX_CODE + 1)} onChange={(e) => ((changed.current = true), onChange({ ...slot, code: e.target.value }))} onFocus={() => setTyping(true)} onBlur={(e) => { setTyping(false); if (changed.current) onCodes(e.target.value); changed.current = false; }} />}
        </Field>
        <span className={s.slotTools}>
          {undoCodes && <Button size="sm" variant="ghost" onClick={() => (field.current?.focus(), undoCodes())}>{t("attendancePatterns.day.copyUndo")}</Button>}
          <IconButton label={t("attendancePatterns.slots.up", { n: i + 1 })} size="sm" disabled={i === 0} onClick={() => onMove(-1)}><ChevronUp size={16} aria-hidden /></IconButton>
          <IconButton label={t("attendancePatterns.slots.down", { n: i + 1 })} size="sm" disabled={i === count - 1} onClick={() => onMove(1)}><ChevronDown size={16} aria-hidden /></IconButton>
          {onRemove && <Button size="sm" variant="ghost-danger" onClick={onRemove}><Trash2 size={16} aria-hidden /> {t("attendancePatterns.slots.remove")}</Button>}
        </span>
      </div>
      <DayEditor label={day} kindLabel={day} value={slot} onChange={(d) => onChange({ ...d, code: slot.code })} error={error} copy={copy && { label: t("attendancePatterns.slots.copy"), ...copy }} />
    </div>
  );
}

/**
 * Rotation slots (A2-types): one slot is one day, in order; the cycle is the slot count, shown and never typed.
 * Each slot moves with its up and down buttons, or Alt+Up / Alt+Down while focus is in it.
 */
export function SlotEditor({ slots, onChange, errors }: { slots: readonly SlotForm[]; onChange: (s: SlotForm[]) => void; errors: (i: number) => string | undefined }) {
  const sameCode = (i: number) => (x: SlotForm) => x.code.trim() !== "" && x.code.trim() === slots[i]!.code.trim();
  const copyDay = useCopyDay(slots, onChange);
  const typed = useWayBack(slots, onChange);
  const takeCodes = (i: number, text: string) => {
    const after = typeCodes(slots, i, text, t("attendancePatterns.slots.usual"));
    const writesOver = slots.some((x, j) => j !== i && x.code.trim() && x.code !== after[j]!.code);
    (writesOver ? typed(i).run : onChange)(after);
  };
  return (
    <div className="form">
      <p className="muted">{t("attendancePatterns.slots.cycle", { days: slots.length })}</p>
      {slots.map((slot, i) => (
        <SlotRow
          key={i}
          slot={slot}
          i={i}
          count={slots.length}
          error={errors(i)}
          onChange={(x) => onChange(slots.map((y, j) => (j === i ? x : y)))}
          onCodes={(text) => takeCodes(i, text)}
          undoCodes={typed(i).undo}
          copy={toSpec(slot) && slots.filter(sameCode(i)).length > 1 ? copyDay(i, sameCode(i)) : undefined}
          onMove={(by) => onChange(moveItem(slots, i, by))}
          onRemove={slots.length > 2 ? () => onChange(slots.filter((_, j) => j !== i)) : undefined}
        />
      ))}
      <Button size="sm" disabled={slots.length >= MAX_SLOTS} onClick={() => onChange([...slots, blankSlot()])}><Plus size={16} aria-hidden /> {t("attendancePatterns.slots.add")}</Button>
    </div>
  );
}
