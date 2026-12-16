// Korean copy for `uiSetupRail.` ids (apps/web/src/ui/setup-rail). Rules: the header of ../ko.ts and packages/i18n/GUIDE.md.
import type { enUiSetupRail } from "../en/ui-setup-rail";
export const koUiSetupRail: Record<keyof typeof enUiSetupRail, string> = {
  "uiSetupRail.progress": "{done, number}/{total, number} 완료",
  "uiSetupRail.state.todo": "필요",
  "uiSetupRail.state.done": "완료",
  "uiSetupRail.state.attention": "확인",
  "uiSetupRail.state.blocked": "차단",
  "uiSetupRail.col.order": "순서",
  "uiSetupRail.col.group": "구분",
  "uiSetupRail.col.step": "단계",
  "uiSetupRail.col.state": "상태",
  "uiSetupRail.col.detail": "현황",
  "uiSetupRail.col.owner": "담당",
  "uiSetupRail.fact.why": "근거",
  "uiSetupRail.progress.step": "{n, number} {step} · {state}",
  "uiSetupRail.status.selected": "선택 {n, number} {step}",
  "uiSetupRail.status.remaining": "{locked, plural, =0 {남은 {count, number}단계} other {남은 {count, number}단계 중 잠김 {locked, number}}}",
};