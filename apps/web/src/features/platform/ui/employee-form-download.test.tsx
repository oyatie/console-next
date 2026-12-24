// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { employeeFormWorkbook } from "../api";
import { EmployeeFormDownload } from "./employee-form-download";

type Command = { run: () => Promise<Blob>; onSuccess: (blob: Blob) => void };
const seen = vi.hoisted(() => ({ command: undefined as unknown, saved: [] as unknown[][] }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (command: unknown) => {
  seen.command = command;
  return { isPending: false, error: null, mutate: vi.fn() };
} }));
vi.mock("../../../lib/download", () => ({ saveFile: (...file: unknown[]) => seen.saved.push(file) }));
beforeAll(() => loadCatalog("ko"));

test("the operator saves the form this release writes, under the form's own name", () => {
  expect(renderToStaticMarkup(<EmployeeFormDownload />)).toContain(`>${t("tenants.employeeForm")}</button>`);
  const { run, onSuccess } = seen.command as Command;
  expect(run).toBe(employeeFormWorkbook);
  const blob = new Blob();
  onSuccess(blob);
  expect(seen.saved).toEqual([[blob, t("import.form.file")]]);
});
