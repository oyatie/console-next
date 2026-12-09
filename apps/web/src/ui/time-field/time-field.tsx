// SPDX-License-Identifier: LicenseRef-Proprietary
import {
  useEffect,
  useRef,
  useState,
  type FocusEventHandler,
  type KeyboardEventHandler,
  type Ref,
} from "react";
import { t } from "@console/i18n";
import { TextInput } from "../field/text-input";
import {
  minutesToTime,
  parseTypedTime,
  stepTimeMinutes,
  timeToMinutes,
  timeValidationProblem,
} from "./time-format";
import s from "./time-field.module.css";

export type TimeFieldProps = {
  /** Current 24-hour time string (`HH:MM`) or `""` while empty. */
  value: string;
  /** Called with canonical `HH:MM` (or raw text if invalid / `""` when cleared) and parsed minutes. */
  onChange: (value: string, minutes: number | null) => void;
  /** Reports whether the committed text is unreadable or outside `[min, max]`. */
  onInvalid?: (invalid: boolean) => void;
  /** Earliest allowed 24-hour time (`HH:MM`). */
  min?: string;
  /** Latest allowed 24-hour time (`HH:MM`). */
  max?: string;
  /** ArrowUp/ArrowDown step in minutes (default `1`; PageUp/PageDown steps by 60 minutes). */
  step?: number;
  /** Permits `24:00` (1440 minutes) for end-of-day shift boundaries. */
  allow24?: boolean;
  /** Placeholder text; defaults to `HH:MM`. */
  placeholder?: string;
  id?: string;
  name?: string;
  required?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  className?: string;
  "aria-label"?: string;
  "aria-labelledby"?: string;
  "aria-describedby"?: string;
  "aria-invalid"?: boolean;
  onFocus?: FocusEventHandler<HTMLInputElement>;
  onBlur?: FocusEventHandler<HTMLInputElement>;
  onKeyDown?: KeyboardEventHandler<HTMLInputElement>;
  ref?: Ref<HTMLInputElement>;
};

function assignRef<T>(ref: Ref<T> | undefined, node: T | null) {
  if (typeof ref === "function") ref(node);
  else if (ref && "current" in ref) ref.current = node;
}

/**
 * Accessible 24-hour `HH:MM` time field with tabular numerals, `inputMode="numeric"`,
 * flexible normalization on blur/Enter, `min`/`max` validation, and Arrow/Page keyboard stepping.
 */
export function TimeField({
  value,
  onChange,
  onInvalid,
  min,
  max,
  step = 1,
  allow24 = false,
  placeholder = "HH:MM",
  id,
  name,
  required,
  disabled,
  readOnly,
  className,
  "aria-label": ariaLabel,
  "aria-labelledby": ariaLabelledBy,
  "aria-describedby": ariaDescribedBy,
  "aria-invalid": ariaInvalid,
  onFocus,
  onBlur,
  onKeyDown,
  ref,
}: TimeFieldProps) {
  const [text, setText] = useState(value);
  const [editing, setEditing] = useState(false);
  const inputNode = useRef<HTMLInputElement | null>(null);
  const previousValue = useRef(value);
  const emitted = useRef<string | undefined>(undefined);

  useEffect(() => {
    if (value === previousValue.current) return;
    previousValue.current = value;
    if (emitted.current === value) {
      emitted.current = undefined;
      return;
    }
    setEditing(false);
    setText(value);
  }, [value]);

  const problem = !editing ? timeValidationProblem(text, { min, max, allow24 }) : null;

  useEffect(() => {
    const el = inputNode.current;
    if (!el || typeof el.setCustomValidity !== "function") return;
    const liveProblem = timeValidationProblem(text, { min, max, allow24 });
    el.setCustomValidity(liveProblem ? t(`uiField.${liveProblem}`) : "");
  }, [text, min, max, allow24]);

  const commit = (rawText: string, exitEditing: boolean) => {
    if (exitEditing) setEditing(false);
    const parsed = parseTypedTime(rawText, allow24);
    const issue = timeValidationProblem(rawText, { min, max, allow24 });
    if (parsed.valid && !issue) {
      setText(parsed.formatted);
      emitted.current = parsed.formatted;
      onChange(parsed.formatted, parsed.minutes);
      onInvalid?.(false);
    } else {
      emitted.current = rawText;
      onChange(rawText, parsed.minutes);
      onInvalid?.(Boolean(issue));
    }
  };

  const applyStep = (deltaMinutes: number) => {
    if (disabled || readOnly) return;
    const current = timeToMinutes(text, allow24);
    const minMins = min ? timeToMinutes(min, allow24) : null;
    const maxMins = max ? timeToMinutes(max, allow24) : null;
    const nextMins = stepTimeMinutes(current, deltaMinutes, { min: minMins, max: maxMins, allow24 });
    const formatted = minutesToTime(nextMins, allow24);
    setText(formatted);
    setEditing(false);
    emitted.current = formatted;
    onChange(formatted, nextMins);
    onInvalid?.(false);
  };

  const stepSize = Number.isInteger(step) && step > 0 ? step : 1;

  return (
    <TextInput
      ref={(node) => {
        inputNode.current = node;
        assignRef(ref, node);
      }}
      id={id}
      name={name}
      type="text"
      inputMode="numeric"
      autoComplete="off"
      placeholder={placeholder}
      required={required}
      disabled={disabled}
      readOnly={readOnly}
      className={className ? `${s.input} ${className}` : s.input}
      aria-label={ariaLabel}
      aria-labelledby={ariaLabelledBy}
      aria-describedby={ariaDescribedBy}
      aria-invalid={ariaInvalid || problem !== null ? true : undefined}
      value={text}
      onFocus={(event) => {
        setEditing(true);
        onFocus?.(event);
      }}
      onChange={(event) => {
        const nextText = event.target.value;
        setEditing(true);
        setText(nextText);
        const parsed = parseTypedTime(nextText, allow24);
        const issue = timeValidationProblem(nextText, { min, max, allow24 });
        if (parsed.valid && !issue) {
          emitted.current = parsed.formatted;
          onChange(parsed.formatted, parsed.minutes);
          onInvalid?.(false);
        } else {
          emitted.current = nextText;
          onChange(nextText, parsed.minutes);
        }
      }}
      onBlur={(event) => {
        commit(text, true);
        onBlur?.(event);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter" && !(event.nativeEvent.isComposing || event.keyCode === 229)) {
          commit(text, true);
        } else if (event.key === "ArrowUp") {
          event.preventDefault();
          const atHours = stepSize === 1 && (event.currentTarget.selectionStart ?? 3) <= 2;
          applyStep(event.shiftKey || atHours ? 60 : stepSize);
        } else if (event.key === "ArrowDown") {
          event.preventDefault();
          const atHours = stepSize === 1 && (event.currentTarget.selectionStart ?? 3) <= 2;
          applyStep(-(event.shiftKey || atHours ? 60 : stepSize));
        } else if (event.key === "PageUp") {
          event.preventDefault();
          applyStep(60);
        } else if (event.key === "PageDown") {
          event.preventDefault();
          applyStep(-60);
        }
        onKeyDown?.(event);
      }}
    />
  );
}
