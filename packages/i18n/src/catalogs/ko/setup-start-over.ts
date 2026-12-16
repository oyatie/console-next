// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enSetupStartOver } from "../en/setup-start-over";
export const koSetupStartOver: Record<keyof typeof enSetupStartOver, string> = {
  "setup.startOver.open": "시작부터 다시",
  "setup.startOver.title": "설정을 시작부터 다시 할까요?",
  "setup.startOver.runs": "가져오기 {count, number}건을 되돌립니다",
  "setup.startOver.people": "직원 {count, number}명의 등록을 취소합니다",
  "setup.startOver.structure": "법인 {entities, number}개, 사업장 {workplaces, number}개, 부서 {departments, number}개를 삭제합니다",
  "setup.startOver.kept": "계정과 권한, 동의한 약관은 그대로 둡니다",
  "setup.startOver.confirm": "시작부터 다시",
  "setup.startOver.running": "시작부터 다시 하는 중 · 가져오기 {runs, number}/{runsTotal, number} · 직원 {people, number}/{peopleTotal, number}",
  "setup.startOver.done": "설정을 처음 상태로 되돌렸습니다. 새로 입력하거나 가져오십시오.",
  "setup.startOver.failed": "시작부터 다시 하지 못했습니다. 바뀐 것은 없습니다.",
};
