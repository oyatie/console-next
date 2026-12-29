// SPDX-License-Identifier: LicenseRef-Proprietary
/** The sign-in code as it is typed, and what a refused sign-in says. */
import { ApiError, OTP_GROUP_LENGTH, OTP_LENGTH } from "@console/api";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { signInError } from "../lib/refusal";

/** Canonicalize 10-char Crockford OTPs (which hold no O, I or L: read as the digits they look like); keep case-sensitive `cop_` operator tokens and legacy short codes intact. */
export const normalizeOtp = (text: string) => {
  const raw = text.replace(/\s/g, "");
  if (raw.startsWith("cop_")) return raw;
  const symbols = raw.replaceAll("-", "");
  if (symbols.length < OTP_LENGTH) return raw;
  const folded = symbols.toUpperCase().slice(0, OTP_LENGTH).replaceAll("O", "0").replace(/[IL]/g, "1");
  return `${folded.slice(0, OTP_GROUP_LENGTH)}-${folded.slice(OTP_GROUP_LENGTH)}`;
};

/** Where to turn after a failed sign-in: a rejected code (an expired one has its own whole sentence), or no passkey on this device. */
export type Recovery = "code" | "passkey" | null;
export const codeRecovery = (e: unknown): Recovery => (e instanceof ApiError && e.status === 401 && e.code !== "code_expired" && !datedCode(e) ? "code" : null);
/** The right code on the wrong day: used before, so that whoever holds the slip notices somebody else's sign-in, or its first day is still ahead. */
export const datedCode = (e: unknown) => {
  if (!(e instanceof ApiError)) return null;
  const { used_at: used, starts_at: starts } = e.details;
  if (e.code === "code_used" && typeof used === "string") return t("auth.login.codeUsed", { at: fmtDateTime(used) });
  return e.code === "code_not_started" && typeof starts === "string" ? t("auth.login.codeNotStarted", { at: fmtDate(starts) }) : null;
};
export const passkeyRecovery = (e: unknown): Recovery => (signInError(e) === null ? "passkey" : null);
