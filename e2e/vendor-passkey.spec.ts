// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { authenticatorOf } from "./auth";
import { passkeyLogin, vendorPage, vendorStepUp } from "./flows";
import { expectSignedIn, signOut } from "./shell";

// Every worker signs the vendor in and steps up with one passkey, through one kept signature counter. A page that
// held it between uses could assert it unseen (a sign-in autofill, a step-up outside vendorStepUp): the server's
// counter would pass the kept one and the next worker's step-up would be refused. It is in a page only during a use.
test("the vendor's passkey is in a page only while a serialised use holds it", { tag: "@auth" }, async ({ browser }) => {
  const vendor = await vendorPage(browser);
  const held = async () => (await authenticatorOf(vendor).export()).length;
  expect(await held()).toBe(0);
  expect(await vendorStepUp(held)).toBe(1);
  expect(await held()).toBe(0);
});

test("a use that dies with its page leaves a passkey the server still takes", { tag: "@auth" }, async ({ browser }) => {
  const vendor = await vendorPage(browser);
  await expect(vendorStepUp(async () => {
    await signOut(vendor);
    await expect(vendor).toHaveURL(/\/login/);
    await passkeyLogin(vendor);
    await vendor.context().close();
  })).rejects.toThrow(/closed/);
  await expectSignedIn(await vendorPage(browser));
});
