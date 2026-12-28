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
  "importChanges.ownRecord": "본인 행 · 다른 담당자가 처리합니다",
  "importChanges.makersRecord": "가져온 사람 본인의 행 · 다른 담당자가 처리합니다",
};