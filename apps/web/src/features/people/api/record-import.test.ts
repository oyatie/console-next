// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { exportRecordSheet } from "./record-import";

const api = vi.hoisted(() => ({ GET: vi.fn(async () => ({ data: { items: [] }, response: new Response("") })), passkey: vi.fn(async () => ({ "X-Passkey-Assertion": "proof" })) }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api, filePasskey: api.passkey }));

test("only the sheet with family members' names and birth dates asks for a passkey", async () => {
  await exportRecordSheet("education", "OTHER");
  expect(api.passkey).not.toHaveBeenCalled();
  await exportRecordSheet("family", "OTHER");
  expect(api.passkey).toHaveBeenCalledExactlyOnceWith("employee-records", "family", "OTHER");
  expect(api.GET).toHaveBeenLastCalledWith("/api/v1/employee-records/{section}", { params: { path: { section: "family" }, query: { export_purpose: "OTHER", limit: 1000 }, header: { "X-Passkey-Assertion": "proof" } } });
});
