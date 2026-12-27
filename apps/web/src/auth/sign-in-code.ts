// SPDX-License-Identifier: LicenseRef-Proprietary
import { OTP_GROUP_LENGTH, OTP_LENGTH } from "@console/api";

/** Canonicalize 10-char Crockford OTPs (which hold no O, I or L: read as the digits they look like); keep case-sensitive `cop_` operator tokens and legacy short codes intact. */
export const normalizeOtp = (text: string) => {
  const raw = text.replace(/\s/g, "");
  if (raw.startsWith("cop_")) return raw;
  const symbols = raw.replaceAll("-", "");
  if (symbols.length < OTP_LENGTH) return raw;
  const folded = symbols.toUpperCase().slice(0, OTP_LENGTH).replaceAll("O", "0").replace(/[IL]/g, "1");
  return `${folded.slice(0, OTP_GROUP_LENGTH)}-${folded.slice(OTP_GROUP_LENGTH)}`;
};

/** The code of an invite link, and whether it also asks the birth date. */
export function readHashOtp(): { otp: string; birth: boolean } | null {
  if (typeof window === "undefined") return null;
  const hash = window.location.hash;
  if (!hash || hash.length <= 1) return null;
  const params = new URLSearchParams(hash.slice(1));
  const fragOtp = params.get("otp")?.trim();
  return fragOtp ? { otp: normalizeOtp(fragOtp), birth: params.has("birth") } : null;
}
