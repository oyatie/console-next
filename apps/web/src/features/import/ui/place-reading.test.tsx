// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { createElement, type MouseEvent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { Button } from "../../../ui/button/button";
import type { ImportSheet } from "../domain/contract";
import { draftOf, draftProblem } from "../domain/mapping";
import { SheetEditor } from "./sheet-editor";

const buttons = vi.hoisted(() => [] as Parameters<typeof Button>[0][]);
vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return { ...actual, Button: (props: Parameters<typeof Button>[0]) => { buttons.push(props); return createElement(actual.Button, props); } };
});
beforeAll(() => loadCatalog("ko"));
const sheet: ImportSheet = {
  name: "Synthetic", status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1,
  columns: [{ column: "A", label: "name", target: "name", source: "catalog" }, { column: "B", label: "workplace", target: "workplace", source: "catalog" }],
};

test.each(["workplace", "worksite_name"])("the column editor confirms %s without a second place-reading control", (target) => {
  buttons.length = 0;
  const onSave = vi.fn();
  const mapped = { ...sheet, columns: sheet.columns!.map(c => c.column === "B" ? { ...c, target } : c) };
  const out = renderToStaticMarkup(<SheetEditor sheet={mapped} draft={draftOf(mapped)} onAnswer={vi.fn()} targets={["name", "workplace", "worksite_name"]} busy={false} onSave={onSave} />);
  expect(out).toContain('value="workplace"');
  expect(out).toContain('value="worksite_name"');
  expect(out).not.toContain("법인 사업장으로 읽기");
  expect(out).not.toContain("근무지(고객 현장)로 읽기");
  const save = buttons.find(b => [b.children].flat().includes(t("importSheet.map.save", { name: sheet.name })))!;
  save.onClick!({} as MouseEvent<HTMLButtonElement>);
  expect(onSave).toHaveBeenCalledOnce();
});

test("confirmation stays disabled while rereading", () => {
  buttons.length = 0;
  renderToStaticMarkup(<SheetEditor sheet={sheet} draft={draftOf(sheet)} onAnswer={vi.fn()} targets={["name", "workplace", "worksite_name"]} busy onSave={vi.fn()} />);
  expect(buttons.find(b => [b.children].flat().includes(t("importSheet.map.save", { name: sheet.name })))!.pending).toBe(true);
});

test.each(["workplace", "worksite_name"])("a place binding cannot duplicate an existing %s target", (target) => {
  const both = (B: string) => draftOf({ ...sheet, columns: [...sheet.columns!, { column: "C", label: "Site", target, source: "operator" }] }, undefined, { columns: { B } });
  expect(draftProblem(both(target))).toBe("duplicate");
  expect(draftProblem(both(target === "workplace" ? "worksite_name" : "workplace"))).toBeNull();
});
