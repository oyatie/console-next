// SPDX-License-Identifier: LicenseRef-Proprietary
/**
 * Which /api/v1 operations authFetch may send for a platform token. Under /api/v1/auth every operation serves both tiers
 * except TENANT_AUTH, whose handlers resolve a tenant principal and so answer a platform token with 401. Outside it the
 * guard sends only PLATFORM_V1 and refuses every other /api/v1 request; the FETCHED_DIRECTLY routes also serve a platform
 * token, but never reach authFetch. The guard's lists hold only what it reads, because the client is in the first page
 * every reader loads. tier-routes.test.ts pins them to the contract and to the handlers.
 */
export const TENANT_AUTH = ["POST /api/v1/auth/admin/otp/issue", "POST /api/v1/auth/admin/credential-reset"];
/** Published documents, readable by either tier: the terms, and the employee import form with no company's names. */
export const PLATFORM_V1 = ["GET /api/v1/onboarding/terms", "GET /api/v1/employees/import/form/general"];
/**
 * The /api/v1 routes the app fetches outside authFetch, so its guard never sees them, named so that no reader takes them
 * for tenant routes. The event stream and its socket resolve either tier's reader; the error beacon and the release
 * toggles need no token. Nothing in the app reads this list, so it stays out of the bundle.
 */
export const FETCHED_DIRECTLY = [
  "GET /api/v1/events", "GET /api/v1/ws", "POST /api/v1/client-errors", "GET /api/v1/release-toggles",
];

/** Whether authFetch may send this /api/v1 request for a platform token. */
export const servesPlatform = (method: string, path: string) =>
  path.startsWith("/api/v1/auth/") ? !TENANT_AUTH.includes(`${method} ${path}`) : PLATFORM_V1.includes(`${method} ${path}`);
