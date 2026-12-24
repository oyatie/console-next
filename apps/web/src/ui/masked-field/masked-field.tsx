import { useLayoutEffect, useReducer, useRef, useState, type ChangeEvent, type InputHTMLAttributes, type ReactNode } from "react";
import { Eye } from "lucide-react";
import { t } from "@console/i18n";
import { IconButton } from "../button/button";
import { Field, TextInput } from "../field/field";
import { caretAfter, digits, editConcealed, hideFrom, slots } from "./caret";
import s from "./masked-field.module.css";

/** How a masked value is kept and shown: canonical digits up to `max`, displayed with separators. */
export type MaskFormat = { max: number; display: (digits: string) => string; parse?: (raw: string) => string };

/**
 * A numeric identifier typed through a mask (design §7.4): business and corporate registration numbers, phone, insurance numbers.
 * The value is canonical digits; formatted or unformatted paste (and full-width digits) is accepted. The caret
 * stays put while separators appear, and nothing is reformatted while a Korean IME is composing (formatting
 * waits for compositionend). `warning` is a soft check (amber, never blocks); `error` is a refusal.
 */
/** Which digits a masked input hides until shown, and the mark it draws in their place. */
type Conceal = { from: number; mark: string };

export function MaskedField({ label, required, format, value, onChange, onBlur, hint, example, error, warning, status, conceal, disabled }: {
  label: string;
  required: boolean;
  format: MaskFormat;
  value: string;
  onChange: (digits: string) => void;
  onBlur?: () => void;
  hint?: ReactNode;
  example?: string;
  error?: ReactNode;
  warning?: ReactNode;
  /** A live result beside the value, e.g. a status lookup chip. */
  status?: ReactNode;
  /** Hide the digits from `from` on as `mark` until shown (a registration number's back part). */
  conceal?: Conceal;
  /** Not this person's to enter (the hint says whose it is): drawn empty, with nothing to show. */
  disabled?: boolean;
}) {
  return (
    <Field label={label} required={required} hint={hint} example={example} error={error} warning={warning}>
      {(p) => <MaskedInput {...p} format={format} value={disabled ? "" : value} onChange={onChange} onBlur={onBlur} conceal={disabled ? undefined : conceal} after={status} disabled={disabled} />}
    </Field>
  );
}

/**
 * The masked input on its own, for a cell that names it itself (`aria-label`). With `conceal`, the digits from its
 * `from` on show as its `mark` until the show toggle beside the input is pressed; the field's text then holds no hidden
 * digit. The mark is the caller's: a display mask is drawn where the domain's masks are.
 */
export function MaskedInput({ format, value, onChange, conceal, after, className = "code", ...rest }: Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> & {
  format: MaskFormat;
  value: string;
  onChange: (digits: string) => void;
  conceal?: Conceal;
  after?: ReactNode;
}) {
  const ref = useRef<HTMLInputElement>(null);
  const caret = useRef<number | null>(null);
  const [composing, setComposing] = useState<string | null>(null);
  const [shownAll, setShownAll] = useState(false);
  // A keystroke that changes nothing (a letter) still needs a render, or React's value restore moves the caret.
  const [, rerender] = useReducer((n: number) => n + 1, 0);
  const parse = format.parse ?? digits;
  const hidden = conceal !== undefined && !shownAll;
  const mark = conceal?.mark ?? "";
  const text = (v: string) => (hidden ? hideFrom(format.display(v), conceal.from, mark) : format.display(v));
  const shown = composing ?? text(value);

  useLayoutEffect(() => {
    const el = ref.current;
    if (caret.current == null || !el || el !== document.activeElement) return;
    el.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  });

  const commit = (raw: string, selection: number) => {
    const next = (hidden ? editConcealed(value, text(value), raw, selection, mark) : parse(raw)).slice(0, format.max);
    caret.current = caretAfter(text(next), Math.min(slots(raw.slice(0, selection), mark), next.length), mark);
    setComposing(null);
    rerender();
    if (next !== value) onChange(next);
  };
  const changed = (e: ChangeEvent<HTMLInputElement>) => {
    const raw = e.target.value;
    if ((e.nativeEvent as InputEvent).isComposing) setComposing(raw);
    else commit(raw, e.target.selectionStart ?? raw.length);
  };

  return (
    <div className={s.wrap}>
      <TextInput
        {...rest}
        ref={ref}
        className={className}
        inputMode="numeric"
        autoComplete="off"
        spellCheck={false}
        value={shown}
        onChange={changed}
        onCompositionEnd={(e) => commit(e.currentTarget.value, e.currentTarget.selectionStart ?? e.currentTarget.value.length)}
      />
      {conceal !== undefined && (
        <IconButton variant="secondary" label={t("uiField.showNumber")} aria-pressed={shownAll} onClick={() => setShownAll((x) => !x)}>
          <Eye size={14} aria-hidden />
        </IconButton>
      )}
      {after}
    </div>
  );
}
