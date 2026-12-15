// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";

const put = vi.hoisted(() => vi.fn(async (_path: string, init: { body: Record<string, unknown> }) => ({ data: init.body })));
vi.mock("@console/api", async (original) => ({
  ...await original<typeof import("@console/api")>(),
  api: { PUT: put },
  assertBoundPasskeyHash: async () => ({ binding: {}, assertion: {} }),
  sha256Hex: async () => "hash",
  unwrap: async (p: Promise<{ data: unknown }>) => (await p).data,
}));
const { recordRrn } = await import("./api/record");

// A server from before corrections refuses unknown fields: a first recording must not name `correct`.
test("a first recording sends no correct key; a correction sends correct: true", async () => {
  await recordRrn("employee-1", "9001011234567");
  expect(Object.keys(put.mock.calls[0]![1].body)).not.toContain("correct");
  await recordRrn("employee-1", "9001011234567", undefined, {});
  expect(put.mock.calls[1]![1].body.correct).toBe(true);
});
