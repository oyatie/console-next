import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { Draft, Gap } from "../domain/register";
import s from "./register.module.css";

/** The fields a registration needs before it can be sent (a typed value that is not one is a fix, not a fill). */
const REQUIRED: readonly Gap[] = ["name", "hire"];
const names = (gs: readonly Gap[]) => gs.map((g) => t(`register.field.${g}`)).join(" · ");

/**
 * The sheet's foot sentence (spec E3): before a commit attempt, what is still to fill; after one, how many fields to
 * fix (the first has focus); with a possible duplicate, that the choice comes first; once complete, exactly what
 * registering does — who, where, as what status from which date, and the employee number. `terse`: that line alone.
 */
export function RegisterFoot({ d, gaps, tried, dup, place, status, setup, terse }: { d: Draft; gaps: readonly Gap[]; tried: boolean; dup: boolean; place: string; status: string; setup: boolean; terse?: boolean }) {
  if (dup)
    return (
      <>
        <b>{t("register.foot.dup")}</b>
      </>
    );
  if (tried && gaps.length > 0)
    return (
      <>
        <b role="alert" className={s.err}>{t("register.foot.errors", { n: gaps.length, list: names(gaps) })}</b>
        {!terse && <span className={s.hint}>{t("register.foot.errorsHint", { first: t(`register.field.${gaps[0]!}`) })}</span>}
      </>
    );
  const required = gaps.filter((g) => REQUIRED.includes(g));
  // A value half typed is named too, once nothing required is empty.
  const todo = required.length ? required : gaps;
  if (gaps.length > 0)
    return (
      <>
        <b>{t("register.foot.todo", { n: todo.length, list: names(todo) })}</b>
      </>
    );
  return (
    <>
      <b>{t(place ? "register.foot.ready" : "register.readyUnplaced", { name: d.name.trim(), place, status, date: fmtDate(d.hire), number: d.numberMode === "manual" ? d.number.trim() : t("register.foot.numberAuto") })}</b>
      {!terse && <span className={s.hint}>{t(setup ? "register.foot.readyHint" : "register.foot.readyHintOp")}</span>}
    </>
  );
}
