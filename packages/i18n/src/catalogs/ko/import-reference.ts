// SPDX-License-Identifier: LicenseRef-Proprietary
// Korean copy for `importReference.` ids. Rules: the header of ../ko.ts and packages/i18n/GUIDE.md.
import type { enImportReference } from "../en/import-reference";

export const koImportReference: Record<keyof typeof enImportReference, string> = {
  "importReference.entities": "법인",
  "importReference.numbers": "사번 규칙",
  "importReference.reasons": "사유 코드",
  "importReference.failed": "{name} 정보를 불러오지 못했습니다.",
  "importReference.required": "필요한 기준 정보를 불러온 뒤 파일을 선택할 수 있습니다.",
};
