// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { TextInput } from "../../../ui/field/text-input";
import {
  amendClose,
  assertSoleHolderCloseStepUp,
  confirmCloseWithGuard,
  type ClosePreflightWithGuard,
  type CloseStepUpEnvelope,
} from "../api";

export function CloseConfirmSheet({
  month,
  branchScope,
  scopeLabel,
  preflight,
  onClose,
}: {
  month: string;
  branchScope: string;
  scopeLabel: string;
  preflight: ClosePreflightWithGuard | null;
  onClose: () => void;
}) {
  const [attest, setAttest] = useState<string[]>([]);
  const [stepUpEnvelope, setStepUpEnvelope] = useState<CloseStepUpEnvelope | null>(null);
  const [stepUpPending, setStepUpPending] = useState(false);
  const [stepUpError, setStepUpError] = useState<unknown>(null);
  const needsSecondPerson = Boolean(preflight?.second_person_required);
  const needsSoleStepUp = Boolean(preflight?.sole_holder_step_up_required);
  const attestation = preflight?.second_person_attestation ?? null;
  const stepUpBinding = preflight?.step_up_binding ?? null;
  const hardBlocked = Boolean(
    preflight && preflight.checks.some((c) => !c.ok && c.key !== "second_person_attestation"),
  );

  async function verifyStepUp() {
    if (!stepUpBinding) {
      setStepUpError(new Error("passkey_step_up_binding_missing"));
      return;
    }
    setStepUpPending(true);
    setStepUpError(null);
    try {
      const envelope = await assertSoleHolderCloseStepUp(stepUpBinding);
      setStepUpEnvelope(envelope);
    } catch (err) {
      setStepUpError(err);
    } finally {
      setStepUpPending(false);
    }
  }

  const cmd = useCommand({
    run: async () => {
      try {
        return await confirmCloseWithGuard(month, branchScope, {
          second_attestation_id: needsSecondPerson ? attestation?.id : undefined,
          step_up: needsSoleStepUp ? (stepUpEnvelope ?? undefined) : undefined,
        });
      } catch (err) {
        if (needsSoleStepUp) setStepUpEnvelope(null);
        throw err;
      }
    },
    invalidates: ["/api/v1/attendance", "/api/v1/period-locks"],
    awaitFirstRead: true,
    announce: () => t("attendance.close.closedDone", { month }),
    onSuccess: () => onClose(),
  });

  const blockedReason = hardBlocked
    ? t("attendance.close.blockedReason")
    : needsSecondPerson && !attestation
      ? t("attendance.close.guard.attestationMissing")
      : needsSoleStepUp && !stepUpEnvelope
        ? t("attendance.close.guard.soleHolderMissingReceipt")
        : !attest.includes("attest")
          ? t("attendance.close.attestLabel")
          : undefined;

  return (
    <Composer
      open
      title={t("attendance.close.confirmButton")}
      subtitle={`${month} · ${scopeLabel}`}
      action={{ kind: "attendanceClose", mode: "complete" }}
      onClose={onClose}
      pending={cmd.isPending || stepUpPending}
      error={cmd.error ?? stepUpError}
      notice={<CommandError error={cmd.error ?? stepUpError} />}
      consequence={branchScope === "org" ? t("attendance.close.attestNote") : undefined}
      dirty={attest.length > 0 || Boolean(stepUpEnvelope)}
      blocked={blockedReason ? { reason: blockedReason } : undefined}
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      {branchScope === "org" && <Banner tone="info">{t("attendance.close.attestNote")}</Banner>}
      {needsSecondPerson && (
        <div role="status" className="t-xs">
          {attestation
            ? t("attendance.close.guard.attestationReady", {
                attester: attestation.attested_by.slice(0, 8),
                digest: attestation.state_digest.slice(0, 8),
              })
            : t("attendance.close.guard.secondPersonBanner", {
                count: preflight?.other_close_holders ?? 1,
              })}
        </div>
      )}
      {needsSoleStepUp && (
        <>
          <div role="status" className="t-xs">{t("attendance.close.guard.soleHolderBanner")}</div>
          {stepUpEnvelope ? (
            <div role="status" className="t-xs">
              {t("attendance.close.guard.soleHolderVerified", {
                receipt: stepUpEnvelope.assertion.ceremony_id.slice(0, 8),
              })}
            </div>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={stepUpPending || !stepUpBinding}
              onClick={() => void verifyStepUp()}
            >
              {t("attendance.close.guard.soleHolderVerifyButton")}
            </Button>
          )}
        </>
      )}
      <Checks
        label={t("attendance.close.confirmButton")}
        items={[{ id: "attest", label: t("attendance.close.attestLabel") }]}
        value={attest}
        onChange={setAttest}
      />
    </Composer>
  );
}

export function CloseAmendSheet({
  closeId,
  scopeLabel,
  onClose,
}: {
  closeId: string;
  scopeLabel: string;
  onClose: () => void;
}) {
  const [reason, setReason] = useState("");
  const [detail, setDetail] = useState("");
  const [ref, setRef] = useState("");
  const cmd = useCommand({
    run: (_input: void, key) =>
      amendClose(closeId, {
        reason: reason.trim(),
        detail: detail.trim(),
        ref: ref.trim() || null,
      }, key),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: () => t("attendance.close.amendedDone"),
    onSuccess: () => onClose(),
  });

  const blocked = !reason.trim() || !detail.trim();

  return (
    <Composer
      open
      title={t("attendance.close.amendTitle")}
      subtitle={scopeLabel}
      action={{ kind: "attendanceClose", mode: "record" }}
      onClose={onClose}
      pending={cmd.isPending}
      error={cmd.error}
      notice={<CommandError error={cmd.error} />}
      dirty={Boolean(reason || detail || ref)}
      blocked={blocked ? { reason: t("attendance.issues.missingReason") } : undefined}
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      <Field label={t("attendance.close.amendReason")} required>
        {(props) => <TextInput {...props} value={reason} onChange={(e) => setReason(e.target.value)} />}
      </Field>
      <Field label={t("attendance.close.amendDetail")} required>
        {(props) => <TextArea {...props} value={detail} onChange={(e) => setDetail(e.target.value)} />}
      </Field>
      <Field label={t("attendance.close.amendRef")} required={false}>
        {(props) => <TextInput {...props} value={ref} onChange={(e) => setRef(e.target.value)} />}
      </Field>
    </Composer>
  );
}
