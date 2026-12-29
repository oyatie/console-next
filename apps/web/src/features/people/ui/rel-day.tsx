// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { daysBetween } from "../../../ui/date/days";
import { Muted } from "../../../ui/muted/muted";
import s from "./exit.module.css";

/** How far the exit date is from today, in the date field's words (D-30, today, 3 days ago). */
export function RelDay({ date }: { date: string }) {
  const days = daysBetween(todayKst(), date);
  return <bdi className={s.noWrap}><Muted>{days === 0 ? t("uiDate.today") : days > 0 ? t("uiDate.ahead", { days }) : t("uiDate.ago", { days: -days })}</Muted></bdi>;
}
