import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { handRows } from "../../../lib/handed-rows";
import { UploadStep } from "./upload-step";

const command = vi.hoisted(() => ({ options: {} as { forget?: boolean } }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (options: { forget?: boolean }) => {
  command.options = options;
  return { isPending: true, error: null, mutate: vi.fn(), reset: vi.fn() };
} }));
vi.mock("./form-download", () => ({ FormDownload: () => null }));
beforeAll(() => loadCatalog("ko"));

test("pending roster reads lock their source and dates and forget the raw workbook result", () => {
  const html = renderToStaticMarkup(<UploadStep paste onPreview={() => undefined} />);
  expect(html).toMatch(/<fieldset[^>]*disabled=""[\s\S]*직원 목록[\s\S]*<\/fieldset>/);
  expect(command.options.forget).toBe(true);
});

test("rows pasted into a form for one person arrive in the pasted list, and in no other way in", () => {
  handRows("Person 1\t1990-01-02\nPerson 2\t1991-02-03\n");
  expect(renderToStaticMarkup(<UploadStep onPreview={() => undefined} />)).not.toContain("Person 1");
  expect(renderToStaticMarkup(<UploadStep paste onPreview={() => undefined} />)).toContain("Person 1\t1990-01-02\nPerson 2\t1991-02-03\n</textarea>");
});
