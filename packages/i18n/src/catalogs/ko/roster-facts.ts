// SPDX-License-Identifier: LicenseRef-Proprietary
// Korean copy for `rosterFacts.` ids. Rules: the header of ../ko.ts and packages/i18n/GUIDE.md.
import type { enRosterFacts } from "../en/roster-facts";

export const koRosterFacts: Record<keyof typeof enRosterFacts, string> = {
  "rosterFacts.residenceStatus": "비자분류",
  "rosterFacts.firstHire": "최초입사일",
  "rosterFacts.leaveBase": "연차적용일",
  "rosterFacts.leaveBasis": "연차정산",
  "rosterFacts.leaveBasis.HIRE_DATE": "입사일 기준",
  "rosterFacts.leaveBasis.FISCAL_YEAR": "회계연도 기준",
  "rosterFacts.qualifications": "자격증",
  "rosterFacts.qualifications.hint": "쉼표로 구분해 입력",
  "rosterFacts.severanceInterim": "퇴직금 중도정산일",
  "rosterFacts.bankAccount": "급여 계좌",
  "rosterFacts.bankAccount.registered": "등록됨",
  "rosterFacts.bankAccount.missing": "미등록",
  "rosterFacts.clear": "{field} 입력 해제",
};
