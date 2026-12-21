// Korean copy for `uiField.` ids (apps/web/src/ui/field): the 필수/선택 사항 marker every form label carries,
// the example prefix and the 자동 tag on server-computed values. Rules: the header of ../ko.ts.
import type { enUiField } from "../en/ui-field";
export const koUiField: Record<keyof typeof enUiField, string> = {
  "uiField.valueMissing": "필수 항목입니다.",
  "uiField.typeMismatch": "올바른 형식으로 입력하십시오.",
  "uiField.patternMismatch": "지정된 형식에 맞게 입력하십시오.",
  "uiField.tooShort": "입력한 내용이 너무 짧습니다.",
  "uiField.tooLong": "입력한 내용이 너무 깁니다.",
  "uiField.rangeUnderflow": "최솟값 이상으로 입력하십시오.",
  "uiField.rangeOverflow": "최댓값 이하로 입력하십시오.",
  "uiField.stepMismatch": "허용된 간격에 맞게 입력하십시오.",
  "uiField.badInput": "올바른 값을 입력하십시오.",
  "uiField.moneyFraction": "원 미만 단위는 없습니다. 원 단위로 입력하십시오.",
  "uiField.example": "예: {example}",
  "uiField.derived": "자동",
  "uiField.overridden": "직접 수정",
  "uiField.override": "수정",
  "uiField.override.label": "{label} 직접 수정",
  "uiField.revert": "자동 값으로 다시 계산",
  "uiField.copyUrlFailed": "주소를 복사하지 못했습니다. 주소를 선택해 직접 복사하십시오.",
  "uiField.copyUrl": "주소 복사",
  "uiField.copiedUrl": "주소를 복사했습니다",
};