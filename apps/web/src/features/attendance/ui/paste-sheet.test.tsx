// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { PasteResult } from "../domain/grid";
import type { TitleAnswers } from "../domain/paste-titles";
import { PasteSheet } from "./paste-sheet";

const seen = vi.hoisted(() => ({ accept: () => {} }));
vi.mock("../api", () => ({ session: { claims: { org: "org-1" } } }));
vi.mock("./paste-preview", () => ({ PastePreviewSheet: ({ onAccept }: { onAccept: () => void }) => { seen.accept = onAccept; return null; } }));

const KEY = "console.attendance.rowTitles.org-1";
const store = new Map<string, string>();
beforeEach(() => {
  store.clear();
  vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) });
});
afterEach(() => vi.unstubAllGlobals());

const open = (titles: PasteResult["titles"]) => {
  const read = vi.fn<(answers: TitleAnswers) => PasteResult>(() => ({ cells: [], identities: [], matched: 0, missing: [], ignoredColumns: [], refusal: null, titles }));
  const onAccept = vi.fn();
  renderToStaticMarkup(<PasteSheet read={read} people={[]} month="2026-10" onClose={() => {}} onAccept={onAccept} />);
  return { read, onAccept };
};
const title = { key: "extra", title: "Extra", samples: [], options: ["overtime" as const], reading: "overtime" as const };

test("a company's answers about row titles are used on the next paste and kept once it is taken", () => {
  store.set(KEY, JSON.stringify({ extra: "overtime" }));
  const { read, onAccept } = open([title]);
  expect(read).toHaveBeenCalledWith({ extra: "overtime" });
  store.delete(KEY);
  seen.accept();
  expect(store.get(KEY)).toBe(JSON.stringify({ extra: "overtime" }));
  expect(onAccept).toHaveBeenCalledOnce();
});

test("a paste without a question leaves the answers alone, and unreadable ones are asked again", () => {
  store.set(KEY, "{");
  const { read, onAccept } = open([]);
  expect(read).toHaveBeenCalledWith({});
  seen.accept();
  expect(store.get(KEY)).toBe("{");
  expect(onAccept).toHaveBeenCalledOnce();
});
