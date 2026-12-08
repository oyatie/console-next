// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type BrowserContext, type Page, type Route } from "@playwright/test";
import { routeReady, routeTarget } from "../flows";
import { throttleCPU } from "../helpers/cpu-throttle";
import { failure, granters, screenAccess } from "./fixtures";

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
  await context.route("**/api/v1/client-errors", route => route.fulfill({ status: 204 }));
  const read = (path: string, answer: (route: Route) => Promise<void>) =>
    context.route(`**${path}`, route => route.request().method() === "GET" ? answer(route) : route.fallback());
  await read("/api/v1/access/me", route => route.fulfill({ json: screenAccess(new URL(route.request().headers().referer ?? route.request().url()).pathname) }));
  await read("/api/v1/access/granters", route => route.fulfill({ json: granters }));
  await read("/api/v1/me/employee-views", route => route.fulfill({ status: 404, json: failure("not_found") }));
  await read("/api/v1/users/me/employee-link", route => route.fulfill({ json: { attestation: null } }));
}
