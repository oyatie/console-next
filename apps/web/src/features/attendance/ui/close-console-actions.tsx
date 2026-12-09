// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { isMessageId, t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { HandoffState } from "../../../ui/handoff/handoff";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import type {
  AttendanceCloseAttestation,
  AttendanceMonthCloseItem,
  ClosePreflightWithGuard,
} from "../api";
import s from "./attendance-console.module.css";

function checkLabel(key: string, note?: string | null): string {
  if (note) {
    const noteId = `attendance.close.guard.note.${note}`;
    if (isMessageId(noteId)) return t(noteId);
    return note;
  }
  const keyId = `attendance.close.guard.check.${key}`;
  return isMessageId(keyId) ? t(keyId) : key;
}

export function CloseConsoleActions({
  row,
  activePreflight,
  preflightError,
  preflightPending,
  onRunPreflight,
  onAttest,
  attestPending = false,
  attestError = null,
  attestedReceipt = null,
  onOpenConfirm,
  onOpenAmend,
}: {
  row: AttendanceMonthCloseItem;
  activePreflight: ClosePreflightWithGuard | null;
  preflightError: unknown;
  preflightPending: boolean;
  onRunPreflight: () => void;
  onAttest?: () => void;
  attestPending?: boolean;
  attestError?: unknown;
  attestedReceipt?: AttendanceCloseAttestation | null;
  onOpenConfirm: () => void;
  onOpenAmend: () => void;
}) {
  const hardBlocked = Boolean(
    activePreflight &&
      activePreflight.checks.some((c) => !c.ok && c.key !== "second_person_attestation"),
  );
  const attestation = activePreflight?.second_person_attestation ?? null;
  const canAttestForClose = Boolean(
    onAttest && activePreflight && !activePreflight.self_prepared && !hardBlocked,
  );
  return (
    <>
      {row.close?.period_lock_id ? (
        <RecordPaneSection title={t("attendance.close.handoffTitle")}>
          <HandoffState
            title={t("attendance.close.handoffTitle")}
            from={{ who: t("attendance.close.closed"), note: t("attendance.close.handoffSummary") }}
            to={{
              who: t("attendanceRecords.month.requestUnlock"),
              note: (
                <Link
                  to="/people/period-locks"
                  search={{ unlock: row.close.period_lock_id }}
                  className={buttonClass("secondary", { size: "sm", className: s.nowrap })}
                >
                  {t("attendanceRecords.month.requestUnlock")}
                </Link>
              ),
            }}
          />
        </RecordPaneSection>
      ) : null}
      {!row.closed ? (
        <RecordPaneSection title={t("attendance.close.preflightTitle")}>
          <CommandError error={preflightError ?? attestError} />
          {activePreflight?.second_person_required && (
            <div role="status" className="t-xs">
              {attestation
                ? t("attendance.close.guard.attestationReady", {
                    attester: attestation.attested_by.slice(0, 8),
                    digest: attestation.state_digest.slice(0, 8),
                  })
                : t("attendance.close.guard.secondPersonBanner", {
                    count: activePreflight.other_close_holders ?? 1,
                  })}
            </div>
          )}
          {activePreflight?.sole_holder_step_up_required && (
            <div role="status" className="t-xs">{t("attendance.close.guard.soleHolderBanner")}</div>
          )}
          {attestedReceipt && (
            <div role="status" className="t-xs">
              {t("attendance.close.guard.attestedDone", {
                digest: attestedReceipt.state_digest.slice(0, 8),
              })}
            </div>
          )}
          {activePreflight && (
            <KeyValue
              density="dense"
              label={t("attendance.close.preflightTitle")}
              items={activePreflight.checks.map((c, i) => ({
                key: `${c.key}-${i}`,
                label: checkLabel(c.key, c.note),
                value: (
                  <Chip tone={c.ok ? "ok" : c.warn ? "warn" : "danger"}>
                    {t(c.ok ? "attendance.close.readyChip" : c.warn ? "attendance.close.warningChip" : "attendance.close.blockerChip")}
                  </Chip>
                ),
              }))}
            />
          )}
          <div className={s.paneActions}>
            <Button
              size="sm"
              variant="secondary"
              className={s.nowrap}
              disabled={preflightPending}
              onClick={onRunPreflight}
            >
              {t("attendance.close.preflightRun")}
            </Button>
            {canAttestForClose && (
              <Button
                size="sm"
                variant="secondary"
                className={s.nowrap}
                disabled={attestPending || preflightPending}
                onClick={onAttest}
              >
                {t("attendance.close.guard.attestButton")}
              </Button>
            )}
            {activePreflight && hardBlocked ? (
              <DisabledReason
                reason={t("attendance.close.blockedReason")}
                control={props => (
                  <Button {...props} size="sm" variant="primary" className={s.nowrap}>
                    {t("attendance.close.confirmButton")}
                  </Button>
                )}
              />
            ) : (
              <Button
                size="sm"
                variant="primary"
                className={s.nowrap}
                disabled={preflightPending}
                onClick={onOpenConfirm}
              >
                {t("attendance.close.confirmButton")}
              </Button>
            )}
          </div>
        </RecordPaneSection>
      ) : (
        <div className={s.paneActions}>
          <Button
            size="sm"
            variant="secondary"
            className={s.nowrap}
            onClick={onOpenAmend}
          >
            {t("attendance.close.amendButton")}
          </Button>
        </div>
      )}
    </>
  );
}
