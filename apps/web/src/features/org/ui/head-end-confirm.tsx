// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { headRefusal } from "./head-refusal";

/**
 * Ending a head appointment asks first and says what ending does: it stops today and cannot be reopened. One that has
 * not started is withdrawn instead: it never takes effect.
 */
export function HeadEndConfirm({ name, role, date, withdraw, command, onConfirm, onClose }: {
  name: string;
  role: string;
  date: string;
  withdraw: boolean;
  command: { isPending: boolean; error: unknown };
  onConfirm: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog open size="sm" title={t(withdraw ? "org.heads.withdrawConfirm.title" : "org.heads.endConfirm.title")} dismissable={!command.isPending} onClose={onClose}>
      <div>
        <bdi>{t(withdraw ? "org.heads.withdrawConfirm.consequence" : "org.heads.endConfirm.consequence", { name, role, date: fmtDate(date) })}</bdi>
      </div>
      {/* No field here: a field refusal is not linked to the appointment form behind the dialog. */}
      <CommandError error={command.error} own={headRefusal} formFields={[]} />
      <div className="form__actions">
        <Button disabled={command.isPending} onClick={onClose}>
          {t("org.heads.cancel")}
        </Button>
        <Button variant="primary" disabled={command.isPending} onClick={onConfirm}>
          {t(withdraw ? "org.heads.withdrawConfirm.action" : "org.heads.endConfirm.action")}
        </Button>
      </div>
    </Dialog>
  );
}
