// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import type { StepFrame } from "./exit-foot";
import { ConfirmForm } from "./exit-confirm";

const shown = vi.hoisted(() => ({ fields: false }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { protected_periods: [] } }), keepPreviousData: (data: unknown) => data }));
vi.mock("../../../lib/pure/today", () => ({ todayKst: () => "2026-10-24" }));
vi.mock("./use-exit-command", () => ({ useExitCommand: () => ({ locked: false }) }));
vi.mock("./exit-foot", () => ({ StepFrame: (p: ComponentProps<typeof StepFrame>) => <>{p.consequence}{p.blocked?.reason}<Button>{commitLabel(p.action)}</Button>{shown.fields && p.children}</> }));
vi.mock("../../../lib/reason-codes", () => ({ useExitClass: () => null, reasonLabel: (_: string, code: string) => code }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => () => false }));
vi.mock("../../../reference/reason/ui/reason-code-field", () => ({ ReasonCodeField: () => <i>asks</i> }));
vi.mock("./ops-exit-note", () => ({ OpsExitNote: () => null }));
beforeAll(() => loadCatalog("ko"));

test.each([
  ["2026-10-24", "2026. 10. 25.", true],
  ["2026-10-23", "2026. 10. 24.", false],
  ["2026-10-26", "2026. 10. 27.", true],
])("HR confirmation for last working day %s uses the derived retirement date", (last, date, scheduled) => {
  const c = { id: last, employee_id: "person", employee_name: "경계직원", effective_exit_date: last, protected_periods: [] } as unknown as ComponentProps<typeof ConfirmForm>["c"];
  const html = renderToStaticMarkup(<ConfirmForm c={c} hq={false} onDone={() => {}} />);
  expect(html).toContain(`${date}자로 퇴직 처리${scheduled ? "하도록 예약합니다" : "합니다"}`);
  expect(html).toContain(scheduled ? "퇴직 1명 예약" : "퇴직 1명 적용");
});

test("a reason the reader is not shown is named as reported and never asked for again", () => {
  shown.fields = true;
  const c = { id: "case", employee_id: "person", employee_name: "Synthetic", effective_exit_date: "2026-10-24", reported_at: "2026-10-20T09:00:00Z", site_manager_note: "", protected_periods: [] };
  const show = (over: object) => renderToStaticMarkup(<ConfirmForm c={{ ...c, ...over } as unknown as ComponentProps<typeof ConfirmForm>["c"]} hq={false} onDone={() => {}} />);
  const withheld = show({ reason_withheld: true });
  expect(withheld).toContain(t("exit.reason.withheld"));
  expect(withheld).not.toContain("<i>asks</i>");
  expect(withheld).not.toContain(t("exit.error.exit_reason_required"));
  // Withheld as well, but nobody reported one: whoever confirms has to say it.
  const missing = show({ reason_withheld: true, reason_missing: true });
  expect(missing).toContain("<i>asks</i>");
  expect(missing).toContain(t("exit.error.exit_reason_required"));
  expect(missing).not.toContain(t("exit.reason.withheld"));
  const open = show({});
  expect(open).toContain("<i>asks</i>");
  expect(open).toContain(t("exit.error.exit_reason_required"));
  expect(open).not.toContain(t("exit.reason.withheld"));
});
