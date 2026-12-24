// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { APPROVAL_ROLE, label } from "../../../lib/labels";
import { approvedNote } from "../../../reference/org/found";
import { noteChange } from "../../../reference/org/ui/use-change-note";

type Detail = components["schemas"]["OrgChangeDetail"];

/** The last approval from the inbox takes the row with it, so what its check found stands in a receipt there. */
export function noteApproved(d: Detail, now: Detail) {
  if (now.status !== "APPROVED") return;
  const role = label(APPROVAL_ROLE, d.approvalSteps.find((s) => s.decision === "PENDING")?.roleKey ?? "");
  noteChange({ id: d.id, code: d.code, on: "inbox", ...approvedNote(d, t("orgChange.decided.APPROVED", { role, code: d.code }), now) });
}
