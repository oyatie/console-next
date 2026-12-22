// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button, Form } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { Dialog } from "../../../ui/dialog";
import { Field, TextInput } from "../../../ui/field/field";
import { approveClockRecovery, clockRecoveryQuery, requestClockRecovery, type Org } from "../api";

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const refusal = (code: string) => code === "clock_recovery_refused" ? t("opsRecovery.clock.refused") : undefined;

export function ClockRecovery({ org }: { org: Org }) {
  const [open, setOpen] = useState(false);
  return <>
    <Button size="sm" onClick={() => setOpen(true)}>{t("opsRecovery.clock.title")}</Button>
    {open && <RequestDialog org={org} onClose={() => setOpen(false)} />}
  </>;
}

function RequestDialog({ org, onClose }: { org: Org; onClose: () => void }) {
  const [lookup, setLookup] = useState(false);
  const [value, setValue] = useState("");
  const [day, setDay] = useState("");
  const [invalidDay, setInvalidDay] = useState(false);
  const [request, setRequest] = useState("");
  const [tried, setTried] = useState(false);
  const id = value.trim().toLowerCase();
  const today = todayKst();
  const open = useCommand({
    run: async (_: void, key: string) => {
      await requestClockRecovery(org.id, key, id, day);
      return key;
    },
    verify: async (_, key) => {
      await clockRecoveryQuery(org.id, key).queryFn();
      return key;
    },
    onSuccess: (key) => { setValue(""); setDay(""); setRequest(key); },
    forget: true,
  });
  const submit = () => {
    if (open.isPending) return;
    setTried(true);
    if (!uuid.test(id)) return;
    if (lookup) setRequest(id);
    else if (day && !invalidDay && day <= today) open.mutate(undefined);
  };
  return <Dialog open title={t("opsRecovery.clock.scope", { org: org.name })} onClose={onClose} dismissable={!open.isPending && !value && !day}>
    {request ? <Review org={org} rid={request} own={!lookup} /> :
      <Form className="form" onSubmit={submit} noValidate>
        <Field label={lookup ? t("opsRecovery.clock.request") : t("opsRecovery.clock.employee")} required
          error={tried && !uuid.test(id) ? t("opsRecovery.clock.invalid") : undefined}>
          {(props) => <TextInput {...props} autoComplete="off" spellCheck={false} value={value}
            onChange={(e) => setValue(e.target.value)} disabled={open.isPending} />}
        </Field>
        {!lookup && <Field required label={t("opsRecovery.clock.date")}>
          {(props) => <DateInput {...props} required value={day} onChange={setDay} onInvalid={setInvalidDay}
            today={today} max={today} showErrors={tried} disabled={open.isPending} />}
        </Field>}
        <PasskeyError error={open.error} own={refusal} />
        <div className="form__actions">
          <Button disabled={open.isPending} onClick={() => {
            setLookup(!lookup); setTried(false); setValue(""); setDay(""); setInvalidDay(false); open.reset();
          }}>{lookup ? t("opsRecovery.clock.new") : t("opsRecovery.clock.lookup")}</Button>
          <Button type="submit" variant="primary" disabled={open.isPending}>
            {lookup ? t("opsRecovery.clock.lookup") : t("opsRecovery.clock.open")}
          </Button>
        </div>
      </Form>}
  </Dialog>;
}

function Review({ org, rid, own }: { org: Org; rid: string; own: boolean }) {
  const read = useQuery({ ...clockRecoveryQuery(org.id, rid), gcTime: 0, retry: false });
  const approve = useCommand({
    run: async (hash: string) => { await approveClockRecovery(org.id, rid, hash); },
    verify: async (hash) => {
      const status = await clockRecoveryQuery(org.id, rid).queryFn();
      if (!status.approved || status.review_hash !== hash) throw new Error("clock_recovery_unconfirmed");
    },
    onSuccess: () => { void read.refetch(); },
  });
  return <>
    <Field label={t("opsRecovery.clock.request")} required={null}>{(props) => <TextInput {...props} readOnly value={rid} />}</Field>
    <QueryState q={read} own={refusal} compact>{(data) => {
      const { missing_events, material_refs, preview_lines, review_hash, invalidated_lines } = data;
      if (!review_hash || !/^[0-9a-f]{64}$/.test(review_hash) ||
          missing_events == null || !Number.isSafeInteger(missing_events) || missing_events <= 0 || material_refs !== missing_events ||
          preview_lines == null || !Number.isSafeInteger(preview_lines) || preview_lines < 0)
        return <output>{t("opsRecovery.clock.waiting")}</output>;
      return <>
        <dl>
          <dt>{t("opsRecovery.clock.events")}</dt><dd>{missing_events}</dd>
          <dt>{t("opsRecovery.clock.refs")}</dt><dd>{material_refs}</dd>
          <dt>{t("opsRecovery.clock.lines")}</dt><dd>{preview_lines}</dd>
        </dl>
        <Field label={t("opsRecovery.clock.hash")} required={null}>{(props) => <TextInput {...props} readOnly value={review_hash} />}</Field>
        {data.applied && invalidated_lines != null ? <output>{t("opsRecovery.clock.applied", { count: invalidated_lines })}</output>
          : data.approved || approve.isSuccess ? <output>{t("opsRecovery.clock.approved")}</output>
          : own ? <output>{t("opsRecovery.otherOperator")}</output>
          : <Button variant="primary" disabled={!read.isSuccess || read.isFetching || read.isPlaceholderData || approve.isPending ||
                data.approved !== false || data.applied !== false || invalidated_lines !== null}
              onClick={() => approve.mutate(review_hash)}>{t("opsRecovery.clock.approve")}</Button>}
      </>;
    }}</QueryState>
    <PasskeyError error={approve.error} own={refusal} />
    <Button disabled={read.isFetching || approve.isPending} onClick={() => void read.refetch()}>{t("opsRecovery.clock.refresh")}</Button>
  </>;
}
