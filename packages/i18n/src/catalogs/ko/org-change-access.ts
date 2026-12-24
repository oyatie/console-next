// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enOrgChangeAccess } from "../en/org-change-access";

export const koOrgChangeAccess = {
  "orgChangeAccess.title": "폐지 부서의 권한",
  "orgChangeAccess.line": "권한 {list}",
  "orgChangeAccess.move": "재지정 {count, number}건",
  "orgChangeAccess.end": "종료 {count, number}건",
  "orgChangeAccess.open": "미정 {count, number}건",
  "orgChangeAccess.leave": "종료 유지",
  "orgChangeAccess.unkept": "권한은 지정하지 못했습니다",
  "orgChangeAccess.state.UNDECIDED": "미정",
  "orgChangeAccess.state.ASKED": "{to|으로로} 재지정 요청",
  "orgChangeAccess.state.ENDS": "적용일에 종료",
  "orgChangeAccess.state.MOVES": "적용일에 {to|으로로} 재지정",
  "orgChangeAccess.state.ENDED": "종료됨",
  "orgChangeAccess.state.MOVED": "{to|으로로} 재지정됨",
  "orgChangeAccess.state.NOT_MOVED": "재지정하지 않음 · {why}",
  "orgChangeAccess.code.undecided": "적용일까지 지정하지 않음",
  "orgChangeAccess.code.access_denied": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChangeAccess.code.grant_exceeds_grantor": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChangeAccess.code.self_grant_forbidden": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChangeAccess.code.access_changed": "지정한 뒤 권한 내용이 바뀜",
  "orgChangeAccess.code.place_moved": "지정한 뒤 재지정할 곳의 소속이 바뀜",
  "orgChangeAccess.code.scope_node_closed": "재지정할 곳이 폐지됨",
  "orgChangeAccess.code.scope_node_not_found": "재지정할 곳이 없음",
  "orgChangeAccess.code.scope_node_not_open": "재지정할 곳이 아직 열리지 않음",
  "orgChangeAccess.code.other": "재지정할 수 없음",
} satisfies Record<keyof typeof enOrgChangeAccess, string>;
