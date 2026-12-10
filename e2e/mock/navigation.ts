// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type BrowserContext, type Page } from "@playwright/test";
import { routeReady, routeTarget } from "../flows";
import { throttleCPU } from "../helpers/cpu-throttle";
import { failure } from "./fixtures";
import { mockShellReads } from "./screen";

/** Cold mocked navigation keeps the same readiness contract as in-app navigation. */
export async function mockNavigate(page: Page, path: string) {
  await throttleCPU(page);
  await answerUnrouted(page.context());
  await page.goto(path);
  await routeReady(page, routeTarget(page, path));
}

const answered = new WeakSet<BrowserContext>();

// Context routes run only after every page route, so a spec's own mocks win. The shell's own reads get mockScreen's
// answers; any other API request gets 501 and fails the running test with its method and path.
async function answerUnrouted(context: BrowserContext) {
  if (answered.has(context)) return;
  answered.add(context);
  await context.route("**/api/**", route => {
    expect.soft([`${route.request().method()} ${new URL(route.request().url()).pathname}`], "mock every API request the page sends").toEqual([]);
    return route.fulfill({ status: 501, json: failure("unmocked_request") });
  });
  await mockShellReads(context);
}
