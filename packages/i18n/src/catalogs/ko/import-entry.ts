// SPDX-License-Identifier: LicenseRef-Proprietary
// Korean copy for `importEntry.` ids (features/import/ui/sheet-entry.tsx): people typed or pasted into the import's web sheet.
import type { enImportEntry } from "../en/import-entry";
export const koImportEntry: Record<keyof typeof enImportEntry, string> = {
  "importEntry.upload": "파일로 가져오기",
  "importEntry.open": "시트에 입력",
  "importEntry.title": "직원 시트",
  "importEntry.row": "행",
  "importEntry.status": "확인",
  "importEntry.cell": "{row, number}행 {field}",
  "importEntry.filled": "{row, number}행 {field}: {value}",
  "importEntry.back": "시트로 돌아가기",
  "importEntry.hidden": "{row, number}행 {field}: 입력됨, 가려짐",
  "importEntry.ok": "준비됨",
  "importEntry.bad": "문제 {count, number}건",
  "importEntry.required": "필수인데 비어 있습니다",
  "importEntry.notListed": "목록에 없는 값입니다",
  "importEntry.filter": "표시할 행",
  "importEntry.all": "전체 {count, number}",
  "importEntry.problems": "문제 있음 {count, number}",
  "importEntry.add": "행 추가",
  "importEntry.remove": "행 삭제",
  "importEntry.undo": "되돌리기",
  "importEntry.draft": "이 탭의 임시 저장에는 주민등록번호·외국인등록번호를 남기지 않습니다. 새로고침한 뒤에는 다시 입력하십시오.",
  "importEntry.empty": "직원을 한 명 이상 입력하십시오",
  "importEntry.fix": "문제로 표시된 칸 {count, number}개를 먼저 수정하십시오",
};
