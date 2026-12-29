import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { registerGaps, registerItems, type RegisterItem } from "../domain/card";
import type { Card } from "./use-card";

/** The nine register items of one person and what each holds, as words (masked items say only "present, masked"). */
export function useCardRegister(c: Card) {
  const { e, d } = c;
  const r = c.register.data;
  const end = (d.employment ?? d.pending_employment)?.contract_end_date;
  const careers = r?.careers ?? null;
  // Empty until the entries have answered: an unknown number is not a zero.
  const edu = c.records.data?.items.filter((x) => x.section === "EDUCATION" && !x.voided).length ?? "";
  const items = registerItems({
    name: e.name,
    sex: r?.sex,
    birth: c.facts.data?.birth_date,
    address: r?.address,
    careers,
    job: e.job,
    hireDate: e.hire_date,
    exited: e.status === "EXITED",
    exitReason: r?.exit_reason_code ?? (r?.exit_reason_withheld ? t("exit.reason.withheld") : null),
  });
  const gaps = registerGaps(items);
  const value = (i: RegisterItem) => {
    if (!i.present) return <span className="t-warn t-medium">{t("empCard.reg.gap")}</span>;
    switch (i.key) {
      case "name": return e.name;
      case "sex": return r?.sex ? t(`empCard.sex.${r.sex}`) : "";
      case "birth": case "address": return t("empCard.reg.masked");
      case "history": return t("empCard.reg.history", { careers: careers?.length ?? 0, edu });
      case "job": return e.job ?? "";
      case "contract": return t("empCard.reg.contract", { date: fmtDate(e.hire_date), end: end ? `~ ${fmtDate(end)}` : t("empCard.reg.noEnd") });
      case "exit": return e.status !== "EXITED" ? t("empCard.reg.na") : r?.exit_reason_withheld ? t("exit.reason.withheld") : r?.exit_reason_label ?? "";
      case "note": return r?.register_note ? t("empCard.reg.note") : t("empCard.reg.noNote");
    }
  };
  return { items, gaps, value };
}
