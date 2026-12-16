// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { bulkReceipt } from "./api/bulk-receipt";

const signedIn = vi.hoisted(() => ({ sub: "account-a" as string | undefined }));
vi.mock("@console/api", () => ({ session: { get claims() { return signedIn.sub ? { sub: signedIn.sub } : undefined; } } }));
afterEach(() => { bulkReceipt.clear(); signedIn.sub = "account-a"; });

test("the receipt waits for the roster until it is cleared", () => {
  bulkReceipt.hand("Transferred 3 people", [{ id: "batch", count: 3 }]);
  expect(bulkReceipt.peek()).toMatchObject({ message: "Transferred 3 people", batches: [{ id: "batch", count: 3 }] });
  bulkReceipt.clear();
  expect(bulkReceipt.peek()).toBeNull();
});

test("another account signed in to the same tab is not shown it", () => {
  bulkReceipt.hand("Transferred 3 people", [{ id: "batch", count: 3 }]);
  signedIn.sub = "account-b";
  expect(bulkReceipt.peek()).toBeNull();
  signedIn.sub = undefined;
  expect(bulkReceipt.peek()).toBeNull();
});
