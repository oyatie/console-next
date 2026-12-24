// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button-base";
import { Card } from "../../../ui/card/card";
import { fmtWon } from "../present";

/** One answer for everyone whose question needs no figure any more, with what the press settles. */
export function ConfirmAll({ title, people, days, won, pending, onConfirm }: { title: string; people: number; days: number; won: number; pending: boolean; onConfirm: () => void }) {
  return (
    <Card
      title={title}
      meta={[t("payrollRun.exceptions.settles", { people, days }), fmtWon(won)].join(" · ")}
      tools={<Button size="sm" variant="primary" disabled={pending} onClick={onConfirm}>{t("payrollRun.exceptions.confirmAll")}</Button>}
    />
  );
}
