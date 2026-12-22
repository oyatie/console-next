// SPDX-License-Identifier: LicenseRef-Proprietary
import { configure } from "@console/api";

/** A passkey that always answers, for a fixture whose test server never checks the assertion. */
export function stubPasskey() {
  configure({ baseUrl: "", refresh: { kind: "cookie" }, passkeys: { get: async () => ({ id: "test-passkey" }), create: async () => null } });
}
