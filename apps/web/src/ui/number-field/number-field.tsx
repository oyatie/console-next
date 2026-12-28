// SPDX-License-Identifier: LicenseRef-Proprietary
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEventHandler,
  type KeyboardEventHandler,
  type ReactNode,
  type Ref,
} from "react";
import { t } from "@console/i18n";
import { TextInput } from "../field/text-input";
import {
  formatNumberDisplay,
  krwAffix,
  parseNumberText,
  stepNumericValue,
  validationProblem,
  valueToCanonical,
  type NumberVariant,
} from "./number-format";
import { normalizeNumericInput } from "./whole-amount";
import s from "./number-field.module.css";

export type { NumberVariant };

type NumberFieldProps = {
  /** Numeric parsing mode: integer, decimal, or integer KRW money. */
  variant?: NumberVariant;
  /** Currency code when `variant="money"`. */
  currency?: "KRW";
  /** Formats at-rest values with thousand separators (`false` for ports, IDs, and years). */
  useGrouping?: boolean;
  /** Minimum allowed numeric value. */
  min?: number;
  /** Maximum allowed numeric value. */
  max?: number;
  /** Keyboard ArrowUp/ArrowDown step increment, or `"any"` for unconstrained decimals. */
  step?: number | "any";
  /** Optional prefix adornment rendered inside the control. */
  prefix?: ReactNode;
  /** Optional suffix unit adornment (e.g. `%`, currency, or unit label). */
  unit?: ReactNode;
  /** Text alignment inside the input; defaults to `"end"` for money and `"start"` otherwise. */
  align?: "start" | "end";
  /** Controlled numeric or canonical string value. */
  value?: number | string | null;
  /** Uncontrolled initial numeric or canonical string value. */
  defaultValue?: number | string | null;
  /** Called with the canonical ungrouped numeric string and parsed finite number (or `null`). */
  onChange?: (value: string, numeric: number | null) => void;
  id?: string;
  name?: string;
  required?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  placeholder?: string;
  autoComplete?: string;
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

type MoneyFieldProps = Omit<NumberFieldProps, "variant" | "currency"> & {
  currency?: "KRW";
};

function assignRef<T>(ref: Ref<T> | undefined, node: T | null) {
  if (typeof ref === "function") ref(node);
  else if (ref && "current" in ref) ref.current = node;
}

/**
 * Enterprise numeric and KRW money input replacing native numeric inputs.
 * Renders `type="text"` with `role="spinbutton"`, `inputMode="numeric" | "decimal"`,
 * tabular numerals, zero mouse-wheel drift, keyboard stepping, and locale-safe grouping on blur.
 */
export function NumberField({
  variant = "integer",
  currency = "KRW",
  useGrouping = true,
  min,
  max,
  step,
  prefix,
  unit,
  align,
  value,
  defaultValue,
  onChange,
  id,
  name,
  required,
  disabled,
  readOnly,
  placeholder,
  autoComplete = "off",
  className,
  "aria-label": ariaLabel,
  "aria-labelledby": ariaLabelledBy,
  "aria-describedby": ariaDescribedBy,
  "aria-invalid": ariaInvalid,
  onFocus,
  onBlur,
  onKeyDown,
  ref,
}: NumberFieldProps) {
  const controlled = value !== undefined;
  const [internal, setInternal] = useState(() => valueToCanonical(defaultValue));
  const [focused, setFocused] = useState(false);
  const [draft, setDraft] = useState("");
  const inputNode = useRef<HTMLInputElement | null>(null);
  const hiddenNode = useRef<HTMLInputElement | null>(null);
  const canonical = controlled ? valueToCanonical(value) : internal;
  const emitted = useRef<string | undefined>(undefined);
  const previousCanonical = useRef(canonical);

  useEffect(() => {
    if (canonical === previousCanonical.current) return;
    previousCanonical.current = canonical;
    if (emitted.current === canonical) {
      emitted.current = undefined;
      return;
    }
    setDraft(canonical);
  }, [canonical]);
  // Plain digits replace the grouped ones on focus, which drops a selection: what is typed would be added to the amount.
  // So it is selected again, but never by touch, where a selection opens the phone's menu over the field.
  const visit = useRef<"key" | "mouse" | "on">("key");
  useLayoutEffect(() => {
    const input = inputNode.current;
    if (!focused || !input) return;
    if (visit.current === "key" && !matchMedia("(pointer: coarse)").matches) input.select();
    // A field left for another window stays the active element: back here the amount is typed on, not over.
    return () => { visit.current = document.activeElement === input ? "on" : "key"; };
  }, [focused]);
  const effectiveStep = step ?? (variant === "decimal" ? "any" : 1);
  const parsed = parseNumberText(canonical, variant);
  const displayAtRest = formatNumberDisplay(canonical, variant, useGrouping);
  const shown = focused ? draft : displayAtRest;
  const effectiveAlign = align ?? (variant === "money" ? "end" : "start");

  const moneyMarks = variant === "money" && currency === "KRW" && prefix === undefined && unit === undefined
    ? krwAffix(t("format.krw", { amount: 0 }))
    : undefined;
  const shownPrefix = prefix ?? moneyMarks?.prefix;
  const shownUnit = unit ?? moneyMarks?.suffix;

  const problem = validationProblem(canonical, { variant, min, max });

  useEffect(() => {
    const el = inputNode.current;
    if (!el || typeof el.setCustomValidity !== "function") return;
    el.setCustomValidity(problem ? t(`uiField.${problem}`) : "");
  }, [problem]);

  useEffect(() => {
    if (!name) return;
    const el = inputNode.current;
    if (!el) return;
    const syncHidden = () => {
      if (hiddenNode.current) hiddenNode.current.value = normalizeNumericInput(el.value);
    };
    el.addEventListener("input", syncHidden);
    return () => el.removeEventListener("input", syncHidden);
  }, [name]);

  const emit = (rawText: string) => {
    const next = parseNumberText(rawText, variant);
    emitted.current = next.canonical;
    if (!controlled) setInternal(next.canonical);
    if (hiddenNode.current) hiddenNode.current.value = next.canonical;
    onChange?.(next.canonical, next.numeric);
  };

  const applyStep = (direction: number) => {
    if (disabled || readOnly) return;
    const current = parseNumberText(focused ? draft : canonical, variant).numeric;
    const nextNum = stepNumericValue(current, direction, { variant, min, max, step: effectiveStep });
    const nextText = String(nextNum);
    emitted.current = nextText;
    setDraft(nextText);
    if (!controlled) setInternal(nextText);
    if (hiddenNode.current) hiddenNode.current.value = nextText;
    onChange?.(nextText, nextNum);
  };

  return (
    <div className={className ? `${s.wrap} ${className}` : s.wrap} data-disabled={disabled || undefined}>
      {shownPrefix != null && <bdi className={s.affix} aria-hidden="true">{shownPrefix}</bdi>}
      <TextInput
        ref={(node) => {
          inputNode.current = node;
          assignRef(ref, node);
        }}
        id={id}
        type="text"
        role="spinbutton"
        inputMode={variant === "decimal" ? "decimal" : "numeric"}
        autoComplete={autoComplete}
        required={required}
        disabled={disabled}
        readOnly={readOnly}
        placeholder={placeholder}
        className={s.input}
        data-align={effectiveAlign}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        aria-describedby={ariaDescribedBy}
        aria-invalid={ariaInvalid || undefined}
        aria-valuenow={parsed.numeric ?? undefined}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuetext={displayAtRest || undefined}
        value={shown}
        onPointerDown={(event) => {
          visit.current = !focused && event.pointerType === "mouse" ? "mouse" : "on";
        }}
        // A finger that scrolls away from the field never reached it.
        onPointerCancel={() => { if (!focused) visit.current = "key"; }}
        onClick={({ currentTarget: input }) => {
          if (visit.current === "mouse" && input.selectionStart === input.selectionEnd) input.select();
        }}
        onFocus={(event) => {
          setFocused(true);
          setDraft(canonical);
          onFocus?.(event);
        }}
        onBlur={(event) => {
          setFocused(false);
          onBlur?.(event);
        }}
        onChange={(event) => {
          const rawText = event.target.value;
          setDraft(rawText);
          emit(rawText);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowUp") {
            event.preventDefault();
            applyStep(event.shiftKey ? 10 : 1);
          } else if (event.key === "ArrowDown") {
            event.preventDefault();
            applyStep(event.shiftKey ? -10 : -1);
          } else if (event.key === "PageUp") {
            event.preventDefault();
            applyStep(10);
          } else if (event.key === "PageDown") {
            event.preventDefault();
            applyStep(-10);
          }
          onKeyDown?.(event);
        }}
      />
      {shownUnit != null && <bdi className={s.affix} aria-hidden="true">{shownUnit}</bdi>}
      {name != null && <input ref={hiddenNode} type="hidden" name={name} value={canonical} disabled={disabled} />}
    </div>
  );
}

/** Integer KRW money input wrapper over `NumberField` with thousand grouping and zero float drift. */
export function MoneyField({ min = 0, useGrouping = true, step = 1, currency = "KRW", ...rest }: MoneyFieldProps) {
  return <NumberField {...rest} variant="money" currency={currency} min={min} useGrouping={useGrouping} step={step} />;
}
