// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import type { WaitingFilters } from "../api";
import s from "./requests.module.css";

export function TriageFilters({ filters, change }: { filters: WaitingFilters; change: (next: WaitingFilters) => void }) {
  return (
    <div className={s.filters}>
      <Field required={null} label={t("cases.ownership")}>{props =>
        <SelectInput {...props} value={filters.assignment ?? ""} onChange={event => {
          const assignment = event.target.value;
          change({ ...filters, assignment: assignment === "AVAILABLE" || assignment === "MINE" || assignment === "TAKEN"
            ? assignment : undefined });
        }}>
          <option value="">{t("cases.anyOwner")}</option>
          <option value="AVAILABLE">{t("cases.available")}</option>
          <option value="MINE">{t("cases.handling")}</option>
          <option value="TAKEN">{t("cases.another")}</option>
        </SelectInput>
      }</Field>
      <Field required={null} label={t("cases.minWait")}>{props =>
        <SelectInput {...props} value={filters.min_wait_minutes ?? ""} onChange={event =>
          change({ ...filters, min_wait_minutes: Number(event.target.value) || undefined })}>
          <option value="">{t("cases.anyWait")}</option>
          <option value="60">{t("cases.oneHour")}</option>
          <option value="240">{t("cases.fourHours")}</option>
          <option value="1440">{t("cases.day")}</option>
        </SelectInput>
      }</Field>
      <Button size="sm" variant="ghost" disabled={!filters.assignment && !filters.min_wait_minutes} onClick={() => change({})}>
        {t("cases.clearFilters")}
      </Button>
    </div>
  );
}
