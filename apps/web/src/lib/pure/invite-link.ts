// SPDX-License-Identifier: LicenseRef-Proprietary

/** Builds an invite URL keeping the one-time code strictly in the client-side `#otp=` fragment. `birth`: the code also asks the birth date. */
export const buildInviteUrl = (origin: string, otp: string, birth = false): string =>
  `${origin.replace(/\/+$/, "")}/login#otp=${encodeURIComponent(otp.trim())}${birth ? "&birth=1" : ""}`;
