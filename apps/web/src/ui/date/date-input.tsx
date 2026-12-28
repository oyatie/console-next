// SPDX-License-Identifier: LicenseRef-Proprietary
import { Component, lazy, Suspense, useEffect, useId, useLayoutEffect, useRef, useState, type FocusEventHandler, type KeyboardEventHandler, type Ref, type ReactNode } from "react";
import { i18n, t } from "@console/i18n";
import { fmtDate, fmtDateInput, fmtDateShortWeekday } from "@console/i18n/format";
import { CalendarDays } from "lucide-react";
import { Button as AriaButton, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { localChunk } from "../../lib/chunk-guard";
import { todayKst } from "../../lib/pure/today";
import { TextInput } from "../field/field";
import { Skeleton } from "../skeleton/skeleton";
import { inBounds, isDate, parseTyped } from "./days";
import { typedProblem } from "./date-text";
import s from "./date.module.css";

let calendar: Promise<typeof import("./date-calendar")> | undefined;
const loadCalendar = () => calendar ??= localChunk(import("./date-calendar"));
// Speculative loads must not reload a form or reject outside its local boundary.
const prefetchCalendar = () => { void loadCalendar().catch(() => undefined); };
const DateCalendar = lazy(() => loadCalendar().then(m => ({ default: m.DateCalendar })));

class CalendarBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  render() { return this.state.failed ? <div role="alert">{t("uiDate.calendar.failed")}</div> : this.props.children; }
}

/** The one keyboard-and-calendar date input used by DateField and fields that already own their label. */
export function DateInput({ id, value, onChange, onDraftChange, onInvalid, onUnsaved, onProblemShown, required = false, today = todayKst(), min, minReason, max, maxReason, disabledDates = [], label, className, disabled, showErrors = true, displayFormat = "default", "aria-describedby": describedBy, "aria-invalid": ariaInvalid, inputRef, onBlur, onKeyDown }: {
  id?: string;
  value: string;
  onChange: (value: string) => void;
  today?: string;
  /** Keep incomplete text in specialized import rows; ordinary fields only receive valid business dates. */
  onDraftChange?: (text: string) => void;
  /** Whether the last committed text was refused (unreadable, outside the bounds, blocked): an optional field's form holds its save on it. */
  onInvalid?: (invalid: boolean) => void;
  /** Whether the text is one the form does not have (half a date, or one still being typed). A stable function: it is told again when the field goes. */
  onUnsaved?: (unsaved: boolean) => void;
  /** Whether the problem line is on screen, told before paint so a field's own error can give up its line in the same frame. */
  onProblemShown?: (shown: boolean) => void;
  required?: boolean;
  min?: string;
  minReason?: ReactNode;
  max?: string;
  /** Why a date after `max` is refused (the caller's rule), in place of the generic out-of-range line. */
  maxReason?: ReactNode;
  disabledDates?: readonly string[];
  label?: string;
  className?: string;
  disabled?: boolean;
  showErrors?: boolean;
  /** How the date reads while nobody types in it: as it is typed, or with its weekday, without the year ("short-weekday") or with it. */
  displayFormat?: "default" | "short-weekday" | "weekday";
  onBlur?: FocusEventHandler<HTMLInputElement>;
  onKeyDown?: KeyboardEventHandler<HTMLInputElement>;
  "aria-describedby"?: string;
  "aria-invalid"?: true;
  inputRef?: Ref<HTMLInputElement>;
}) {
  const errorId = useId();
  const [text, setText] = useState(() => isDate(value) ? fmtDateInput(value) : value);
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState(false);
  // Enter was pressed on what is no date, and the field still has the focus.
  const [refused, setRefused] = useState(false);
  const dirty = useRef(false);
  const previousValue = useRef(value);
  const emittedValue = useRef<string | undefined>(undefined);
  const blocked = new Set(disabledDates.filter(isDate));
  const minimum = min && isDate(min) ? min : undefined;
  const maximum = max && isDate(max) ? max : undefined;
  const parsed = parseTyped(text);
  const typedDate = "date" in parsed ? parsed.date : "";
  const unavailable = Boolean(typedDate && (!inBounds(typedDate, minimum, maximum) || blocked.has(typedDate)));
  // Where the caller keeps its date, the text would give way to it before anybody could read or correct it.
  const problem = showErrors && !editing || refused && isDate(value)
    ? ("bad" in parsed ? typedProblem(parsed) : unavailable ? (blocked.has(typedDate) ? t("uiDate.disabled") : minimum && typedDate < minimum ? minReason ?? t("uiDate.outOfRange") : maximum && typedDate > maximum ? maxReason ?? t("uiDate.outOfRange") : t("uiDate.outOfRange")) : undefined)
    : undefined;
  const problemShown = Boolean(problem);
  useLayoutEffect(() => onProblemShown?.(problemShown), [onProblemShown, problemShown]);
  const unsaved = text.trim() !== "" && text !== (isDate(value) ? fmtDateInput(value) : value);
  useLayoutEffect(() => {
    onUnsaved?.(unsaved);
    return () => onUnsaved?.(false);
  }, [onUnsaved, unsaved]);
  const described = [describedBy, problem && errorId].filter(Boolean).join(" ") || undefined;
  const initial = minimum && today < minimum ? minimum : maximum && today > maximum ? maximum : today;
  const selected = isDate(value) && inBounds(value, minimum, maximum) && !blocked.has(value) ? value : undefined;
  const valueTaken = value === "" || selected === value;
  // Entered, a date with its weekday changes to the text that is typed, chosen whole as before: the next key replaces it.
  const swapped = useRef<HTMLInputElement | null>(null);
  useLayoutEffect(() => {
    swapped.current?.select();
    swapped.current = null;
  });

  const bounds = `${minimum ?? ""}|${maximum ?? ""}|${[...blocked].sort().join()}`;
  const seenBounds = useRef(bounds);

  useEffect(() => {
    if (value === previousValue.current) return;
    previousValue.current = value;
    if (emittedValue.current === value) {
      emittedValue.current = undefined;
      return;
    }
    dirty.current = false;
    setEditing(false);
    setRefused(false);
    setText(isDate(value) ? fmtDateInput(value) : value);
    // The text now shows the form's date, so bounds that moved with it have no refused date to hand over.
    seenBounds.current = bounds;
    // A date the field takes (a quick pick or the form set it) ends a refusal, and with it the reason to hold the form.
    if (valueTaken) onInvalid?.(false);
  }, [value, onInvalid, valueTaken, bounds]);

  // Marks a change this input sends, so its return does not reset the text. An unchanged value never returns, and its
  // mark would swallow the next equal value from outside (a form clearing the field after a refused date).
  const mark = (next: string) => {
    if (next !== value) emittedValue.current = next;
  };
  const emitDraft = (draft: string) => {
    if (!onDraftChange) return;
    mark(draft);
    onDraftChange(draft);
  };
  const emitValue = (next: string) => {
    mark(next);
    onChange(next);
  };

  // Bounds that now let a refused date in (the form moved a limit) hand it to the form, so the form never misses, or holds
  // its save on, a date the field shows as fine. Unmarked, it returns as a value from outside: written in the locale's
  // form, the refusal ended. A caller with drafts validates its own text.
  useEffect(() => {
    if (seenBounds.current === bounds) return;
    seenBounds.current = bounds;
    if (!onDraftChange && !editing && typedDate && !unavailable && typedDate !== value) onChange(typedDate);
  }, [bounds, onDraftChange, editing, typedDate, unavailable, value, onChange]);
  const pick = (next: string) => {
    if (!isDate(next) || !inBounds(next, minimum, maximum) || blocked.has(next)) return;
    dirty.current = false;
    setEditing(false);
    setRefused(false);
    const formatted = fmtDateInput(next);
    setText(formatted);
    emitDraft(next);
    emitValue(next);
    onInvalid?.(false);
    setOpen(false);
  };
  const type = (draft: string) => {
    dirty.current = true;
    setEditing(true);
    setRefused(false);
    setText(draft);
    emitDraft(draft);
  };
  const commit = (exitEditing = true) => {
    if (exitEditing) setEditing(false);
    if (!dirty.current) return undefined;
    dirty.current = false;
    const result = parseTyped(text);
    const ok = "date" in result && inBounds(result.date, minimum, maximum) && !blocked.has(result.date);
    if (ok) {
      setText(fmtDateInput(result.date));
      emitValue(result.date);
    } else {
      if (text.trim() !== "") setEditing(false);
      if (!onDraftChange) emitValue("");
    }
    const taken = ok || text.trim() === "";
    onInvalid?.(!taken);
    return taken;
  };

  const shownText = !editing && displayFormat !== "default" && isDate(value) && !problem ? (displayFormat === "weekday" ? fmtDate(value, { weekday: "short" }) : fmtDateShortWeekday(value)) : text;

  return (
    <div className={s.inputRow}>
      <TextInput
        id={id}
        ref={inputRef}
        type="text"
        inputMode={i18n.locale === "ko" ? "numeric" : "text"}
        autoComplete="off"
        required={required}
        disabled={disabled}
        className={`${s.input}${className ? ` ${className}` : ""}`}
        aria-label={label}
        aria-describedby={described}
        aria-invalid={ariaInvalid || problem ? true : undefined}
        placeholder={t("uiDate.placeholder")}
        value={shownText}
        // The first press would set the caret in a text that is about to change.
        onMouseDown={(e) => {
          if (displayFormat === "default" || disabled || e.currentTarget === document.activeElement) return;
          e.preventDefault();
          e.currentTarget.focus();
        }}
        onFocus={(e) => {
          if (displayFormat !== "default") {
            setEditing(true);
            if (!isDate(value)) return;
            setText(fmtDateInput(value));
            swapped.current = e.currentTarget;
          }
        }}
        onChange={(e) => type(e.target.value)}
        onBlur={(e) => {
          commit(true);
          setRefused(false);
          onBlur?.(e);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !(e.nativeEvent.isComposing || e.keyCode === 229) && commit(false) === false) {
            setRefused(true);
            e.currentTarget.select();
          }
          onKeyDown?.(e);
        }}
      />
      <DialogTrigger isOpen={open} onOpenChange={setOpen}>
        <AriaButton type="button" className={s.calendarButton} aria-label={t("uiDate.calendar.open")} aria-describedby={describedBy} isDisabled={disabled} onHoverStart={prefetchCalendar} onFocus={prefetchCalendar}>
          <CalendarDays size={18} aria-hidden />
        </AriaButton>
        <Popover className={s.popover} placement="bottom start">
          <Dialog aria-label={t("uiDate.calendar.label")} className={s.dialog}>
            {open && <CalendarBoundary><Suspense fallback={<Skeleton bones={["block"]} label={t("common.loading")} />}><DateCalendar value={selected} focused={selected ?? initial} min={minimum} max={maximum} blocked={blocked} onPick={pick} /></Suspense></CalendarBoundary>}
          </Dialog>
        </Popover>
      </DialogTrigger>
      {problem && <div id={errorId} role="alert" className={s.inputError}>{problem}</div>}
    </div>
  );
}
