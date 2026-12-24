// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { formWorkbook } from "../api";
import { FormDownload } from "./form-download";

const seen = vi.hoisted(() => ({ asked: [] as unknown[], state: { isPending: false, error: null as unknown } }));
vi.mock("../../../lib/react/download", () => ({ useDownload: (...asked: unknown[]) => {
  seen.asked = asked;
  return { ...seen.state, start: vi.fn() };
} }));
beforeAll(() => loadCatalog("ko"));

test("the form downloads from the server and saves under the form's own name", () => {
  expect(renderToStaticMarkup(<FormDownload />)).toContain(`>${t("import.form.download")}</button>`);
  expect(seen.asked).toEqual([formWorkbook, t("import.form.file")]);
});

test("a download in flight keeps its button's focus, and a failed one can be asked for again", () => {
  seen.state = { isPending: true, error: null };
  expect(renderToStaticMarkup(<FormDownload />)).toMatch(/<button(?![^>]* disabled)[^>]*aria-disabled="true"/);
  seen.state = { isPending: false, error: new ApiError(503, "service_unavailable", "") };
  const html = renderToStaticMarkup(<FormDownload />);
  expect(html).toContain('role="alert"');
  expect(html).not.toMatch(/disabled/);
});
