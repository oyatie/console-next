// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { passkeysSupported } from "@console/api/web";
import { t } from "@console/i18n";
import { Button } from "../ui/button/button";
import { buttonClass } from "../ui/button/button-class";
import { TextInput } from "../ui/field/field";

const KAKAO = /KAKAOTALK/i;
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

/** Takes the address that was opened, the code of an invite link included, to a browser that can go on with it. */
export function OtherBrowser({ address }: { address: string }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(address);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };
  return (
    <>
      {KAKAO.test(navigator.userAgent) && <a className={buttonClass("primary")} href={`kakaotalk://web/openExternal?url=${encodeURIComponent(address)}`}>{t("auth.login.openBrowser")}</a>}
      {copied === false
        ? <TextInput aria-label={t("auth.login.copyAddress")} readOnly value={address} onFocus={(e) => e.target.select()} />
        : <Button onClick={() => void copy()}>{t(copied ? "auth.login.addressCopied" : "auth.login.copyAddress")}</Button>}
    </>
  );
}
