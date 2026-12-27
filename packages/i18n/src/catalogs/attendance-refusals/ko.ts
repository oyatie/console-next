// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enAttendanceRefusals } from "./en";

export const koAttendanceRefusals: Record<keyof typeof enAttendanceRefusals, string> = {
  "attendance.refuse.missing_grant": "근태를 기록할 권한이 없어 처리하지 않았습니다. 권한 관리 담당자에게 해당 직원의 근태 기록 권한을 요청하십시오.",
  "attendance.refuse.console_clock_out_disabled": "적용된 근태 정책에서는 콘솔에서 출퇴근을 기록할 수 없습니다.",
  "attendance.refuse.not_employed": "재직 중인 직원만 자신의 출퇴근을 기록할 수 있습니다.",
  "attendance.refuse.no_open_shift": "진행 중인 근무가 없어 기록하지 않았습니다. 근무를 시작한다면 출근을 기록하십시오.",
  "attendance.refuse.long_shift": "출근한 지 오래되어 퇴근을 바로 기록하지 않았습니다. 지금 퇴근한다면 퇴근 기록을 다시 누르십시오.",
  "attendance.refuse.already_clocked_in": "이미 출근한 상태여서 기록하지 않았습니다. 출퇴근 기록이 사실과 다르면 근태 담당자에게 정정을 요청하십시오.",
};
