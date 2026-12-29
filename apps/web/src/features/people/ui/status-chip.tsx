// SPDX-License-Identifier: LicenseRef-Proprietary
import { EMPLOYEE_STATUS, labeled } from "../../../lib/labels";
import { Chip } from "../../../ui/chip";

export function StatusChip({ status }: { status?: string | null }) {
  const st = labeled(EMPLOYEE_STATUS, status ?? "UNKNOWN");
  // active is the quiet default (plain text); every other state stands out as a chip.
  return status === "ACTIVE" ? <bdi className="muted">{st.label}</bdi> : <Chip tone={st.tone}>{st.label}</Chip>;
}
