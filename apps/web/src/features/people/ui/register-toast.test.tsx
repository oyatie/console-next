// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { RegisterToast } from "./register-toast";
import { receipts, run, useRunRows } from "./use-register-receipts";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: ReactNode }) => <span data-to={to}>{children}</span> }));
const undo = vi.hoisted(() => ({ mutate: () => {}, isPending: false, variables: { id: "1" }, error: undefined as Error | undefined }));
vi.mock("./use-register", () => ({ useUndoRegister: () => undo }));
const account = vi.hoisted(() => ({ told: [] as (() => void)[] }));
vi.mock("../api", () => ({ onAccountChange: (f: () => void) => { account.told.push(f); return () => {}; } }));
beforeAll(() => loadCatalog("ko"));

const missed = "The registration number was not recorded";
const person = (id: string, name: string, missedNumber?: string) => ({ id, name, number: `E-${id}`, updatedAt: "", undoable: true, missedNumber });
const saved = (id: string, name: string) => t("register.saved", { name, number: `E-${id}` });

test("numbers not recorded stay in view as one line under the newest receipt, with the way to them, until dismissed", () => {
  receipts.clear();
  receipts.push(person("1", "Garam", missed));
  receipts.push(person("2", "Narae", missed));
  receipts.push(person("3", "Dasom"));
  let html = renderToStaticMarkup(<RegisterToast inline />);
  expect(html).toContain(saved("3", "Dasom"));
  // The earlier ones collapse into one count with a link to the people missing a number, not a receipt each.
  expect(html).toContain(t("register.rrn.missedEarlier", { n: 2 }));
  expect(html).toContain('data-to="/people/data-health"');
  expect(html).not.toContain(saved("1", "Garam"));
  expect(html).not.toContain(missed);
  for (const n of ["4", "5", "6", "7", "8"]) receipts.push(person(n, `Person ${n}`));
  expect(renderToStaticMarkup(<RegisterToast inline />)).toContain(t("register.rrn.missedEarlier", { n: 2 }));
  // The newest keeps its own note.
  receipts.push(person("9", "Ara", missed));
  html = renderToStaticMarkup(<RegisterToast inline />);
  expect(html).toContain(missed);
  expect(html).toContain(t("register.rrn.missedEarlier", { n: 2 }));
  receipts.dropMissed();
  html = renderToStaticMarkup(<RegisterToast inline />);
  expect(html).not.toContain(t("register.rrn.missedEarlier", { n: 2 }));
  expect(html).toContain(saved("9", "Ara"));
  receipts.clear();
});

test("another account in this tab never sees who this one registered", () => {
  const Rows = () => useRunRows().map((r) => r.name).join();
  receipts.push(person("1", "Garam", missed));
  run.add({ id: "1", name: "Garam", birth: "", number: "", type: "", place: "", hire: "", phone: "", position: "", pay: "", updatedAt: "" });
  expect(renderToStaticMarkup(<Rows />)).toBe("Garam");
  account.told.forEach((tell) => tell());
  expect(renderToStaticMarkup(<RegisterToast inline />)).toBe("");
  expect(renderToStaticMarkup(<Rows />)).toBe("");
});

test("a finished receipt gives way to the next task; an undo not answered yet, or refused, does not", () => {
  receipts.push(person("1", "Garam"));
  const away = () => renderToStaticMarkup(<RegisterToast inline away />);
  expect(away()).toBe("");
  undo.isPending = true;
  expect(away()).toContain(saved("1", "Garam"));
  undo.isPending = false;
  undo.error = new Error("refused");
  expect(away()).toContain(saved("1", "Garam"));
  undo.error = undefined;
  receipts.clear();
});
