// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { passkeysSupported } from "@console/api/web";

// By name, because on an iPhone these have the passkey functions and refuse every use of them.
// shortcut: only the chat apps named here; another app's browser on an iPhone still fails at the passkey, add it when one is met.
const CHAT_APP = /KAKAOTALK|NAVER\(inapp|\bLine\/|\bBAND\/|FBA[NV]\/|Instagram/i;

/** What keeps a passkey off this device, known before anything is tried: a chat app's own browser, a browser without passkeys, a phone without a screen lock. */
export function usePasskeyObstacle() {
  const [obstacle, setObstacle] = useState<"app" | "browser" | "lock" | null>(() => (CHAT_APP.test(navigator.userAgent) ? "app" : passkeysSupported() ? null : "browser"));
  useEffect(() => {
    // A computer that keeps none itself signs in with a phone or a security key.
    if (obstacle || !matchMedia("(hover: none) and (pointer: coarse)").matches) return;
    void PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable().then((kept) => kept || setObstacle("lock"), () => undefined);
  }, [obstacle]);
  return obstacle;
}
