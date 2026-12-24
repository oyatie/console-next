// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enOrgChangeAccess } from "../en/org-change-access";

export const koOrgChangeAccess = {
  "orgChange.access": "폐지 부서의 권한",
  "orgChange.access.line": "권한 {list}",
  "orgChange.access.move": "재지정 {count, number}건",
  "orgChange.access.end": "종료 {count, number}건",
  "orgChange.access.open": "미정 {count, number}건",
  "orgChange.access.unkept": "권한은 지정하지 못했습니다",
  "orgChange.access.state.UNDECIDED": "미정",
  "orgChange.access.state.ASKED": "{to|으로로} 재지정 요청",
  "orgChange.access.state.ENDS": "적용일에 종료",
  "orgChange.access.state.MOVES": "적용일에 {to|으로로} 재지정",
  "orgChange.access.state.ENDED": "종료됨",
  "orgChange.access.state.MOVED": "{to|으로로} 재지정됨",
  "orgChange.access.state.NOT_MOVED": "재지정하지 않음 · {why}",
  "orgChange.access.code.undecided": "적용일까지 지정하지 않음",
  "orgChange.access.code.access_denied": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChange.access.code.grant_exceeds_grantor": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChange.access.code.self_grant_forbidden": "지정한 사람에게 이 권한을 부여할 권한이 없음",
  "orgChange.access.code.access_changed": "지정한 뒤 권한 내용이 바뀜",
  "orgChange.access.code.place_moved": "지정한 뒤 재지정할 곳의 소속이 바뀜",
  "orgChange.access.code.scope_node_closed": "재지정할 곳이 폐지됨",
  "orgChange.access.code.scope_node_not_found": "재지정할 곳이 없음",
  "orgChange.access.code.scope_node_not_open": "재지정할 곳이 아직 열리지 않음",
  "orgChange.access.code.other": "재지정할 수 없음",
} satisfies Record<keyof typeof enOrgChangeAccess, string>;
