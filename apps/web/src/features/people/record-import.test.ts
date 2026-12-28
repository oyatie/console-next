// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, expect, test, vi } from "vitest";
import { exportRecordSheet } from "./api/record-import";

const api = vi.hoisted(() => ({ GET: vi.fn(), passkey: vi.fn(async () => ({ "X-Passkey-Assertion": "proof" })) }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api, filePasskey: api.passkey }));

const page = (items: string[], next_after?: string) => ({ data: { items, next_after }, response: new Response("") });
beforeEach(() => { api.GET.mockReset().mockResolvedValue(page([])); });

test("the sheet holds every entry, also of the pages after the first", async () => {
  api.GET.mockResolvedValueOnce(page(["a", "b"], "b")).mockResolvedValueOnce(page(["c"]));
  expect(await exportRecordSheet("language", "OTHER", vi.fn())).toEqual(["a", "b", "c"]);
  expect(api.GET.mock.calls.map(([, o]) => o.params.query.after)).toEqual([undefined, "b"]);
});

test("only the sheet with family members' names and birth dates asks for a passkey, once for all its pages", async () => {
  await exportRecordSheet("education", "OTHER", vi.fn());
  expect(api.passkey).not.toHaveBeenCalled();
  api.GET.mockResolvedValueOnce(page(["a"], "a")).mockResolvedValueOnce(page(["b"]));
  await exportRecordSheet("family", "OTHER", vi.fn());
  expect(api.passkey).toHaveBeenCalledExactlyOnceWith("employee-records", "family", "OTHER");
  expect(api.GET).toHaveBeenLastCalledWith("/api/v1/employee-records/{section}", { params: { path: { section: "family" }, query: { export_purpose: "OTHER", limit: 10_000, after: "a" }, header: { "X-Passkey-Assertion": "proof" } } });
});

test("a sheet waits for its place as the staff list does", async () => {
  vi.useFakeTimers();
  const busy = { error: { error: { code: "export_busy", message: "" } }, response: new Response(null, { status: 429 }) };
  api.GET.mockResolvedValueOnce(busy).mockResolvedValueOnce(page(["a"]));
  const onWait = vi.fn();
  const sheet = exportRecordSheet("language", "OTHER", onWait);
  await vi.advanceTimersByTimeAsync(3_000);
  expect(await sheet).toEqual(["a"]);
  expect(onWait).toHaveBeenCalledOnce();
  vi.useRealTimers();
});
