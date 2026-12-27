// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  cancelledRecoveryNotice,
  dismissCancelledRecoveryNotice,
  generateRecoveryCodes,
  recoveryStatus,
  subscribeCancelledRecovery,
  upsertRecoveryContact,
} from "@console/api/recovery";
import { t } from "@console/i18n";
import { tr } from "@console/i18n/auth-recovery";
import { read } from "../lib/query";
import { announce } from "../lib/react/announce";
import { signInError } from "../lib/refusal";
import { Banner } from "../ui/banner/banner";
import { Button } from "../ui/button/button";
import { Card } from "../ui/card/card";
import { Checks } from "../ui/choice/checks";
import { Chip } from "../ui/chip";
import { Dialog } from "../ui/dialog";
import { Field, TextInput } from "../ui/field/field";

export function SetupPasskeyRecovery({
  status,
  consented,
  busy,
  setBusy,
  onError,
}: {
  /** Read with this card's chunk, so the card renders with the screen; undefined when that read failed. */
  status: Awaited<ReturnType<typeof recoveryStatus>> | undefined;
  /** Both required items are confirmed: the card asks for an e-mail address, so it opens only after them. */
  consented: boolean;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  onError: (msg: string | null) => void;
}) {
  const recoveryConsentDesc = useId();
  const [contactValue, setContactValue] = useState("");
  const [contactConsent, setContactConsent] = useState<string[]>([]);
  const [issued, setIssued] = useState<{ codes: string[]; masked: string } | null>(null);
  const autoCancelled = useSyncExternalStore(subscribeCancelledRecovery, cancelledRecoveryNotice, () => false);
  const recStatus = useQuery({
    ...read("/api/v1/auth/recovery/status", recoveryStatus),
    initialData: status,
    enabled: status !== undefined,
    retry: false,
    refetchOnWindowFocus: false,
  });

  const eligible = Boolean(recStatus.data?.eligible);
  if (!eligible && !autoCancelled) return null;

  const saveRecoveryAndIssue = async () => {
    if (!contactValue.trim() || !contactConsent.includes("recovery") || busy) return;
    setBusy(true);
    onError(null);
    try {
      const contact = await upsertRecoveryContact({ channel: "EMAIL", value: contactValue.trim(), consentAccepted: true });
      const batch = await generateRecoveryCodes();
      setIssued({ codes: batch.codes, masked: contact.masked_value });
      await recStatus.refetch();
    } catch (e) {
      onError(signInError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      {autoCancelled && (
        <Banner live="polite">
          {t("auth.recovery.autoCancelled")}
          <Button variant="ghost" size="sm" onClick={dismissCancelledRecoveryNotice}>{t("common.closePanel")}</Button>
        </Banner>
      )}
      {eligible && consented && recStatus.data && (
        <Card title={tr("auth.setup.recovery.title")}>
          <div className="form">
            {recStatus.data.contact && (
              <div className="row">
                <span>
                  {tr("auth.setup.recovery.ready", {
                    masked: recStatus.data.contact.masked_value,
                    remaining: recStatus.data.codes.remaining,
                    total: recStatus.data.codes.total,
                  })}
                </span>
                {recStatus.data.contact.review_pending && <Chip>{tr("auth.setup.recovery.reviewPending")}</Chip>}
              </div>
            )}
            {recStatus.data.contact?.channel === "PHONE" && <Banner>{tr("auth.setup.recovery.replacePhone")}</Banner>}
            <Field label={tr("auth.setup.recovery.channel.EMAIL")} required={false}>
              {(p) => (
                <TextInput
                  {...p}
                  readOnly={busy}
                  type="email"
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                  value={contactValue}
                  onChange={(e) => setContactValue(e.target.value)}
                />
              )}
            </Field>
            <Checks
              label={tr("auth.setup.recovery.title")}
              items={[{ id: "recovery", label: tr("auth.setup.recovery.consent"), description: recoveryConsentDesc }]}
              value={contactConsent}
              onChange={setContactConsent}
              isDisabled={busy}
            />
            <p className="muted auth__terms" id={recoveryConsentDesc}>{tr("auth.setup.recovery.consentBody")}</p>
            <Button disabled={busy || !contactValue.trim() || !contactConsent.includes("recovery")} onClick={() => void saveRecoveryAndIssue()}>
              {tr("auth.setup.recovery.saveAndIssue")}
            </Button>
          </div>
        </Card>
      )}
      {issued && (
        <Dialog open title={tr("auth.setup.recovery.codesTitle")} onClose={() => setIssued(null)} dismissable={false}>
          <p className="muted">{tr("auth.setup.recovery.codesOnce")} {tr("auth.setup.recovery.contactTested", { masked: issued.masked })}</p>
          <pre className="secret">{issued.codes.join("\n")}</pre>
          <div className="form__actions">
            <Button
              onClick={() =>
                void navigator.clipboard
                  .writeText(issued.codes.join("\n"))
                  .then(() => announce(tr("auth.setup.recovery.copiedAll")), () => announce(t("common.copyFailed")))
              }
            >
              {tr("auth.setup.recovery.copyAll")}
            </Button>
            <Button variant="primary" onClick={() => setIssued(null)}>
              {tr("auth.setup.recovery.savedAck")}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
