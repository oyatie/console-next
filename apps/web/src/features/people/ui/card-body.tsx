// SPDX-License-Identifier: LicenseRef-Proprietary
import { useDocumentsServed } from "../../../reference/authz/ui/use-documents-served";
import { Info } from "lucide-react";
import { t } from "@console/i18n";
import { PopoverButton } from "../../../ui/popover/popover-button";
import { FieldMark } from "../../../ui/record/field-row";
import { Kbd } from "../../../ui/record/record-section";
import { SecNav } from "../../../ui/record/sec-nav";
import { Band } from "../../../ui/band/band";
import { cardSections } from "../domain/keys";
import type { Card } from "./use-card";
import s from "./card.module.css";
import { useSingleKeys } from "../../../lib/react/use-single-keys";

const SECTIONS = ["personal", "job", "contract", "leave", "records", "family", "restricted", "docs"] as const;

/** Section chips 1–8 and the legend (E2): held under the card head while the sections scroll. */
export function CardBar({ c, current, onJump }: { c: Card; current: string; onJump: (id: string) => void }) {
  const documents = useDocumentsServed();
  const singleKeys = useSingleKeys();
  const entries = c.records.data?.items.filter((x) => !x.voided);
  // Null until the entries have answered: the chip holds the number's place.
  const n = (...secs: string[]) => entries?.filter((x) => secs.includes(x.section)).length ?? null;
  const history = n("EDUCATION", "QUALIFICATION", "MILITARY", "LANGUAGE", "TRAINING");
  const counts: Partial<Record<(typeof SECTIONS)[number], number | null>> = {
    records: history === null ? null : history + (c.register.data?.careers?.length ?? 0),
    family: n("AWARD", "FAMILY"),
    leave: (c.events.data?.items ?? []).filter((x) => x.event_type === "LEAVE_OF_ABSENCE" && x.state !== "CANCELLED").length || undefined,
  };
  return (
    <Band className={s.bar}>
      <SecNav items={cardSections(c.records.data?.sections, documents).map((no) => ({ id: `s${no}`, no, title: t(`empCard.sec.${SECTIONS[no - 1]!}`), count: counts[SECTIONS[no - 1]!] }))} current={current} onJump={onJump} />
      <PopoverButton label={t("empCard.legend.open")} trigger={<><Info size={14} aria-hidden /> {t("empCard.legend.open")} {singleKeys && <Kbd k="?" />}</>} title={t("empCard.legend.title")}>
        {() => (
          <dl className={s.legendList}>
            {(["rc", "cor", "corTwo", "first", "inline", "verb", "lock"] as const).map((k) => (
              <div key={k}>
                <dt><FieldMark kind={k === "verb" || k === "lock" ? "lock" : k} field={t("empCard.legend.sample")} text={t(`uiRecord.mark.${k}`)} /></dt>
                <dd className={s.legendText}>{t(`empCard.legend.${k}`)}</dd>
              </div>
            ))}
          </dl>
        )}
      </PopoverButton>
    </Band>
  );
}
