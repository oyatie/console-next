// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { FormDownload } from "./form-download";

const command = vi.hoisted(() => ({ options: {} as { run?: () => unknown; forget?: boolean; onSuccess?: (blob: Blob) => void }, pending: false }));
const saved = vi.hoisted(() => ({ calls: [] as [Blob, string][] }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (options: typeof command.options) => {
  command.options = options;
  return { isPending: command.pending, error: null, mutate: vi.fn(), reset: vi.fn() };
} }));
vi.mock("../../../lib/download", () => ({ saveFile: (blob: Blob, name: string) => saved.calls.push([blob, name]) }));
vi.mock("../api", () => ({ formWorkbook: vi.fn(), generalFormWorkbook: vi.fn() }));
beforeAll(() => loadCatalog("ko"));

test("the form downloads from the server and saves under the form's own name", async () => {
  const html = renderToStaticMarkup(<FormDownload />);
  expect(html).toContain(`>${t("import.form.download")}</button>`);
  const { formWorkbook } = await import("../api");
  expect(command.options.run).toBe(formWorkbook);
  expect(command.options.forget).toBe(true);
  const blob = new Blob(["xlsx"]);
  command.options.onSuccess!(blob);
  expect(saved.calls).toEqual([[blob, t("import.form.file")]]);
});

test("the general form is the one no company's names are in", async () => {
  expect(renderToStaticMarkup(<FormDownload general />)).toContain(`>${t("import.form.downloadGeneral")}</button>`);
  expect(command.options.run).toBe((await import("../api")).generalFormWorkbook);
});

test("a download in flight cannot be pressed again", () => {
  command.pending = true;
  expect(renderToStaticMarkup(<FormDownload />)).toMatch(/<button[^>]*disabled=""/);
});
