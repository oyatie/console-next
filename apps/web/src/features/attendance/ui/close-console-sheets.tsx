// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { confirmClose, type ClosePreflight } from "../api";
import { closeRefusal } from "../present";

export function CloseConfirmSheet({
  month,
  branchScope,
  scopeLabel,
  preflight,
  onClose,
}: {
  month: string;
  branchScope: string;
  scopeLabel: string;
  preflight: ClosePreflight;
  onClose: () => void;
}) {
  const [attest, setAttest] = useState<string[]>([]);
  const blocked = !preflight.can_close || preflight.branch_scope !== branchScope
    || (preflight.month !== month && preflight.month !== month + "-01");
  const cmd = useCommand({
    run: () => confirmClose(month, branchScope),
    invalidates: ["/api/v1/attendance", "/api/v1/period-locks"],
    awaitFirstRead: true,
    announce: () => t("attendance.close.closedDone", { month }),
    onSuccess: () => onClose(),
  });

  return (
    <Composer
      open
      title={t("attendance.close.confirmButton")}
      subtitle={`${month} · ${scopeLabel}`}
      action={{ kind: "attendanceClose", mode: "complete" }}
      onClose={onClose}
      pending={cmd.isPending}
      error={cmd.error}
      notice={<CommandError error={cmd.error} own={closeRefusal(cmd.error)} />}
      consequence={branchScope === "org" ? t("attendance.close.attestNote") : undefined}
      dirty={attest.length > 0}
      blocked={
        blocked
          ? { reason: t("attendance.close.blockedReason") }
          : !attest.includes("attest")
            ? { reason: t("attendance.close.attestLabel") }
            : undefined
      }
      onSubmit={() => {
        if (!blocked && attest.includes("attest")) cmd.mutate(undefined);
      }}
    >
      {branchScope === "org" && <Banner tone="info">{t("attendance.close.attestNote")}</Banner>}
      <Checks
        label={t("attendance.close.confirmButton")}
        items={[{ id: "attest", label: t("attendance.close.attestLabel") }]}
        value={attest}
        onChange={setAttest}
      />
    </Composer>
  );
}
