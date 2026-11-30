// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "@playwright/test";
import { absentRecordStaysNotFound, grantlessAccount, grantlessRoutes, record, refusalWithoutControls, refusesProtectedRead } from "./read-states-grantless";

test.describe("route requirements with a real grantless account", () => {
  test.describe.configure({ mode: "default" });
  const account = grantlessAccount("people");

  for (const { path, reads } of grantlessRoutes("people")) {
    test(`${path}: the server refuses the protected read`, () => refusesProtectedRead(account, path, reads));
    for (const width of [1440, 390]) for (const theme of ["light", "dark"] as const) {
      test(`${path}: one refusal, no page controls at ${width} ${theme}`, () => refusalWithoutControls(account, path, width, theme));
    }
  }

  for (const path of [`/people/${record}`, `/org/entities/${record}`]) {
    test(`ops ${path.replace(record, "$id")}: an absent record stays not-found`, () => absentRecordStaysNotFound(account, path));
  }
});
