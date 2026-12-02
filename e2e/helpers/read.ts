import { expect, type Locator, type Page, type Route } from "@playwright/test";

/** Hold a real read until the test has checked what stays hidden or pending while it loads. */
export async function holdRead(page: Page, url: string | RegExp) {
  let release!: () => void;
  let reading!: () => void;
  let continued!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; });
  const requested = new Promise<void>((resolve) => { reading = resolve; });
  const answered = new Promise<void>((resolve) => { continued = resolve; });
  const handler = async (route: Route) => { reading(); await held; await route.continue(); continued(); };
  await page.route(url, handler);
  return { requested, release: async () => { release(); await answered; await page.unroute(url, handler); } };
}

/**
 * While a first read is held, a loading state is in sight and the page draws its read layout. Until the phase read
 * answers (2 s at most), the shell's phase hold keeps the page, its read layout included, inert and unseen under the
 * hold's own busy placeholder (shell/phase-band.tsx): that placeholder is the one in sight, and the layout shows once
 * the hold ends.
 */
export async function expectHeldReadLayout(main: Locator) {
  await expect(main.locator('[aria-busy="true"]:not([data-phase-pending] *)').last()).toBeVisible({ timeout: 1500 });
  const layout = main.locator("[data-read-layout]").last();
  await expect(layout).toBeAttached({ timeout: 1500 });
  await expect(main.locator("[data-phase-pending]")).toHaveCount(0);
  await expect(layout).toBeVisible({ timeout: 1500 });
}
