// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Locator, Page, Request } from "@playwright/test";
import { bootKo } from "../../packages/i18n/src/catalogs/boot";

/**
 * Presses the sign-in button and waits for whichever comes first: the assertion's request, the signed-in screen (nothing
 * to return: autofill signed in unseen) or the refusal the page shows, which fails with its words. Bounded, because a
 * dropped press sends nothing and a button that autofill has just taken away never takes one.
 */
export async function pressPasskey(page: Page, button: Locator, shell: Locator, finish: (request: Request) => boolean): Promise<Request | undefined> {
  const refusal = page.getByRole("alert").or(page.getByText(bootKo["auth.login.noPasskey"], { exact: true })).first();
  // Newer terms hold a sign-in on their consent screen, which has no shell and signs out itself.
  const signedIn = shell.or(page.getByRole("button", { name: bootKo["shell.logout"], exact: true })).first();
  const controller = new AbortController();
  const options = { signal: controller.signal, timeout: 30_000 };
  try {
    return await Promise.race([
      page.waitForRequest(finish, options),
      signedIn.waitFor(options).then(() => undefined),
      // A refusal of an earlier attempt goes with the press, so it is looked for only after it.
      button.click(options).then(() => refusal.waitFor(options)).then(async () => {
        throw new Error(`Passkey sign-in refused: ${await refusal.innerText(options)}`);
      }),
    ]);
  } finally {
    controller.abort();
  }
}
