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
  confirmCloseWithGuard,
  verifySoleHolderStepUp,
  type ClosePreflightWithGuard,
} from "../api";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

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
  const [secondAttesterId, setSecondAttesterId] = useState("");
  const [stepUpReceiptId, setStepUpReceiptId] = useState("");
  const needsSecondPerson = Boolean(preflight?.second_person_required);
  const needsSoleStepUp = Boolean(preflight?.sole_holder_step_up_required);
  const hardBlocked = Boolean(
    preflight && preflight.checks.some((c) => !c.ok && c.key !== "second_person_attestation"),
  );
  const validSecondAttester = UUID_RE.test(secondAttesterId.trim());
  const validReceipt = UUID_RE.test(stepUpReceiptId.trim());

  const stepUpCmd = useCommand({
    run: async () => {
      const receipt = await verifySoleHolderStepUp();
      setStepUpReceiptId(receipt);
      return receipt;
    },
  });

  const cmd = useCommand({
    run: () =>
      confirmCloseWithGuard(month, branchScope, {
        second_attester_user_id: needsSecondPerson ? secondAttesterId.trim() : undefined,
        step_up_receipt_id: needsSoleStepUp ? stepUpReceiptId.trim() : undefined,
      }),
    invalidates: ["/api/v1/attendance", "/api/v1/period-locks"],
    awaitFirstRead: true,
    announce: () => t("attendance.close.closedDone", { month }),
    onSuccess: () => onClose(),
  });

  const blockedReason = hardBlocked
    ? t("attendance.close.blockedReason")
    : needsSecondPerson && !validSecondAttester
      ? t("attendance.close.guard.secondAttesterMissing")
      : needsSoleStepUp && !validReceipt
        ? t("attendance.close.guard.soleHolderMissingReceipt")
        : !attest.includes("attest")
          ? t("attendance.close.attestLabel")
          : undefined;

  const handleVerifyStepUp = () => {
    stepUpCmd.mutate(undefined);
  };

  return (
    <Composer
      open
      title={t("attendance.close.confirmButton")}
      subtitle={`${month} · ${scopeLabel}`}
      action={{ kind: "attendanceClose", mode: "complete" }}
      onClose={onClose}
      pending={cmd.isPending || stepUpCmd.isPending}
      error={cmd.error ?? stepUpCmd.error}
      notice={<CommandError error={cmd.error ?? stepUpCmd.error} />}
      consequence={branchScope === "org" ? t("attendance.close.attestNote") : undefined}
      dirty={attest.length > 0 || Boolean(secondAttesterId || stepUpReceiptId)}
      blocked={blockedReason ? { reason: blockedReason } : undefined}
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      {branchScope === "org" && <Banner tone="info">{t("attendance.close.attestNote")}</Banner>}
      {needsSecondPerson && (
        <>
          <div role="status" className="t-xs">
            {t("attendance.close.guard.secondPersonBanner", {
              count: preflight?.other_close_holders ?? 1,
            })}
          </div>
          <Field
            label={t("attendance.close.guard.secondAttesterField")}
            required
          >
            {(props) => (
              <TextInput
                {...props}
                value={secondAttesterId}
                placeholder={t("attendance.close.guard.secondAttesterHint")}
                onChange={(e) => setSecondAttesterId(e.target.value)}
              />
            )}
          </Field>
        </>
      )}
      {needsSoleStepUp && (
        <>
          <div role="status" className="t-xs">{t("attendance.close.guard.soleHolderBanner")}</div>
          {validReceipt ? (
            <div role="status" className="t-xs">
              {t("attendance.close.guard.soleHolderVerified", {
                receipt: stepUpReceiptId.slice(0, 8),
              })}
            </div>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={stepUpCmd.isPending}
              onClick={handleVerifyStepUp}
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
