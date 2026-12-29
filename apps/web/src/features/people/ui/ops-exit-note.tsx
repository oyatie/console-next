// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { useLinkedAccount } from "./use-linked-account";

/**
 * The ops account's banner on this employee's exit (governance-03): the same lookup as the card below. There is no
 * ops handover yet, so the exit is not blocked; the sheet says the account stays and where its link is changed.
 */
export function OpsExitNote({ employeeId }: { employeeId: string }) {
  const { linked } = useLinkedAccount({ id: employeeId });
  return linked?.is_tenant_ops ? <Banner tone="warn">{t("accounts.ops.exitNote")}</Banner> : null;
}
