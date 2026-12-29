// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { t } from "@console/i18n";
import { ToggleButton } from "../../../ui/button/button";
import { UnplacedWhen } from "./unplaced-when";
import s from "./unplaced.module.css";

/** When a placement starts: people who never had a workplace (`hire`) from their hire date, unless a date is asked for. */
export function UnplacedStart({ hire, ...when }: ComponentProps<typeof UnplacedWhen> & { hire?: { on: boolean; set: (on: boolean) => void } }) {
  return (
    <>
      {hire && (
        <div role="group" aria-label={t("unplaced.when")} className={s.row}>
          <ToggleButton pressed={hire.on} onClick={() => hire.set(true)}>{t("unplaced.when.hire")}</ToggleButton>
          <ToggleButton pressed={!hire.on} onClick={() => hire.set(false)}>{t("unplaced.when.date")}</ToggleButton>
        </div>
      )}
      {!hire?.on && <UnplacedWhen {...when} />}
    </>
  );
}
