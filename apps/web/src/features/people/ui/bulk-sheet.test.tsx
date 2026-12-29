// SPDX-License-Identifier: LicenseRef-Proprietary
import { cloneElement, type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { bulkBlock, type Row } from "../domain/bulk";
import type { Button, Form } from "../../../ui/button/button";
import type { Sheet } from "../../../ui/sheet/sheet";
import { BulkSheet } from "./bulk-sheet";
import type { Recorded } from "./use-bulk-command";
import { todayKst } from "../../../lib/pure/today";

const view = vi.hoisted(() => ({
  cursor: 0, draft: {}, recorded: [] as Recorded[], ready: true, rows: [] as Row[], stale: [] as string[],
  buttons: [] as Parameters<typeof Button>[0][], forms: [] as Parameters<typeof Form>[0][], send: vi.fn(), phase: "OPERATING",
}));
vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return { ...actual, useState: (initial: unknown) => view.cursor++ === 1 ? [view.draft, vi.fn()] : actual.useState(initial) };
});
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [], entities: [], phase: view.phase }, isSuccess: true }) }));
vi.mock("./use-bulk-rows", () => ({ useBulkRows: () => ({ rows: view.rows, lines: [], ready: view.ready, progress: { done: 0, total: 1 } }) }));
vi.mock("../../../lib/reason-codes", () => ({ reasonCodesQuery: vi.fn(), useReasonCodesReady: () => true }));
vi.mock("./use-bulk-command", () => ({ useBulkCommand: () => ({ recorded: view.recorded, recordedIds: new Set(), refused: new Map(view.stale.map((id) => [id, { code: "stale_record", message: "" }])), stale: view.stale.length > 0, left: { done: 0, failed: null, unsent: 0 }, send: view.send }) }));
// React Aria portals are covered by E2E; keep this unit proof on the composer's actual footer.
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: (p: Parameters<typeof Sheet>[0]) => <>{cloneElement(p.children as ReactElement, undefined, null)}{p.notice}{p.consequence}{p.actions}</> }));
vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return { ...actual,
    Button: (p: Parameters<typeof Button>[0]) => { view.buttons.push(p); return <actual.Button {...p} />; },
    Form: (p: Parameters<typeof Form>[0]) => { view.forms.push(p); return <actual.Form {...p} />; },
  };
});
beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  view.cursor = 0; view.recorded = []; view.phase = "OPERATING"; view.ready = true; view.rows = []; view.stale = []; view.buttons = []; view.forms = []; view.send.mockClear();
  view.draft = { text: "", kind: "TRANSFER", unitId: "unit", position: "", date: "2099-12-31", code: "OTHER", comment: "Assignment" };
});
const input = () => ({ missing: [] as string[], errorLines: 0, count: 1, checking: false, failed: false, progress: { done: 1, total: 1 } });
test.each([
  [{ missing: ["Kind", "Date"] }, { id: "composer.missing", params: { fields: "Kind, Date" } }],
  [{ count: 0, errorLines: 2 }, { id: "bulk.errorsLeft", params: { count: 2 } }],
  [{ checking: true }, { id: "bulk.paste.checking", params: { done: 1, total: 1 } }],
  [{ failed: true, checking: true }, { id: "bulk.paste.failed" }],
  [{ count: 0 }, { id: "bulk.noTargets" }],
] as const)("bulk appointment refusal %j is exact", (change, expected) => {
  expect(bulkBlock({ ...input(), ...change })).toEqual(expected);
});
test.each([
  ["targets", {}, true, "bulk.paste.label"],
  ["kind", { kind: null }, false, "bulk.kind"],
  ["unit", { unitId: "" }, false, "bulk.unit"],
  ["position", { kind: "PROMOTE", position: "" }, false, "bulk.position"],
  ["date", { date: "" }, false, "bulk.date"],
  ["code", { code: null }, false, "lifecycle.reasonCode"],
  ["comment", { comment: " \u3000" }, false, "bulk.reason"],
] as const)("one missing %s is named once, never an invented target", (_field, change, paste, label) => {
  view.draft = { ...view.draft, ...change };
  const source = paste ? { paste: "" } : { picked: new Map<string, string>() };
  const html = renderToStaticMarkup(<BulkSheet source={source} onClose={vi.fn()} onDone={vi.fn()} />);
  expect(html).toContain(`>${t("composer.missing", { fields: t(label) })}<`);
});
test("complete appointments need no block", () => expect(bulkBlock(input())).toBeNull());
test("an empty roster has no invisible paste field, and its primary names the missing targets once", () => {
  const html = renderToStaticMarkup(<BulkSheet source={{ picked: new Map() }} onClose={vi.fn()} onDone={vi.fn()} />);
  const button = html.match(/<button[^>]*class="[^"]*btn--primary[^>]*>/)![0];
  expect(button).toContain('aria-disabled="true"');
  expect(button).toContain('type="button"');
  expect(button).not.toMatch(/\sdisabled=/);
  const id = button.match(/aria-describedby="([^"]+)"/)![1];
  expect(html).toContain(`id="${id}">${t("bulk.noTargets")}<`);
  expect(html.split(t("bulk.noTargets"))).toHaveLength(2);
});
test("unmatched rows get the line error rather than an invented missing item", () => {
  view.rows = [{ key: "1", merged: [], target: "", problem: "notFound" }];
  const html = renderToStaticMarkup(<BulkSheet source={{ picked: new Map([["gone", "Gone"]]) }} onClose={vi.fn()} onDone={vi.fn()} />);
  expect(html).toContain(t("bulk.errorsLeft", { count: 1 }));
  expect(html).not.toContain(t("composer.missing", { fields: "" }));
});
test.each([[["a"], ["b"]], [["a", "b"], []]])("records of %j changed: the rest can go without them while anybody is left", (stale, rest) => {
  view.rows = ["a", "b"].map((id) => ({ key: id, merged: [], target: "", employee: { id, name: id } as Row["employee"] }));
  view.stale = stale;
  const html = renderToStaticMarkup(<BulkSheet source={{ picked: new Map([["a", "a"], ["b", "b"]]) }} onClose={vi.fn()} onDone={vi.fn()} />);
  expect(html).toContain(t("bulk.stale.title", { count: stale.length }));
  const without = view.buttons.filter((b) => b.children === t("bulk.retryWithout", { count: stale.length }));
  expect(without).toHaveLength(rest.length);
  without[0]?.onClick?.({} as never);
  expect(view.send.mock.calls.map(([batches]) => batches[0].employee_ids)).toEqual(rest.length ? [rest] : []);
});
test("checking rows blocks the primary until they resolve, then permits submission", () => {
  view.ready = false;
  const props = { source: { picked: new Map([["one", "One"]]) }, onClose: vi.fn(), onDone: vi.fn() };
  const html = renderToStaticMarkup(<BulkSheet {...props} />);
  expect(html).toContain('aria-disabled="true"');
  expect(html).toContain(t("bulk.paste.checking", { done: 0, total: 1 }));
  view.cursor = 0; view.ready = true; view.rows = [{ key: "one", merged: [], target: "", unitId: "unit", employee: { id: "one", name: "One", status: "ACTIVE" } as Row["employee"] }];
  expect(renderToStaticMarkup(<BulkSheet {...props} />)).not.toContain('aria-disabled="true"');
  const commit = view.buttons.findLast((p) => p.variant === "primary")!;
  expect(commit.type).toBe("submit");
  const form = view.forms.findLast((p) => p.id === commit.form)!;
  expect(form).toBeDefined();
  expect(renderToStaticMarkup(<>{commit.children}</>)).toContain("전보 1명 예약");
  form.onSubmit(null);
  expect(view.send).toHaveBeenCalledExactlyOnceWith([{ event_type: "TRANSFER", employee_ids: ["one"], to_org_unit_id: "unit", effective_date: "2099-12-31", reason_code: "OTHER", comment: "Assignment" }]);
});
test("a header-only paste names the absence of people without inventing an empty field", () => {
  view.draft = { ...view.draft, text: "사번\t새 조직\t이름" };
  view.ready = false;
  const html = renderToStaticMarkup(<BulkSheet source={{ paste: "" }} onClose={vi.fn()} onDone={vi.fn()} />);
  expect(html).toContain(t("bulk.noTargets"));
  expect(html).not.toContain(t("composer.missing", { fields: "" }));
  expect(html).not.toContain(t("bulk.paste.checking", { done: 0, total: 1 }));
});

test("a paste handed over by an import opens filled in, its date and reason still asked", () => {
  view.cursor = 1_000;
  const html = renderToStaticMarkup(<BulkSheet source={{ paste: "E-1\tFinance\tSynthetic a", kind: "TRANSFER" }} onClose={vi.fn()} onDone={vi.fn()} />);
  // The unit (no line is read here), date, reason and note: neither the people nor the kind.
  expect(html).toContain(t("composer.missing", { fields: [t("bulk.unit"), t("bulk.date"), t("lifecycle.reasonCode"), t("bulk.reason")].join(", ") }));
  expect(renderToStaticMarkup(<>{view.buttons.findLast((p) => p.variant === "primary")!.children}</>)).toContain(t("enum.lifecycleEvent.TRANSFER"));
});

// A routine transfer or promotion applied today is not destructive: it commits in the primary tone.
test("a bulk appointment applied today commits in the primary tone", () => {
  view.draft = { ...view.draft, date: todayKst() };
  renderToStaticMarkup(<BulkSheet source={{ paste: "" }} onClose={vi.fn()} onDone={vi.fn()} />);
  expect(view.forms.length + view.buttons.length).toBeGreaterThan(0);
  expect(view.buttons.filter((b) => b.variant === "danger")).toEqual([]);
});

// During setup a bulk appointment applies today unless another day is picked, and asks no reason or note.
test("a bulk appointment in setup misses nothing for its date, reason or note", () => {
  const render = (phase: string) => {
    view.cursor = 0;
    view.phase = phase;
    view.draft = { ...view.draft, date: "", code: null, comment: "" };
    return renderToStaticMarkup(<BulkSheet source={{ paste: "" }} onClose={vi.fn()} onDone={vi.fn()} />);
  };
  // The empty paste is missing either way; after go-live the date, reason and note are missing too.
  const wait = (...ids: Parameters<typeof t>[0][]) => t("composer.missing", { fields: ids.map((id) => t(id)).join(", ") });
  expect(render("OPERATING")).toContain(wait("bulk.paste.label", "bulk.date", "lifecycle.reasonCode", "bulk.reason"));
  expect(render("SETUP")).toContain(`>${wait("bulk.paste.label")}<`);
});

test("the receipt counts whoever keeps the present department because of a later transfer", () => {
  const batch = { ids: ["a", "b"], count: 2, scheduled: false, batchId: "batch" };
  const drawn = (...recorded: Recorded[]) => {
    Object.assign(view, { cursor: 0, recorded });
    return renderToStaticMarkup(<BulkSheet source={{ picked: new Map([["c", "C"]]) }} onClose={vi.fn()} onDone={vi.fn()} />);
  };
  expect(drawn({ ...batch, stays: 1 }, { ...batch, stays: 2 })).toContain(t("bulk.recorded.stays", { count: 3 }));
  expect(drawn({ ...batch, stays: 0 })).not.toContain(t("bulk.recorded.stays", { count: 0 }));
});
