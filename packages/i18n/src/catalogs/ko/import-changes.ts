// Korean copy for `importChanges.` ids (features/import/ui/changed-cells.tsx): the cells a file changes for people
// already on file (spec E7-update).
import type { enImportChanges } from "../en/import-changes";
export const koImportChanges: Record<keyof typeof enImportChanges, string> = {
  "importChanges.title": "바뀐 칸 {cells, number} · 사람 {people, number}",
  "importChanges.changed": "바뀜 {n, number}",
  "importChanges.same": "그대로 {n, number}",
  "importChanges.open": "선택할 것 {n, number}",
  "importChanges.col.number": "사번",
  "importChanges.col.name": "이름",
  "importChanges.col.field": "칸",
  "importChanges.col.now": "지금",
  "importChanges.col.file": "파일",
  "importChanges.col.record": "기록",
  "importChanges.correction": "정정",
  "importChanges.placed": "배치",
  "importChanges.staged": "파일의 값으로 기록",
  "importChanges.phoneMiddle": "{phone} (가운데 번호 변경)",
  "importChanges.order.TRANSFER": "{n, number}명 전보 발령 작성",
  "importChanges.order.PROMOTE": "{n, number}명 직위 변경 발령 작성",
  "importChanges.openPerson": "인사카드 열기",
  "importChanges.route.placement": "미배치 처리에서 배치합니다",
  "importChanges.route.former": "퇴직자의 기록은 그대로 둡니다",
  "importChanges.route.employment_type": "고용형태를 먼저 입력하십시오",
  "importChanges.route.started": "이미 입사한 직원입니다. 입사하지 않았으면 등록을 취소하고, 파일이 틀렸으면 그대로 둡니다",
  "importChanges.route.pre_hire": "입사일에 재직으로 바뀝니다",
  "importChanges.route.own_record": "본인의 기록은 다른 담당자가 정정합니다",
  "importChanges.route.not_exit": "퇴직 날짜로 쓰지 않았습니다",
};