// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError } from "../../../reference/authz/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { FeedRow } from "../domain/feed";
import { HistoryPage } from "./history-page";
import { UndoBatch, UndoPeople } from "./undo-batch";

const command = vi.hoisted(() => ({ error: null as unknown }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ error: command.error, isPending: false, mutate: vi.fn() }) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: React.ReactNode }) => <>{children}</> }));
vi.mock("../../../lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../../lib/query")>();
  return { ...actual, get: (...args: Parameters<typeof actual.get>) => ({ ...actual.get(...args), path: args[0] }) };
});
const data = new Map<string, unknown>();
const failed = new Map<string, unknown>();
vi.mock("@tanstack/react-query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@tanstack/react-query")>();
  return { ...actual, useQuery: (q: { path: string }) => ({ data: data.get(q.path), error: failed.get(q.path) ?? null, isPending: false }), useQueryClient: () => ({ getQueryState: () => undefined }) };
});
beforeAll(() => loadCatalog("ko"));

test("history names the actual action and actor, offers period/actor filters and omits refused undo controls", () => {
  command.error = null;
  data.set("/api/v1/org-structure/batches", { items: [{ id: "renamed", kind: "APPLY", undoes: null, undone_by: "undo", undoable: false,
    actor_id: "me", actor_name: "김인사", actions: ["org_unit.setup_rename"], unit_names: ["품질관리팀"], created_at: "2026-10-06T00:00:00Z", units: [{ org_unit_id: "quality", version: 2, op_index: 0 }] }] });
  data.set("/api/v1/entity-setup/batches", { items: [{ id: "registered", kind: "APPLY", change_mode: "SETUP", records: 1, undoable: false,
    actor_id: "other", actor_name: "박담당", registration_action: "legal_entity.create", target_names: ["주식회사 새온"], actions: ["CREATE_ENTITY"], created_at: "2026-10-05T00:00:00Z" }] });
  data.set("/api/v1/org-changes", { items: [] });
  data.set("/api/v1/org-structure", { entities: [] });
  const html = renderToStaticMarkup(<HistoryPage />);
  expect(html).toContain(t("orgHistory.batch.org", { count: 1, actions: "이름 변경" }));
  expect(html).toContain("품질관리팀");
  expect(html).toContain("김인사");
  expect(html).toContain("박담당");
  expect(html).toContain("주식회사 새온");
  expect(html).toContain("법인 등록");
  expect(html).toContain(`aria-label="${t("orgHistory.filter.recorded")} ${t("common.dateRange.all")}"`);
  expect(html).not.toContain(t("uiField.optional"));
  expect(html).toContain("누가");
  expect(html).toContain('data-pattern="list-record"');
  expect(html).toContain(t("orgHistory.title"));
  expect(html).not.toContain(t("orgHistory.undo") + "</button>");
  expect(html).toContain(t("orgHistory.block.undone"));
  expect(html).toContain(t("orgHistory.block.registration"));
  expect(html.split(t("orgHistory.foot", { count: 2, undoable: 0 }))).toHaveLength(2);
});

test("history draws one line per batch under its day, and undo or the reason it waits", () => {
  const batch = (id: string, at: string, over: object) => ({ id, kind: "APPLY", undoes: null, undone_by: null, undoable: true, actor_id: "me", actor_name: "Mun Seoyeon", actions: ["org_unit.setup_create"],
    unit_names: ["Production 1"], created_at: at, units: [{ org_unit_id: `${id}-unit`, version: 1, op_index: 0 }], ...over });
  data.set("/api/v1/org-structure/batches", { items: [
    batch("now", "2026-11-09T07:40:00Z", {}),
    batch("reverted", "2026-11-09T07:21:00Z", { kind: "UNDO", undoable: false, undoes: "wrong" }),
    batch("wrong", "2026-11-08T06:58:00Z", { undoable: false, undone_by: "reverted" }),
  ] });
  data.set("/api/v1/entity-setup/batches", { items: [{ id: "places", kind: "APPLY", change_mode: "SETUP", records: 40, undoable: true, undo_blocked_by: "DEPARTMENTS",
    actor_id: "me", actor_name: "Mun Seoyeon", target_names: ["HQ", "North plant", "South plant", "East centre"], actions: ["CREATE_WORKPLACE"], created_at: "2026-11-06T04:20:00Z" }] });
  data.set("/api/v1/org-changes", { items: [{ id: "c1", code: "OC-2026-0402", kind: "NEW", status: "APPROVED", target: { kind: "ORG_UNIT", ref: "u", label: "Assembly 3" }, effectiveDate: "2999-12-01", reason: "", headcount: 0, siteCount: 0, teamCount: 0,
    draftedBy: "me", draftedByName: "Mun Seoyeon", createdAt: "2026-11-09T08:10:00Z", updatedAt: "2026-11-09T08:10:00Z" }] });
  data.set("/api/v1/org-structure", { entities: [] });
  const html = renderToStaticMarkup(<HistoryPage />);
  const days = html.split('scope="rowgroup"').slice(1);
  expect(days).toHaveLength(3);
  expect(days[0]!.match(/data-id=/g)).toHaveLength(3);
  const row = (id: string) => html.match(new RegExp(`<tr data-id="${id}".*?</tr>`, "s"))![0];
  // A row stands under its day, so it says the clock alone; an undo says the day of the batch it undid.
  expect(row("org:now")).toContain(">16:40</time>");
  expect(row("org:reverted")).toContain(t("orgHistory.batch.undoneAt", { at: `${fmtDate("2026-11-08")} 15:58` }));
  expect(html).not.toContain("KST");
  const made = t("orgHistory.batch.org", { count: 1, actions: t("enum.orgHistoryAction.org_unit.setup_create") });
  expect(row("org:now")).toContain(`aria-label="${t("orgHistory.undoLabel", { target: made })}"`);
  expect(row("org:reverted")).toContain(t("orgHistory.batch.undo", { what: made }));
  expect(row("org:reverted")).not.toContain("<button");
  expect(row("org:wrong")).toContain(t("orgHistory.block.undone"));
  expect(row("entity:places")).toContain(t("orgHistory.block.departments"));
  expect(row("entity:places")).not.toContain("<button");
  expect(row("entity:places")).toContain(t("orgHistory.target.units", { names: "HQ, North plant, South plant", more: 37 }));
  expect(row("change:c1")).toContain(t("orgHistory.block.governed"));
  expect(row("change:c1")).toContain(t("orgHistory.written", { name: "Mun Seoyeon" }));
  expect(html).not.toContain(t("orgHistory.drafted", { name: "Mun Seoyeon" }));
  expect(renderToStaticMarkup(<HistoryPage routed />)).toContain(t("orgHistory.drafted", { name: "Mun Seoyeon" }));
  // The next scheduled change is named above the list, with a way to it.
  const strip = html.slice(html.indexOf('data-tone="info" data-placement="page"')).split(t("orgHistory.scheduledOpen"))[0]!;
  expect(strip).toContain("OC-2026-0402");
  expect(strip).toContain(t("orgHistory.scheduled", { count: 1 }));
});

const batchRow: FeedRow = { id: "org:batch", source: "org", at: "2026-10-06T00:00:00Z", kind: "APPLY", units: ["품질팀"], count: 1, actor: null, undo: { batchId: "batch" } };

test("a refused undo keeps its reason once the re-read batch cannot go any more", () => {
  command.error = new ApiError(409, "undo_conflict", "undo_conflict");
  const html = renderToStaticMarkup(<UndoBatch row={{ ...batchRow, undo: { block: "later" } }} target="품질팀" />);
  command.error = null;
  expect(html).toContain(t("orgHistory.refused.undo_conflict"));
  expect(html).not.toContain("<button");
});

test.each(["undo_conflict", "undo_unit_in_use", "record_in_use", "batch_already_undone", "undo_blocked"] as const)("undo refusal %s names its remedy", code => {
  command.error = new ApiError(409, code, code);
  const html = renderToStaticMarkup(<UndoBatch row={batchRow} target="품질팀" />);
  expect(html).toContain('role="alert"');
  expect(html).toContain(t(`orgHistory.refused.${code}`));
  command.error = null;
});

test("the open batch says how many people its undo moves, or what has to go first", () => {
  const people = (source: FeedRow["source"]) => renderToStaticMarkup(<UndoPeople source={source} batchId="batch" />);
  data.set("/api/v1/org-structure/batches/{batchId}/undo", { people: 3 });
  data.set("/api/v1/entity-setup/batches/{batchId}/undo", { people: 0 });
  expect(people("org")).toBe(t("orgHistory.pane.effect.people", { count: 3 }));
  expect(people("entity")).toBe(t("orgHistory.pane.effect.people", { count: 0 }));
  failed.set("/api/v1/org-structure/batches/{batchId}/undo", new ApiError(409, "undo_unit_in_use", "in use"));
  expect(people("org")).toBe(t("orgHistory.refused.undo_unit_in_use"));
});
