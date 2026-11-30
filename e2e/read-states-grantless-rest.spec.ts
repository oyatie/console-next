// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "@playwright/test";
import { grantlessAccount, grantlessRoutes, refusalWithoutControls, refusesProtectedRead } from "./read-states-grantless";

test.describe("route requirements with a real grantless account", () => {
  test.describe.configure({ mode: "default" });
  const account = grantlessAccount("rest");

  for (const { path, reads } of grantlessRoutes("rest")) {
    test(`${path}: the server refuses the protected read`, () => refusesProtectedRead(account, path, reads));
    for (const width of [1440, 390]) for (const theme of ["light", "dark"] as const) {
      test(`${path}: one refusal, no page controls at ${width} ${theme}`, () => refusalWithoutControls(account, path, width, theme));
    }
  }
});
