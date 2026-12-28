// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { exportRoster } from "./api/export";

const api = vi.hoisted(() => ({ GET: vi.fn(), passkey: vi.fn(async () => ({ "X-Passkey-Assertion": "proof" })) }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api, filePasskey: api.passkey }));

const file = { asked: "name,employee_number", personal: false, name: "staff.xlsx" };
const busy = () => Promise.resolve({ error: { error: { code: "export_busy", message: "" } }, response: new Response(null, { status: 429 }) });
const rows = () => Promise.resolve({ data: "name\r\nKim\r\n", response: new Response("") });

beforeEach(() => { vi.useFakeTimers(); api.GET.mockReset(); api.passkey.mockClear(); });
afterEach(() => { vi.useRealTimers(); });

test("a download with nothing personal asks for no passkey", async () => {
  api.GET.mockImplementation(rows);
  expect(await exportRoster({ ids: "a" }, "OTHER", file, vi.fn())).toBe("name\r\nKim\r\n");
  expect(api.passkey).not.toHaveBeenCalled();
  expect(api.GET.mock.calls[0]![1].params).toEqual({ query: { ids: "a", export_purpose: "OTHER", columns: file.asked, file_name: "staff.xlsx" }, header: {} });
});

test("a download behind others says so, asks again and needs its passkey once", async () => {
  api.GET.mockImplementationOnce(busy).mockImplementationOnce(busy).mockImplementation(rows);
  const waits = vi.fn();
  const taken = exportRoster({}, "OTHER", { ...file, personal: true }, waits);
  await vi.advanceTimersByTimeAsync(6_000);
  expect(await taken).toContain("Kim");
  expect(waits).toHaveBeenCalledTimes(2);
  expect(api.passkey).toHaveBeenCalledExactlyOnceWith("employees/export", file.asked, "OTHER");
  expect(api.GET.mock.calls.map(([, o]) => o.params.header["X-Passkey-Assertion"])).toEqual(["proof", "proof", "proof"]);
});

test("the wait ends after two minutes", async () => {
  api.GET.mockImplementation(busy);
  const taken = exportRoster({}, "OTHER", file, vi.fn()).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(123_000);
  expect(await taken).toMatchObject({ code: "export_busy" });
  expect((await taken) instanceof ApiError).toBe(true);
});
