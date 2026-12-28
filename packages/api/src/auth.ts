import { api, unwrap } from "./client";
import type { components } from "./schema";
import { serverDelay } from "./interaction";
import { authPost, finishSignOut, session, signedInWith, type TokenPair } from "./session";
import { platform, type PasskeyGet } from "./platform";

let notifyRecovery: ((next: boolean) => void) | undefined;
export const setRecoveryNotifier = (fn: (next: boolean) => void) => {
  notifyRecovery = fn;
};

type Ceremony = components["schemas"]["PasskeyLoginStartResponse"];
type Assertion = components["schemas"]["PasskeyStepUpAssertion"];
// webauthn-rs serialises challenges as `{ publicKey: {...} }` with base64url fields.
type WebauthnJson<K extends string, T> = { [P in K]: T };
const START = "/api/v1/auth/passkey/login/start";

let company: string | undefined;
/** The company of the code just redeemed: said to who holds a good code, never on the sign-in page before it. */
export const signInCompany = () => company;
let otpExpiry: string | undefined;
/** Expiry served with the last first-sign-in proof; kept through a cancelled enrollment. */
export const bootstrapCodeExpiresAt = () => otpExpiry;

/** `birthDate` (YYMMDD): what a code made for a week asks beside itself (`birth_date_required`). */
export async function redeemOtp(otp: string, birthDate?: string) {
  await finishSignOut();
  const tokens = await authPost<TokenPair & { otp_expires_at?: string; otp_reusable?: boolean; company_name?: string }>("/api/v1/auth/otp/redeem", { otp, ...(birthDate ? { birth_date: birthDate } : {}) });
  signedInAs = undefined;
  signInProfile = undefined;
  company = tokens.company_name;
  otpExpiry = tokens.otp_reusable === true ? tokens.otp_expires_at : undefined;
  signedInWith(tokens);
}

/** Says, signed out and from any device, that the phone of a login is gone: the same answer for every name. */
export const reportLostPhone = (identifier: string) => authPost<void>("/api/v1/auth/lost-phone", { identifier });

/** The browser's prompt (or its autofill) for one server challenge. */
async function assertWith(start: Ceremony, how?: PasskeyGet): Promise<Assertion> {
  const { publicKey } = start.challenge as WebauthnJson<"publicKey", PublicKeyCredentialRequestOptionsJSON>;
  const credential = await platform().passkeys.get(publicKey, how);
  if (!credential) throw new Error("passkey_cancelled");
  return { ceremony_id: start.ceremony_id, credential: credential as Record<string, unknown> };
}

/**
 * A fresh assertion of one of the signed-in caller's own passkeys, before a sensitive change. The bearer makes the
 * server name the caller's passkeys in the challenge (decisions #33), so a security key without a resident slot works.
 */
export const assertPasskey = async (): Promise<Assertion> => assertWith(await authPost<Ceremony>(START, {}, true));

/**
 * Passkey sign-in. With `identifier` (`login@domain`) the challenge names that account's passkeys; without one it is
 * usernameless (the passkey sign-in button), or the browser's autofill with `mediation: "conditional"`. `onStart` gets
 * when to ask for a fresh challenge (milliseconds, 15 s before this one expires on the server's clock), or null when it
 * ends sooner.
 */
export async function loginWithPasskey(opts: { identifier?: string; onStart?: (renewIn: number | null) => void; onAsserted?: () => void } & PasskeyGet = {}) {
  const { identifier, onStart, onAsserted, ...how } = opts;
  await finishSignOut();
  const start = await authPost<Ceremony>(START, identifier ? { identifier } : {});
  // A manual sign-in can take over while either the challenge or the credential is pending.
  how.signal?.throwIfAborted();
  onStart?.(serverDelay(Date.parse(start.expires_at) / 1000, 15_000));
  const assertion = await assertWith(start, how);
  how.signal?.throwIfAborted();
  onAsserted?.();
  const done = await authPost<TokenPair>("/api/v1/auth/passkey/login/finish", assertion);
  signedInAs = identifier;
  company = undefined;
  signInProfile = done.passkey_profile;
  notifyRecovery?.(Boolean(done.cancelled_recovery_request));
  signedInWith(done);
  const rpId = (start.challenge as WebauthnJson<"publicKey", PublicKeyCredentialRequestOptionsJSON>).publicKey.rpId;
  if (rpId && signInProfile) {
    const bytes = signInProfile.user_id.replaceAll("-", "").match(/../g)!.map((b) => Number.parseInt(b, 16));
    const userId = btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
    await platform().passkeys.signalCurrentUserDetails?.({ rpId, userId, name: signInProfile.name, displayName: signInProfile.display_name });
  }
}

/** The sign-in ID this page last signed in with, in memory only: re-auth names the same passkeys (a non-resident one). */
let signedInAs: string | undefined;
let signInProfile: TokenPair["passkey_profile"];
export const lastSignInProfile = () => signInProfile;
export const lastSignInId = () => signedInAs;

/** Whether this platform offers passkeys from the sign-in field's autofill. */
export const passkeyAutofill = async () => (await platform().passkeys.autofill?.()) ?? false;

/** Thrown when initial enrollment registered the passkey but the sign-in with it then failed (e.g. rate-limited). */
export const PASSKEY_ENROLLED = "passkey_enrolled_signin_failed";

/**
 * Initial enrollment omits step_up; adding a further passkey requires a fresh assertion. Resolves to the account's
 * sign-in ID (`login@domain`), so the web app can remember the domain for the next sign-in.
 */
export async function registerPasskey(opts: { stepUp?: boolean; label?: string } = {}): Promise<string | null> {
  const step_up = opts.stepUp ? await assertPasskey() : undefined;
  const start = await authPost<Ceremony>("/api/v1/auth/passkey/register/start", { step_up, label: opts.label }, true);
  const { publicKey } = start.challenge as WebauthnJson<"publicKey", PublicKeyCredentialCreationOptionsJSON>;
  // residentKey "preferred" (decisions #33): a security key with no free slot keeps a server-side credential.
  const credential = await platform().passkeys.create(publicKey);
  if (!credential) throw new Error("passkey_cancelled");
  const done = await authPost<components["schemas"]["PasskeyRegisterFinishResponse"]>(
    "/api/v1/auth/passkey/register/finish",
    { ceremony_id: start.ceremony_id, credential, label: opts.label },
    true,
  );
  if (opts.stepUp) return done.sign_in_id ?? null; // already a passkey session
  // Initial enrollment: the OTP-derived session ends here (revoked server-side, cookie cleared) and the new
  // passkey signs in identifier-first (it may be non-resident), so the app runs on a passkey session.
  await authPost("/api/v1/auth/logout", { refresh_token: await storedRefresh() });
  try {
    await loginWithPasskey({ identifier: done.sign_in_id ?? undefined });
  } catch (e) {
    session.expire(null, { preservePrincipal: true }); // the new passkey can sign in without losing this account’s drafts
    throw new Error(PASSKEY_ENROLLED, { cause: e });
  }
  return done.sign_in_id ?? null;
}

/** Native transport: the stored refresh token, so logout can revoke its family server-side. */
async function storedRefresh(): Promise<string | undefined> {
  const t = platform().refresh;
  return t.kind === "body" ? ((await t.load()) ?? undefined) : undefined;
}

/** Sign-out clears the native keystore copy too. */
async function clearStoredRefresh() {
  const t = platform().refresh;
  if (t.kind === "body") await t.save(null);
}

export async function logout() {
  const debt = platform().owedSignOut;
  if (debt) {
    // Before the request, and nobody waits for its answer: the window may close on it, or the line hang.
    debt.set(true);
    void finishSignOut();
  } else {
    // Native: the server revokes the refresh family only when the token is in the body (web: the cookie).
    await authPost("/api/v1/auth/logout", { refresh_token: await storedRefresh() }).catch(() => undefined);
  }
  await forgetSession();
}

/** Ends every session of this account, this one too. A failure throws: a lost phone that is still signed in must not read as signed out. */
export async function logoutEverywhere() {
  await authPost("/api/v1/auth/logout-everywhere", undefined, true);
  await forgetSession();
}

async function forgetSession() {
  signedInAs = undefined;
  signInProfile = undefined;
  notifyRecovery?.(false);
  await clearStoredRefresh();
  session.set(null);
}

export type ConsentStatus = components["schemas"]["PrivacyConsentStatusResponse"];
type ConsentDocuments = components["schemas"]["TermsDocument"];
/** Exact immutable texts, readable by app and enrollment sessions. */
export const consentDocuments = () => unwrap(api.GET("/api/v1/onboarding/terms"));
/** Read required privacy/terms acceptance status. */
export const consentStatus = () => authPost<ConsentStatus>("/api/v1/auth/privacy-consent/status", undefined, true);

/** Accept the exact text that was displayed, with separate required sign-offs. */
export const acceptConsent = async (documents: ConsentDocuments) => {
  const principal = session.principal;
  const status = await authPost<ConsentStatus>("/api/v1/auth/privacy-consent/accept", {
    privacy: { version: documents.privacy.version, sha256: documents.privacy.sha256 },
    terms: { version: documents.version, sha256: documents.sha256 },
    privacy_collection: true, terms_of_service: true,
  }, true);
  if (session.principal === principal) session.setConsentAccepted(status.accepted);
  return status;
};
