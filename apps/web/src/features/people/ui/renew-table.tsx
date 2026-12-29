import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { addDays } from "../../../ui/date/days";
import { SelectInput } from "../../../ui/field/select-input";
import { Table } from "../../../ui/table";
import { decidableEnd, renewedEnd, type RenewChoice } from "../domain/renew";
import { refusedText } from "../present";
import s from "./bulk-page.module.css";

type Employee = components["schemas"]["Employee"];
const CHOICES: readonly RenewChoice[] = ["renew", "convert", "leave"];

/**
 * One row per person (spec E6-renew): their contract end, what the two-year rule leaves (the server's refusal, once
 * checked), their answer (no default; a person with no contract end or no employment type is not decided here) and what it makes.
 */
export function RenewTable({ people, choices, onChoice, refused, months, tried, mobileLayout }: {
  people: readonly Employee[];
  choices: Readonly<Record<string, RenewChoice>>;
  onChoice: (id: string, c: RenewChoice) => void;
  refused: ReadonlyMap<string, string>;
  months: number;
  tried: boolean;
  mobileLayout?: "cards" | "rows" | "compact";
}) {
  const next = (e: Employee) => {
    const end = e.contract_end_date;
    const c = choices[e.id];
    if (!end) return t("renew.next.noEnd");
    if (!e.employment_type) return t("renew.next.noType");
    if (c === "renew") return t("renew.next.renew", { end: renewedEnd(end, months) });
    if (c === "convert") return t("renew.next.convert", { date: fmtDate(addDays(end, 1)) });
    return c === "leave" ? t("renew.next.leave") : "—";
  };
  return (
    <section className={s.pane}>
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Horizontal scroll region needs keyboard access. */}
      <div className={s.tableWrap} tabIndex={0} role="region" aria-label={t("renew.crumb")}>
      <Table
        label={t("renew.crumb")}
        rows={[...people]}
        rowId={(e) => e.id}
        mobileLayout={mobileLayout}
        tone={(e) => (refused.has(e.id) ? "danger" : tried && decidableEnd(e) && !choices[e.id] ? "warn" : undefined)}
        columns={[
          { header: t("renew.col.number"), cell: (e) => <span className="num">{e.employee_number ?? "—"}</span>, fit: true, card: "fact" },
          { header: t("renew.col.name"), cell: (e) => e.name, fit: true, card: "title" },
          { header: t("renew.col.unit"), cell: (e) => e.org_unit ?? "—", card: "fact" },
          { header: t("renew.col.end"), cell: (e) => <span className="num">{e.contract_end_date ?? "—"}</span>, fit: true, card: "fact" },
          {
            header: t("renew.col.limit"),
            cell: (e) => (!e.contract_end_date ? t("renew.limit.noEnd") : !e.employment_type ? t("renew.limit.noType") : refused.has(e.id) ? <span className={s.err} title={refusedText(refused.get(e.id)!)}>{t("renew.limit.over")}</span> : t("renew.limit.ok")),
            fit: true,
            card: "status",
          },
          {
            header: t("renew.col.how"),
            card: "action",
            cell: (e) =>
              decidableEnd(e) ? (
                <SelectInput aria-label={t("renew.howOf", { name: e.name })} value={choices[e.id] ?? ""} onChange={(x) => x.target.value && onChoice(e.id, x.target.value as RenewChoice)}>
                  <option value="" disabled>{t("renew.choice.pick")}</option>
                  {CHOICES.map((c) => <option key={c} value={c}>{t(`renew.choice.${c}`)}</option>)}
                </SelectInput>
              ) : null,
          },
          { header: t("renew.col.next"), cell: next, card: "fact" },
        ]}
      />
      </div>
    </section>
  );
}
