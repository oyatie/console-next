import type { Platform } from "./platform";

/** WebAuthn rejects a dismissed or timed-out prompt (NotAllowedError/AbortError): that is a cancel, not an error. */
const cancelled = (e: unknown) => {
  if (e instanceof DOMException && (e.name === "NotAllowedError" || e.name === "AbortError")) return null;
  throw e;
};

/**
 * Passkeys need the WebAuthn JSON helpers (Chrome 129+, Firefox 119+, Safari 18.4+). Checked before any ceremony, so
 * an older or stripped-down browser gets "passkey_unavailable" (an update message) instead of a TypeError that
 * reads as a network fault. Capability check, never UA sniffing.
 * refuses where DSK-W1's JSON shim would run instead; restore the shim here when Safari / iOS
 * below 18.4 is supported again (OD-BR-1).
 */
export const passkeysSupported = () => {
  const pkc = globalThis.PublicKeyCredential;
  return Boolean(pkc && navigator.credentials) && typeof pkc.parseRequestOptionsFromJSON === "function" && typeof pkc.parseCreationOptionsFromJSON === "function" && typeof pkc.prototype.toJSON === "function";
};
const requirePasskeys = () => {
  if (!passkeysSupported()) throw new Error("passkey_unavailable");
};

/** How long a tab waits for another tab's refresh (OD-BR-2: one same-origin request; the value is an estimate). */
const REFRESH_LOCK_WAIT_MS = 10_000;

const OWED_SIGN_OUT = "console.signOut.owed";
/** For a browser that keeps nothing: the debt then lasts as long as the page. */
let owedHere = false;

/** Browser platform: same-origin API, cookie refresh transport, native WebAuthn JSON APIs. */
export const webPlatform: Platform = {
  baseUrl: "",
  refresh: { kind: "cookie" },
  owedSignOut: {
    get() {
      try { return owedHere || localStorage.getItem(OWED_SIGN_OUT) !== null; } catch { return owedHere; }
    },
    set(owed) {
      owedHere = false;
      try {
        if (owed) localStorage.setItem(OWED_SIGN_OUT, "1");
        else localStorage.removeItem(OWED_SIGN_OUT);
      } catch { owedHere = owed; }
    },
  },
  passkeys: {
    async get(options, how = {}) {
      requirePasskeys();
      const cred = (await navigator.credentials
        .get({ publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(options), ...how })
        .catch(cancelled)) as PublicKeyCredential | null;
      return cred?.toJSON() ?? null;
    },
    // A feature check (browser-support.md rule 2): the browser says whether its autofill offers passkeys.
    autofill: async () => (await globalThis.PublicKeyCredential?.isConditionalMediationAvailable?.().catch(() => false)) ?? false,
    async signalCurrentUserDetails(options) {
      const pkc = globalThis.PublicKeyCredential as typeof PublicKeyCredential & {
        signalCurrentUserDetails?: (options: { rpId: string; userId: string; name: string; displayName: string }) => Promise<void>;
      };
      if (!pkc?.signalCurrentUserDetails) return false;
      // A password manager may reject or omit Signal; this never invalidates a successful sign-in.
      return pkc.signalCurrentUserDetails(options).then(() => true, () => false);
    },
    async create(options) {
      requirePasskeys();
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(options);
      const cred = (await navigator.credentials.create({ publicKey }).catch(cancelled)) as PublicKeyCredential | null;
      return cred?.toJSON() ?? null;
    },
  },
  // The lock is held until the rotated Set-Cookie has landed, so a waiting tab sends the new cookie.
  // A tab frozen mid-refresh can hold it indefinitely, so a waiter gives up after REFRESH_LOCK_WAIT_MS and refreshes
  // unguarded. Only when the lock was never granted: request() also rejects with fn's own error. A re-run of a refresh
  // that already rotated server-side gets the same successor back only within the server's REFRESH_REUSE_GRACE (10 s)
  // of the rotation while that successor is unused; any later re-run, or one after the successor has been used,
  // revokes the family. No branch on the error name (Chromium 103–123
  // reject a timed-out request with AbortError, later versions with TimeoutError).
  // without Web Locks (insecure origin, pre-2022 browser), or after the wait, tabs refresh unguarded; add a BroadcastChannel fallback if such a deployment appears.
  withRefreshLock: async (fn) => {
    if (!navigator.locks) return fn();
    let started = false;
    try {
      return await navigator.locks.request("console-refresh", { signal: AbortSignal.timeout(REFRESH_LOCK_WAIT_MS) }, () => {
        started = true;
        return fn();
      });
    } catch (e) {
      if (!started) return fn();
      throw e;
    }
  },
  // The page's error beacon (public/error-beacon.js) sends its /api/v1/<resource> to our own origin, once per resource per page load.
  refused: (path) => (globalThis as { consoleErrorBeacon?: { refused?(name: string, path: string): void } }).consoleErrorBeacon?.refused?.("PlatformTenantRequest", path),
};
