// SPDX-License-Identifier: LicenseRef-Proprietary
/** Routing hints decoded from the access token. The server re-verifies every request. */
export type Claims = {
  sub: string;
  org: string;
  name?: string;
  roles: string[];
  platform: boolean;
  read_only: boolean;
  /** A one-time-code session: the server lets it reach only consent, passkey registration, refresh and sign-out. */
  enrollment?: boolean;
  /** Somebody who has left, until when (Unix seconds): the server lets them reach only their own pay slips and certificates. */
  former_until?: number;
  /** Expiry, Unix seconds on the server's clock. */
  exp?: number;
};
export function decode(token: string | null): Claims | null {
  const part = token?.split(".")[1];
  if (!part) return null;
  try {
    const bytes = Uint8Array.from(atob(part.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
    return JSON.parse(new TextDecoder().decode(bytes)) as Claims;
  } catch {
    return null;
  }
}
