// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { Button, Form } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { operatorId, recoveryWrite, type Issued, type Org, type OpsRecoveryRead, type RecoveryCommand } from "../api";
import { recoveryAction } from "../domain/ops-recovery";
import { ClockRecovery } from "./clock-recovery";
import { OpsRecoveryOpenSheet } from "./ops-recovery-open-sheet";
import s from "./tenants.module.css";

export function OpsRecovery({ org, data, embedded = false, onIssued }: { org: Org; data: OpsRecoveryRead; embedded?: boolean; onIssued: (issued: Issued) => void }) {
  const [opening, setOpening] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [reason, setReason] = useState("");
  const [tried, setTried] = useState(false);
  const request = data.request;
  const [clock, setClock] = useState(Date.now);
  const holdUntil = data.state === "HOLD" ? request?.hold_until : null;
  useEffect(() => {
    if (!holdUntil) return;
    // One local state transition at the server's hold boundary; no network refresh.
    const timer = window.setTimeout(() => setClock(Date.now()), Math.max(0, Date.parse(holdUntil) - Date.now()));
    return () => window.clearTimeout(timer);
  }, [holdUntil]);
  const user = operatorId();
  const requester = Boolean(user && request?.requested_by === user);
  const party = Boolean(user && (requester || request?.approved_by === user));
  // An issued recovery gives a fresh code until its person has a passkey again, at most for a day after the first.
  const again = data.state === "ISSUED" && party && !data.ops_has_passkey && clock < Date.parse(request?.issued_at ?? "") + 86_400_000;
  const primary = recoveryAction(again ? "READY" : data.state, data.recovery_available, data.second_operator_available, data.state === "WAITING_APPROVAL" ? requester : party, org.status === "ACTIVE", holdUntil, clock);
  const write = useCommand({
    // The name read before the code was issued: once it is used, the answer names the next request's holder.
    run: async (command: RecoveryCommand, key: string) => ({ ...await recoveryWrite(org, request!.id, command, key), holder: data.holder_name }),
    invalidates: ["/api/platform"],
    forget: true,
    onSuccess: (result) => {
      setCancelling(false);
      setReason("");
      if (result.otp && result.expires_at) onIssued({ org: org.name, otp: result.otp, expiresAt: result.expires_at, recoveryMinutes: data.code_ttl_minutes, holder: result.holder });
    },
  });
  const refusal = (code: string) => {
    const id = `opsRecovery.refusal.${code}`;
    return isMessageId(id) ? t(id) : undefined;
  };
  const running = request && data.state !== "CANCELLED" && (data.state !== "ISSUED" || again);
  const canCancel = party && running;
  const reasonText = primary === "inactive" ? t("opsRecovery.inactive") : primary === "notEnrolled" ? t("opsRecovery.notEnrolled")
    : primary === "noSecondOperator" ? t("opsRecovery.noSecondOperator")
      : primary === "otherOperator" ? t("opsRecovery.otherOperator")
        : primary === "notParty" ? t("opsRecovery.notParty") : undefined;
  const btnSize = embedded ? "sm" : undefined;
  const actor = request?.requested_by_name ?? t("opsRecovery.operator");
  const content = <>
    {request && <p className={s.note}>
      {running && data.holder_name ? t("opsRecovery.openedFor", { name: data.holder_name, actor }) : t("opsRecovery.openedBy", { actor })} {data.state === "WAITING_APPROVAL" && t("opsRecovery.waiting")}
      {request.hold_until && (data.state === "HOLD" || data.state === "READY") && <>{t("opsRecovery.holdUntil", { at: fmtDateTime(request.hold_until) })} {t("opsRecovery.cancellable")}</>}
      {data.state === "ISSUED" && t("opsRecovery.issued", { minutes: data.code_ttl_minutes })}
      {primary === "cancelled" && t("opsRecovery.cancelled", { actor: request.cancelled_by_name ?? t("opsRecovery.operator"), reason: request.cancel_reason ?? "—" })}
    </p>}
    {!cancelling && <PasskeyError error={write.error} own={refusal} />}
    <div className={s.actions}>
      {(primary === "open" || ((primary === "cancelled" || primary === "issued") && data.recovery_available && data.second_operator_available && org.status === "ACTIVE")) && <Button size={btnSize} onClick={() => setOpening(true)}>{t("opsRecovery.open")}</Button>}
      {primary === "approve" && <Button disabled={write.isPending} onClick={() => write.mutate({ action: "approve" })}>{t("opsRecovery.approve")}</Button>}
      {primary === "issue" && <Button disabled={write.isPending} onClick={() => write.mutate({ action: "issue" })}>{t(again ? "opsRecovery.issueAgain" : "opsRecovery.issue")}</Button>}
      {reasonText && <DisabledReason reason={reasonText} control={(p) => <Button size={btnSize} {...p}>{data.state === "WAITING_APPROVAL" ? t("opsRecovery.approve") : data.state === "READY" ? t("opsRecovery.issue") : t("opsRecovery.open")}</Button>} />}
      {primary === "hold" && <DisabledReason reason={t("opsRecovery.hold")} control={(p) => <Button size={btnSize} {...p}>{t("opsRecovery.issue")}</Button>} />}
      {canCancel && <Button size={btnSize} disabled={write.isPending} onClick={() => { setTried(false); setCancelling(true); }}>{t("opsRecovery.cancel")}</Button>}
      {org.status === "ACTIVE" && <ClockRecovery key={org.id} org={org} />}
    </div>
    {opening && <OpsRecoveryOpenSheet org={org} data={data} onClose={() => setOpening(false)} />}
    {cancelling && <Dialog open title={t("opsRecovery.cancel")} onClose={() => setCancelling(false)} dismissable={!reason && !write.isPending}>
      <Form className="form" onSubmit={() => { setTried(true); if (reason.trim()) write.mutate({ action: "cancel", reason: reason.trim() }); }} noValidate>
        <Field label={t("opsRecovery.cancelReason")} required error={tried && !reason.trim() ? t("opsRecovery.required") : undefined}>
          {(p) => <TextArea {...p} value={reason} onChange={(e) => setReason(e.target.value)} disabled={write.isPending} />}
        </Field>
        <PasskeyError error={write.error} own={refusal} />
        <div className="form__actions">
          <Button onClick={() => setCancelling(false)} disabled={write.isPending}>{t("common.cancel")}</Button>
          <Button type="submit" variant="primary" disabled={write.isPending}>{t("opsRecovery.cancel")}</Button>
        </div>
      </Form>
    </Dialog>}
  </>;
  // The record pane's RecordPaneSection draws the heading and owns the named region.
  if (embedded) return <div className={s.embedded}>{content}</div>;
  return <section className={s.section} aria-labelledby="tenant-ops-recovery">
    <h3 id="tenant-ops-recovery" className={s.heading}>{t("opsRecovery.title")}</h3>
    {content}
  </section>;
}
