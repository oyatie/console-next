// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, type ComponentProps, type ReactNode } from "react";
import { isMessageId, t } from "@console/i18n";
import { focusStays } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { ServerPicker } from "../../../ui/server-picker/server-picker";

const accountRefusal = (code: string) => {
  const id = `accounts.code.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};

/** The same link draft, pending confirmation and refusal on either side of an account–employee link. */
export function AccountLinkEditor({ picker, pending, busy, error, own, focusPicker, children }: {
  picker?: ComponentProps<typeof ServerPicker>;
  pending?: { title: string; approve?: () => void; cancel?: () => void };
  busy: boolean;
  error?: Error | null;
  own?: ComponentProps<typeof PasskeyError>["own"];
  focusPicker?: boolean;
  children?: ReactNode;
}) {
  const editor = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (focusPicker || (error && !focusStays.has(error))) editor.current?.querySelector<HTMLInputElement>('[role="combobox"]')?.focus();
  }, [focusPicker, error]);
  return <div className="form" ref={editor}>
    {pending ? <Banner tone="info" live="polite" title={pending.title}
      actions={(pending.approve || pending.cancel) && <>
        {pending.cancel && <Button disabled={busy} onClick={pending.cancel}>{t("people.account.cancelRequest")}</Button>}
        {pending.approve && <Button variant="primary" disabled={busy} onClick={pending.approve}>
          {t("uiOverrideSheet.stepUp", { action: t("org.change.step.APPROVED") })}
        </Button>}
      </>}
    /> : picker && <>
      <ServerPicker {...picker} />
      {children}
    </>}
    <PasskeyError error={error} own={own ?? accountRefusal} />
  </div>;
}
