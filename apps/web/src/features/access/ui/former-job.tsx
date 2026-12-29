// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { ACCESS_READS, keepRoles, type AccessEffective } from "../api";

/** Somebody left one job here and works on in another: their roles from before are looked at once, and what is left stays. */
export function FormerJob({ accountId, job, onKept }: { accountId: string; job: NonNullable<AccessEffective["former_job"]>; onKept: (said: string) => void }) {
  const keep = useCommand({
    run: (id: string) => keepRoles(id),
    invalidates: [...ACCESS_READS, "/api/v1/me/action-inbox"],
    settle: true,
    onSuccess: () => onKept(t("access.former.kept")),
  });
  return (
    <>
      <Banner actions={<Button pending={keep.isPending} onClick={() => keep.mutate(accountId)}>{t("access.former.keep")}</Button>}>
        {t("access.former.check", { company: job.company, date: fmtDate(job.last_day) })}
      </Banner>
      <CommandError error={keep.error} />
    </>
  );
}
