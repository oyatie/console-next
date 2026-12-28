// SPDX-License-Identifier: LicenseRef-Proprietary
import { normalizeOtp } from "./otp";

/** The code of an invite link, and whether it also asks the birth date. */
export function readHashOtp(): { otp: string; birth: boolean } | null {
  if (typeof window === "undefined") return null;
  const hash = window.location.hash;
  if (!hash || hash.length <= 1) return null;
  const params = new URLSearchParams(hash.slice(1));
  const fragOtp = params.get("otp")?.trim();
  return fragOtp ? { otp: normalizeOtp(fragOtp), birth: params.has("birth") } : null;
}
