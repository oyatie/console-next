// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, expect, test, vi } from "vitest";
import { exportRecordSheet } from "./api/record-import";

const api = vi.hoisted(() => ({ GET: vi.fn(), passkey: vi.fn(async () => ({ "X-Passkey-Assertion": "proof" })) }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api, filePasskey: api.passkey }));

const page = (items: string[], next_after?: string) => ({ data: { items, next_after }, response: new Response("") });
beforeEach(() => { api.GET.mockReset().mockResolvedValue(page([])); });

test("the sheet holds every entry, also of the pages after the first", async () => {
  api.GET.mockResolvedValueOnce(page(["a", "b"], "b")).mockResolvedValueOnce(page(["c"]));
  expect(await exportRecordSheet("language", "OTHER")).toEqual(["a", "b", "c"]);
  expect(api.GET.mock.calls.map(([, o]) => o.params.query.after)).toEqual([undefined, "b"]);
});

test("only the sheet with family members' names and birth dates asks for a passkey", async () => {
  await exportRecordSheet("education", "OTHER");
  expect(api.passkey).not.toHaveBeenCalled();
  await exportRecordSheet("family", "OTHER");
  expect(api.passkey).toHaveBeenCalledExactlyOnceWith("employee-records", "family", "OTHER");
  expect(api.GET).toHaveBeenLastCalledWith("/api/v1/employee-records/{section}", { params: { path: { section: "family" }, query: { export_purpose: "OTHER", limit: 50_000, after: undefined }, header: { "X-Passkey-Assertion": "proof" } } });
});
