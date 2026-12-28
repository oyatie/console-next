// SPDX-License-Identifier: LicenseRef-Proprietary
import { ListFilter } from "lucide-react";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { DateField } from "../../../ui/date/date-field";
import { PopoverButton } from "../../../ui/popover/popover-button";
import s from "./roster.module.css";

export type Hired = { from?: string; to?: string };

/** The hire dates the list keeps, both days included: on the column's own header, or `labelled` where the header is not drawn. */
export function HiredFilter({ from, to, onChange, labelled }: Hired & { onChange: (next: Hired) => void; labelled?: boolean }) {
  const today = todayKst();
  const icon = <ListFilter size={13} aria-hidden="true" className={from || to ? s.filterOn : undefined} />;
  return (
    <PopoverButton chip={labelled} label={t("people.hired.filter")} title={t("people.col.hired")} trigger={labelled ? <>{icon} {t("people.col.hired")}</> : icon}>
      {() => (
        <div className={s.hiredDates}>
          <DateField label={t("people.hired.from")} required={null} today={today} value={from ?? ""} max={to} onChange={v => onChange({ from: v || undefined, to })} />
          <DateField label={t("people.hired.to")} required={null} today={today} value={to ?? ""} min={from} onChange={v => onChange({ from, to: v || undefined })} />
        </div>
      )}
    </PopoverButton>
  );
}
