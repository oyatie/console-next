// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enOrgChangeRefusals } from "../en/org_change";
export const koOrgChangeRefusals: Record<keyof typeof enOrgChangeRefusals, string> = {
  "org_change.refuse.not_drafter": "이 조직 변경은 기안자만 수정해 다시 상신할 수 있고, 회수는 기안자나 조직 변경 관리 권한이 있는 사람만 할 수 있습니다. 기안자에게 요청하십시오.",
  "org_change.refuse.reason_required": "사유를 입력하십시오. 사유는 기안자에게 전달되고 기록에 남습니다.",
  "org_change.refuse.missing_grant": "조직 변경에 필요한 권한이 없거나 만료되어 처리하지 않았습니다. 권한 관리 담당자에게 필요한 권한을 확인해 달라고 요청하십시오.",
  "org_change.refuse.identity_unbound": "요청자 또는 결정자의 본인 정보를 확인할 수 없어 거부했습니다. 계정 관리 권한이 있는 담당자에게 계정을 인사카드에 연결하거나 동일인 확인을 완료해 달라고 요청하십시오.",
};