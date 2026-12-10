// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { ownRefusal } from "../../../reference/crud/present";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";

/** Ending a head appointment asks first and says what ending does: it stops today and cannot be reopened. */
export function HeadEndConfirm({ name, role, today, command, onConfirm, onClose }: {
  name: string;
  role: string;
  today: string;
  command: { isPending: boolean; error: unknown };
  onConfirm: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog open size="sm" title={t("org.heads.endConfirm.title")} dismissable={!command.isPending} onClose={onClose}>
      <div>
        <bdi>{t("org.heads.endConfirm.consequence", { name, role, date: fmtDate(today) })}</bdi>
      </div>
      <CommandError error={command.error} own={ownRefusal} />
      <div className="form__actions">
        <Button disabled={command.isPending} onClick={onClose}>
          {t("org.heads.cancel")}
        </Button>
        <Button variant="primary" disabled={command.isPending} onClick={onConfirm}>
          {t("org.heads.endConfirm.action")}
        </Button>
      </div>
    </Dialog>
  );
}
