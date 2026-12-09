// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Button, Form } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { NumberField } from "../../../ui/number-field/number-field";
import { SettingsPattern } from "../../../ui/patterns/settings";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { accountPath, accountQuery, probe, saveAccount, type Account, type Settings } from "../api";

const empty: Settings = {
  display_name: "", email_address: "", from_name: "",
  imap_host: "", imap_port: 993, imap_security: "SSL_TLS", imap_username: "",
  smtp_host: "", smtp_port: 465, smtp_security: "SSL_TLS", smtp_username: "",
};
function editable(account: Account | null): Settings {
  if (!account) return { ...empty };
  const { display_name, email_address, from_name, imap_host, imap_port, imap_security, imap_username,
    smtp_host, smtp_port, smtp_security, smtp_username } = account;
  return { display_name, email_address, from_name, imap_host, imap_port, imap_security, imap_username,
    smtp_host, smtp_port, smtp_security, smtp_username };
}
function MailForm({ account }: { account: Account | null }) {
  const [draft, setDraft] = useState(() => editable(account));
  const [saved, setSaved] = useState(false);
  const incoming = useRef<HTMLInputElement>(null), outgoing = useRef<HTMLInputElement>(null);
  const save = useCommand({
    run: () => saveAccount({ ...draft, imap_password: incoming.current?.value || undefined, smtp_password: outgoing.current?.value || undefined }),
    invalidates: [accountPath], onSuccess: () => {
      if (incoming.current) incoming.current.value = "";
      if (outgoing.current) outgoing.current.value = "";
      setSaved(true);
    },
  });
  const check = useCommand({ run: probe });
  const busy = save.isPending || check.isPending;
  const changed = JSON.stringify(draft) !== JSON.stringify(editable(account));
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => setDraft(previous => ({ ...previous, [key]: value }));
  return <Form onSubmit={() => save.mutate(undefined)} onChangeCapture={() => { setSaved(false); check.reset(); }}>
    <fieldset disabled={busy} className="stack">
      <legend>{t("mailSettings.account")}</legend>
      <Field label={t("mailSettings.name")} required>{p => <TextInput {...p} value={draft.display_name} onChange={e => set("display_name", e.target.value)} />}</Field>
      <Field label={t("mailSettings.email")} required>{p => <TextInput {...p} type="email" value={draft.email_address} onChange={e => set("email_address", e.target.value)} />}</Field>
      <Field label={t("mailSettings.sender")} required={false}>{p => <TextInput {...p} value={draft.from_name ?? ""} onChange={e => set("from_name", e.target.value)} />}</Field>
    </fieldset>
    {(["imap", "smtp"] as const).map(protocol => {
      const host = `${protocol}_host` as const, port = `${protocol}_port` as const, mode = `${protocol}_security` as const, user = `${protocol}_username` as const;
      const needsPassword = !account || !account[`has_${protocol}_password`] || draft[host] !== account[host] || draft[port] !== account[port] || draft[mode] !== account[mode] || draft[user] !== account[user];
      return <fieldset className="stack" disabled={busy} key={protocol}>
        <legend>{t(protocol === "imap" ? "mailSettings.incoming" : "mailSettings.outgoing")}</legend>
        <Field label={t("mailSettings.host")} required>{p => <TextInput {...p} value={draft[host]} onChange={e => set(host,e.target.value)} />}</Field>
        <Field label={t("mailSettings.port")} required>{p => <NumberField {...p} variant="integer" useGrouping={false} min={1} max={65535} step={1} value={draft[port] || ""} onChange={(_, n) => set(port, n ?? 0)} />}</Field>
        <Field label={t("mailSettings.security")} required>{p => <SelectInput {...p} value={draft[mode]} onChange={e => set(mode,e.target.value === "START_TLS" ? "START_TLS" : "SSL_TLS")}>
          <option value="SSL_TLS">{t("mailSettings.tls")}</option><option value="START_TLS">{t("mailSettings.starttls")}</option>
        </SelectInput>}</Field>
        <Field label={t("mailSettings.user")} required>{p => <TextInput {...p} autoComplete="off" value={draft[user]} onChange={e => set(user,e.target.value)} />}</Field>
        <Field label={t("mailSettings.password")} required={needsPassword} hint={needsPassword ? undefined : t("mailSettings.keep")}>{p => <TextInput {...p} ref={protocol === "imap" ? incoming : outgoing} type="password" autoComplete="new-password" />}</Field>
      </fieldset>;
    })}
    <CommandError error={save.error ?? check.error} />
    {saved && <p role="status">{t("mailSettings.saved")}</p>}
    {check.data && <p role="status">{t(check.data.ok ? "mailSettings.connected" : "mailSettings.failed")}{!check.data.ok && check.data.error_code && ` (${check.data.error_code})`}</p>}
    <Toolbar>
      <Button type="submit" variant="primary" disabled={busy}>{t("mailSettings.save")}</Button>
      <Button disabled={!account || changed || busy} onClick={() => check.mutate(undefined)}>{t("mailSettings.test")}</Button>
    </Toolbar>
  </Form>;
}
export function MailSettings() {
  const q = useQuery(accountQuery);
  return <SettingsPattern q={q} head={{ title: t("mailSettings.title"), titleId: "mail-settings" }}
    panel={q.data && <MailForm account={q.data.account} />} />;
}
