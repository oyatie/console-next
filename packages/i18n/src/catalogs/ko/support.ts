// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enSupport } from "../en/support";
import { koPlatformRequests } from "./platform-requests";
export const koSupport: Record<keyof typeof enSupport, string> = {
  ...koPlatformRequests,
  "support.refuse.step_up_required": "등록된 보안 키로 본인임을 다시 확인하십시오.",
  "support.refuse.requester_cannot_approve": "요청자는 승인할 수 없습니다. 다른 공급사 운영자에게 승인을 요청하십시오.",
  "support.refuse.no_second_operator": "보안 키가 등록된 다른 공급사 운영자가 필요합니다. 운영자 추가를 요청하십시오.",
  "support.refuse.not_tenant_approved": "고객의 지원 접근 승인이 필요합니다. 승인이 완료된 뒤 시작하십시오.",
  "support.refuse.request_expired": "승인 대기 시간이 지났습니다. 지원 접근을 다시 요청하십시오.",
  "support.refuse.session_ended": "종료된 지원 세션입니다. 지원이 더 필요하면 고객에게 새 승인을 요청하십시오.",
  "support.refuse.session_expired": "승인된 지원 시간이 끝났습니다. 지원 접근을 다시 요청하십시오.",
  "support.refuse.read_only": "지원 세션은 조회만 허용합니다. 변경이 필요하면 고객 담당자에게 요청하십시오.",
  "support.refuse.out_of_scope": "고객이 승인한 조회 범위를 벗어났습니다. 필요한 범위로 지원 접근을 다시 요청하십시오.",
  "support.refuse.reveal_not_granted": "고객이 이 개인정보의 열람을 허용하지 않았습니다. 가려진 정보로 확인하거나 고객 담당자에게 문의하십시오.",
  "support.refuse.no_tenant_approver": "지원 접근을 승인할 계정이 없습니다. 고객 계정에서 지원 접근 승인 권한을 가진 담당자를 지정하십시오."
};