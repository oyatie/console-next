// SPDX-License-Identifier: LicenseRef-Proprietary
/**
 * The /api/v1 operations that serve a platform token ("both") and the /api/v1/auth ones that resolve a tenant principal,
 * so answer a platform token with 401 ("tenant"). Every /api/v1/auth operation is classified; any other /api/v1 route
 * not named here is a tenant route. tier-routes.test.ts pins the table to the contract and to the handlers.
 */
export const V1_TIERS = {
  // The handler reads no bearer token: sign-in, renewal, sign-out, device sign-in and recovery by code.
  "POST /api/v1/auth/passkey/login/start": "both",
  "POST /api/v1/auth/passkey/login/finish": "both",
  "POST /api/v1/auth/otp/redeem": "both",
  "POST /api/v1/auth/token/refresh": "both",
  "POST /api/v1/auth/logout": "both",
  "POST /api/v1/auth/device-login/start": "both",
  "POST /api/v1/auth/device-login/poll": "both",
  "POST /api/v1/auth/device-login/approve": "both",
  "POST /api/v1/auth/recovery/challenge": "both",
  "POST /api/v1/auth/recovery/redeem": "both",
  "GET /api/v1/auth/passkeys/policy": "both",
  // The handler takes any verified session, the platform tier included: the operator's own passkeys, consent and recovery.
  "POST /api/v1/auth/passkey/register/start": "both",
  "POST /api/v1/auth/passkey/register/finish": "both",
  "POST /api/v1/auth/passkey/enroll-handoff": "both",
  "POST /api/v1/auth/passkey/step-up/start": "both",
  "GET /api/v1/auth/passkeys": "both",
  "PATCH /api/v1/auth/passkeys/{id}": "both",
  "DELETE /api/v1/auth/passkeys/{id}": "both",
  "POST /api/v1/auth/device-login/approve-session": "both",
  "POST /api/v1/auth/privacy-consent/status": "both",
  "POST /api/v1/auth/privacy-consent/accept": "both",
  "GET /api/v1/auth/recovery/status": "both",
  "PUT /api/v1/auth/recovery/contact": "both",
  "POST /api/v1/auth/recovery/codes/generate": "both",
  "GET /api/v1/onboarding/terms": "both",
  // Fetched outside authFetch, so its guard never sees them; named so that no reader of this table takes them for tenant
  // routes. The event stream and its socket resolve either tier's reader; the error beacon, the release toggles and the
  // public status reads need no token.
  "GET /api/v1/events": "both",
  "GET /api/v1/ws": "both",
  "POST /api/v1/client-errors": "both",
  "GET /api/v1/release-toggles": "both",
  "GET /api/v1/status/events": "both",
  "GET /api/v1/status/evidence": "both",
  // The handler resolves a tenant principal.
  "POST /api/v1/auth/admin/otp/issue": "tenant",
  "POST /api/v1/auth/admin/credential-reset": "tenant",
} as const satisfies Record<string, "both" | "tenant">;

const platformServed = Object.entries(V1_TIERS)
  .filter(([, tier]) => tier === "both")
  .map(([operation]) => {
    const [method, path] = operation.split(" ") as [string, string];
    return { method, path: new RegExp(`^${path.replace(/\{[^/]+\}/g, "[^/]+")}$`) };
  });

/** Whether a platform token may send this /api/v1 request. */
export const servesPlatform = (method: string, path: string) => platformServed.some(op => op.method === method && op.path.test(path));
