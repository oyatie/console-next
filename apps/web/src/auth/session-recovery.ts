// SPDX-License-Identifier: LicenseRef-Proprietary
/** Server-owned reasons: no passkey retry after the credential or account ceased to exist. */
export function sessionRecovery(reason: string | null) {
  switch (reason) {
    case "session_idle_expired": return { message: "idle.reauth.idle", passkey: true, code: false } as const;
    case "session_expired": return { message: "idle.reauth.expired", passkey: true, code: false } as const;
    case "session_passkey_reset": return { message: "idle.reauth.reset", bare: "idle.reauth.reset.bare", passkey: false, code: true } as const;
    case "session_deactivated": return { message: "idle.reauth.deactivated", bare: "idle.reauth.deactivated", passkey: false, code: false } as const;
    case "tenant_inactive": return { message: "idle.reauth.blocked", bare: "common.failed.code.tenant_inactive", passkey: false, code: false } as const;
    case "session_signed_out_elsewhere": return { message: "idle.reauth.elsewhere", passkey: true, code: false } as const;
    case "session_revoked": return { message: "idle.reauth.admin", passkey: true, code: false } as const;
    default: return { message: "idle.reauth.body", passkey: true, code: false } as const;
  }
}

/** Only a closed company lets its people take along what they typed: a blocked person must not leave with colleagues' data. */
export const mayCopy = (reason: string | null) => reason === "tenant_inactive";

/** What the sign-in page says to somebody whose account or company is shut: nobody signs in here again. */
export function shutOut(reason: string | null) {
  const recovery = sessionRecovery(reason);
  return recovery.code ? undefined : recovery.bare;
}
