// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { downloadCsv } from "./csv-download";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

// Revoking the object URL in the same task as the click cancels the download in some browsers: it is freed only once the
// click has been handed off.
test("the CSV's object URL is revoked after the click has been handed off, never in the same task", () => {
  vi.useFakeTimers();
  const order: string[] = [];
  const anchor = { href: "", download: "", click: () => order.push("click"), remove: () => undefined };
  vi.stubGlobal("document", { createElement: () => anchor, body: { appendChild: () => undefined } });
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:csv");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => void order.push("revoke"));
  downloadCsv("people.csv", ["name"], [["Synthetic Person"]]);
  expect(anchor).toMatchObject({ href: "blob:csv", download: "people.csv" });
  expect(order).toEqual(["click"]);
  expect(revoke).not.toHaveBeenCalled();
  vi.runAllTimers();
  expect(order).toEqual(["click", "revoke"]);
  expect(revoke).toHaveBeenCalledWith("blob:csv");
});
