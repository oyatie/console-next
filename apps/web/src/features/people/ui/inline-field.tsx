import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { RowInput, Saving } from "../../../ui/record/inline";
import { FieldMark, FieldRow } from "../../../ui/record/field-row";
import { Kbd } from "../../../ui/record/record-section";
import { isImeKey } from "../../../lib/pure/ime";
import { focusOnce } from "../../../lib/react/focus-once";
import { InlineConflict, type FieldConflict } from "./inline-conflict";
import s from "./card.module.css";

/**
 * A quick edit field (Class I): F2 or the mark opens the editor in place; Enter saves, Esc puts the value back.
 * While the save is out the typed value shows with a quiet tick (no layout shift); `sending` is that value.
 */
export function InlineField({ label, children, raw, sub, sending, onSave, placeholder, wide, manage, conflict, at, editor, display = (value) => value || "—" }: {
  label: string;
  children: ReactNode;
  raw: string;
  sub?: ReactNode;
  sending?: string;
  /** The version of the read that `raw` comes from; the save goes at the one the editor opened on. */
  at: string;
  onSave: (next: string, at: string) => void;
  placeholder?: string;
  wide?: boolean;
  manage: boolean;
  /** This field's save met someone else's: the choice opens under it. */
  conflict?: FieldConflict;
  editor?: (draft: string, onChange: (next: string) => void, save: (next: string) => void, close: () => void) => ReactNode;
  display?: (value: string) => ReactNode;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const [opened, setOpened] = useState({ raw, at });
  const editing = draft !== null;
  const mark = useRef<HTMLButtonElement>(null);
  const [restoreFocus, setRestoreFocus] = useState(false);
  const done = (returnFocus = true) => { setRestoreFocus(returnFocus); setDraft(null); };
  useLayoutEffect(() => {
    if (!editing && restoreFocus) mark.current?.focus();
  }, [editing, restoreFocus]);
  // Left as it opened, or typed as it reads by now: there is nothing to save, and nothing to write over.
  const save = (next: string) => { done(); if (next !== opened.raw && next !== raw) onSave(next, opened.at); };
  const value = editing ? (
    <div ref={el => focusOnce(el?.querySelector("input") ?? null)}
      onKeyDownCapture={e => {
        if (e.key === "Escape" && !isImeKey(e)) { e.preventDefault(); e.stopPropagation(); done(); }
      }}
      onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) done(false); }}>
    {editor ? editor(draft, setDraft, save, () => done()) : <RowInput
      aria-label={label}
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === "Enter" && !e.nativeEvent.isComposing) save(draft.trim());
      }}
    />}
    </div>
  ) : sending !== undefined ? (
    <Saving label={t("empCard.quick.tick")}>{display(sending)}</Saving>
  ) : (
    children
  );
  return (
    <>
    <FieldRow
      label={editing && editor ? "" : label}
      edit={editing}
      wide={wide}
      sub={editing && !editor ? <span className={s.keys}><Kbd k="Enter" /> {t("empCard.inline.save")} <Kbd k="Esc" /> {t("empCard.inline.cancel")}</span> : sub}
      mark={manage && !editing && <FieldMark ref={mark} kind="inline" field={label} onPress={() => { setRestoreFocus(false); setOpened({ raw, at }); setDraft(raw); }} />}
    >
      {value}
    </FieldRow>
    {/* Under the row, across the section: the choice this field's lost race needs (E12-conflict). */}
    {conflict && <InlineConflict key={`${conflict.head} ${raw}`} field={label} now={raw} c={conflict} />}
    </>
  );
}
