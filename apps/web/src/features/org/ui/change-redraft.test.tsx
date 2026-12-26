// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { redraftChange, submitDraft } from "../api";
import { ChangeRedraft } from "./change-redraft";
import { arrivedNote } from "./use-org-change-record";

type Command = { run: (submit: boolean, key: string) => Promise<object>; onSuccess: (out: object) => void };
const seen = vi.hoisted(() => ({ command: undefined as unknown, went: vi.fn() }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (command: unknown) => { seen.command = command; return { mutate: vi.fn(), isPending: false }; } }));
vi.mock("@tanstack/react-router", async (original) => ({ ...(await original<typeof import("@tanstack/react-router")>()), useNavigate: () => seen.went }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), redraftChange: vi.fn(async () => ({ id: "next" })), submitDraft: vi.fn() }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => void vi.clearAllMocks());

const d = { id: "old", code: "OC-2026-0007", kind: "REORG", status: "REJECTED", effectiveDate: "2026-12-01", target: { kind: "ORG_UNIT", ref: "unit", label: "Team" }, reason: "Merge",
  proposal: [], approvalSteps: [], events: [], settlementItems: [] } as unknown as components["schemas"]["OrgChangeDetail"];

/** Where the form goes once its command has run. */
async function redraft(submit: boolean) {
  renderToStaticMarkup(<ChangeRedraft d={d} title="Team" onClose={() => {}} />);
  const { run, onSuccess } = seen.command as Command;
  onSuccess(await run(submit, "key"));
  return seen.went.mock.calls[0]![0] as { params: object; search: { done: Parameters<typeof arrivedNote>[0]; unsent?: boolean } };
}

test.each([
  ["sent", { done: "redrafted" }],
  ["unsent", { done: "drafted", unsent: true }],
  ["unread", { done: "unread" }],
  ["busy", { done: "busy" }],
] as const)("a redraft whose check says %s opens its draft with that answer", async (outcome, search) => {
  vi.mocked(submitDraft).mockResolvedValue(outcome);
  expect(await redraft(true)).toMatchObject({ params: { id: "next" }, search });
  expect(submitDraft).toHaveBeenCalledExactlyOnceWith("next");
});

test("a redraft that is only saved is never sent", async () => {
  expect((await redraft(false)).search).toEqual({ done: "drafted" });
  expect(redraftChange).toHaveBeenCalledOnce();
  expect(submitDraft).not.toHaveBeenCalled();
});

test("a redraft a warning or other work stopped is told as a stop: saved, not sent, and what to do next", () => {
  const note = (done: Parameters<typeof arrivedNote>[0]) => arrivedNote(done, d, { title: "Team", routed: true, today: "2026-12-24" });
  const saved = t("orgChange.receipt.drafted", { code: d.code });
  expect(note("unread")).toEqual({ tone: "danger", message: `${saved} · ${t("org_change.refuse.warning_unacknowledged")}` });
  expect(note("busy")).toEqual({ tone: "danger", message: `${saved} · ${t("orgChange.busy")}` });
  expect(note("drafted")).toEqual({ message: saved });
});

test("a form that sent its change says what else is open to the department", () => {
  const warnings = [{ code: "OTHER_OPEN_CHANGE", label: "", count: 1, changes: [] }];
  const sent = { ...d, status: "IN_APPROVAL" as const, preflight: { warnings: [...warnings, { code: "ACCESS_ENDS", label: "" }] } as never };
  for (const done of ["submitted", "redrafted"] as const) expect(arrivedNote(done, sent, { title: "Team", routed: true, today: "2026-11-24" }).found).toEqual(warnings);
});
