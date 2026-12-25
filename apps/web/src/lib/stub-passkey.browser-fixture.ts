// SPDX-License-Identifier: LicenseRef-Proprietary
import { configure } from "@console/api";

/** A passkey that always gives `answer` (null: put aside), for a fixture whose test server never checks the assertion. */
export function stubPasskey(answer: { id: string } | null = { id: "test-passkey" }) {
  configure({ baseUrl: "", refresh: { kind: "cookie" }, passkeys: { get: async () => answer, create: async () => null } });
}
