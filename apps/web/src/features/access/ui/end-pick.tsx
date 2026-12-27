import { useId, useState } from "react";
import { t } from "@console/i18n";
import { ToggleButton } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { endPresets, NO_END } from "../domain/grants";
import field from "../../../ui/field/field.module.css";
import s from "./access.module.css";

/**
 * The last day of a grant (mockup M4, design §9.2): 3-month, 6-month and 1-year chips, a picked date for any later day, or no end.
 * `value` is the last day it counts or NO_END; null asks.
 */
export function EndPick({ value, onChange, today, error }: {
  value: string | null;
  onChange: (day: string | null) => void;
  today: string;
  error?: string;
}) {
  const id = useId();
  const presets = endPresets(today);
  const preset = presets.some((p) => p.date === value);
  // The date box is open while a day is being picked; once it is left with a day, the chip shows that day (mockup M4).
  const [typing, setTyping] = useState(false);
  const open = value === NO_END;
  const custom = typing || (value != null && !preset && !open);
  return (
    <div className={s.endPick} role="group" aria-labelledby={`${id}-l`} aria-describedby={error ? `${id}-e` : undefined}>
      <span id={`${id}-l`} className={field.label}>{t("access.grant.end")}</span>
      <div className={s.chips}>
        {presets.map((p) => (
          <ToggleButton look="chip" key={p.id} size="sm" pressed={value === p.date} aria-label={t("access.grant.end.preset", { label: t(`access.grant.end.${p.id}`), date: p.date })} onClick={() => (setTyping(false), onChange(p.date))}>
            {t(`access.grant.end.${p.id}`)}
          </ToggleButton>
        ))}
        <ToggleButton look="chip" size="sm" pressed={custom} onClick={() => (setTyping(true), (preset || open) && onChange(null))}>{value && !preset && !open ? value : t("access.grant.end.pick")}</ToggleButton>
        <ToggleButton look="chip" size="sm" pressed={open} onClick={() => (setTyping(false), onChange(NO_END))}>{t("access.until.none")}</ToggleButton>
      </div>
      {typing && (
        <DateInput label={t("access.grant.end.date")} className={s.endDate} min={today} value={value && !preset && !open ? value : ""} onChange={(date) => onChange(date || null)} onBlur={(e) => e.currentTarget.value && setTyping(false)} />
      )}
      {error && <span id={`${id}-e`} className={field.error}>{error}</span>}
    </div>
  );
}
