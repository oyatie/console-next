// Korean copy for `uiApprovalCard.` ids (ui/approval-card). Rules: the header of ../ko.ts and GUIDE.md.
// 반려 · 보완 요청 are bare openers on purpose (h1plus consistency pass): each opens a form whose commit is verb + object.
import type { enUiApprovalCard } from "../en/ui-approval-card";
export const koUiApprovalCard: Record<keyof typeof enUiApprovalCard, string> = {
  "uiApprovalCard.name": "임원 결재 카드",
  "uiApprovalCard.reject": "반려",
  "uiApprovalCard.return": "보완 요청",
  "uiApprovalCard.back": "돌아가기",
  "uiApprovalCard.reasonMissing": "사유 코드를 선택하면 누를 수 있습니다",
  "uiApprovalCard.underPointer": "포인터가 버튼을 벗어나거나 다른 곳을 누르면 결재할 수 있습니다.",
};