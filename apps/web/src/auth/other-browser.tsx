// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button } from "../ui/button/button";
import { buttonClass } from "../ui/button/button-class";
import { TextInput } from "../ui/field/field";
import { OutLink } from "../ui/out-link";

const KAKAO = /KAKAOTALK/i;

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
      {KAKAO.test(navigator.userAgent) && <OutLink className={buttonClass("primary")} href={`kakaotalk://web/openExternal?url=${encodeURIComponent(address)}`}>{t("auth.login.openBrowser")}</OutLink>}
      {copied === false
        ? <TextInput aria-label={t("auth.login.copyAddress")} readOnly value={address} onFocus={(e) => e.target.select()} />
        : <Button onClick={() => void copy()}>{t(copied ? "auth.login.addressCopied" : "auth.login.copyAddress")}</Button>}
    </>
  );
}
