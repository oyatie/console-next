// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef, useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { KeyRound, Smartphone, Trash2 } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { focusSoon } from "../../../lib/react/announce";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { passkeyExists } from "../../../lib/refusal";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { Field, TextInput } from "../../../ui/field/field";
import { Receipt } from "../../../ui/receipt/receipt";
import { Table } from "../../../ui/table";
import { addPasskey, passkeyLabelPolicyQuery, removePasskey, renamePasskey, startFurtherPhone } from "../api";
import { passkeyRows, type PasskeyRow } from "../domain/passkeys";
import s from "./account.module.css";
import { FurtherPhone } from "./further-phone";

const ADD = "acct-passkey-add";
const RECEIPT = "acct-passkey-receipt";
type NamedPasskey = PasskeyRow & { name: string };
const named = (d: components["schemas"]["PasskeySummary"][]): NamedPasskey[] =>
  passkeyRows(d).map((p, index) => ({ ...p, name: p.label ?? t("account.passkey.name", { n: index + 1 }) }));

/** Shared passkey table + dialogs + add button controller for both baseline Card and Console PhoneHubSection. */
export function usePasskeysContent({
  ops,
  passkeys,
  compact = false,
}: {
  ops: boolean | undefined;
  passkeys: UseQueryResult<components["schemas"]["PasskeySummary"][]>;
  compact?: boolean;
}) {
  const [removing, setRemoving] = useState<NamedPasskey | null>(null);
  const [naming, setNaming] = useState<"add" | NamedPasskey | null>(null);
  const [label, setLabel] = useState("");
  const editing = naming && naming !== "add" ? naming : null;
  const policy = useQuery({ ...passkeyLabelPolicyQuery, enabled: naming !== null });
  const max = policy.data?.label_max_length;
  const invalidLabel = max !== undefined && (Array.from(label.trim()).length > max || /\p{Cc}/u.test(label));
  // The server's record of the last command; focus moves to it, since the row or button used may be gone.
  const [receipt, setReceipt] = useState<string | null>(null);
  const recorded = (message: string) => {
    setReceipt(message);
    focusSoon(RECEIPT);
  };
  const add = useCommand({
    run: (input: { before: number; label: string }) => addPasskey(input.before, input.label),
    invalidates: ["/api/v1/auth/passkeys"],
    onSuccess: () => { setNaming(null); recorded(t("account.passkey.added")); },
  });
  const rename = useCommand({
    run: (input: { id: string; label: string }) => renamePasskey(input.id, input.label),
    invalidates: ["/api/v1/auth/passkeys"],
    settle: true,
    onSuccess: () => { setNaming(null); recorded(t("account.passkey.renamed")); },
  });
  const remove = useCommand({
    run: (p: NamedPasskey) => removePasskey(p.id),
    invalidates: ["/api/v1/auth/passkeys"],
    onSuccess: (_, p) => {
      setRemoving(null);
      recorded(t("account.passkey.removed", { name: p.name }));
    },
  });
  const [code, setCode] = useState<components["schemas"]["EnrollHandoffResponse"] | null>(null);
  const further = useCommand({ run: startFurtherPhone, onSuccess: setCode, forget: true });
  const phoneAdded = (id: string) => {
    setCode(null);
    const phone = named(passkeys.data ?? []).find(p => p.id === id);
    recorded(phone ? t("accounts.phone.added", { name: phone.name, at: fmtDateTime(phone.created_at) }) : t("account.passkey.added"));
  };
  const close = () => {
    setRemoving(null);
    remove.reset();
  };
  const dismissRef = useRef<HTMLButtonElement>(null);
  const closeNaming = () => {
    if (add.isSending || rename.isSending) return;
    setNaming(null);
    add.reset();
    rename.reset();
  };
  const activeCommand = editing ? rename : add;
  const activeSending = editing ? rename.isSending : add.isSending;
  const activeUnknown = activeCommand.isPending && !activeSending;

  useLayoutEffect(() => {
    if (naming === null || activeSending || (!activeUnknown && !activeCommand.error)) return;
    const focusInside = () => {
      const target = dismissRef.current;
      const dialog = target?.closest('[role="dialog"]');
      const active = document.activeElement;
      const disabledActive = active instanceof HTMLButtonElement && active.disabled;
      if (target && !target.disabled && (!dialog || !dialog.contains(active) || disabledActive)) {
        target.focus();
      }
    };
    focusInside();
    const raf = requestAnimationFrame(focusInside);
    return () => cancelAnimationFrame(raf);
  }, [naming, activeSending, activeUnknown, activeCommand.error]);

  const furtherButton = (
    <Button className={s.actionBtn} disabled={further.isPending || !passkeys.data?.length} onClick={() => { setReceipt(null); closeNaming(); further.mutate(undefined); }}>
      <Smartphone size={16} aria-hidden /> {t("accounts.phone.add")}
    </Button>
  );
  const addButton = (
    <Button
      id={ADD}
      variant="primary"
      className={s.actionBtn}
      disabled={add.isPending || !passkeys.data}
      onClick={() => {
        setReceipt(null);
        add.reset();
        rename.reset();
        setLabel("");
        setNaming("add");
      }}
    >
      <KeyRound size={16} aria-hidden /> {t("account.passkey.add")}
    </Button>
  );

  const showTopNote = (passkeys.data?.length === 1 && ops !== undefined) || Boolean(receipt) || Boolean(further.error);

  const body = (
    <>
      {showTopNote && (
        <div className={s.pad}>
          {passkeys.data?.length === 1 && ops !== undefined && <p>{t(ops ? "account.second.whyOps" : "account.second.why")}</p>}
          {receipt && (
            <div id={RECEIPT} tabIndex={-1}>
              <Receipt state="recorded" message={receipt} />
            </div>
          )}
          <PasskeyError error={further.error} />
        </div>
      )}
      <QueryState
        q={passkeys}
        empty={(d) => (d.length ? null : <EmptyState title={t("account.passkey.none.title")} reason={t("account.passkey.none.reason")} />)}
      >
        {(d) => {
          const rows = named(d);
          const only = rows.length === 1;
          return (
            <Table
              label={t("account.passkeys")}
              rows={rows}
              rowId={(p) => p.id}
              mobileLayout={compact ? "compact" : undefined}
              columns={[
                { header: t("account.passkey.col.name"), card: compact ? "fact" : undefined, cell: (p) => <span className="row">{p.name}{p.recent && <Chip tone="info">{t("account.passkey.recent")}</Chip>}</span> },
                { header: t("account.passkey.col.created"), fit: true, wide: true, card: compact ? "omit" : undefined, cell: (p) => <time className={`num ${s.nowrap}`} dateTime={p.created_at}>{fmtDateTime(p.created_at)}</time> },
                { header: t("account.passkey.col.lastUsed"), fit: true, card: compact ? "title" : undefined, cell: (p) => <span className={`num ${s.nowrap}`}>{p.last_used_at ? fmtDateTime(p.last_used_at) : t("account.passkey.neverUsed")}</span> },
                {
                  header: t("account.passkey.col.actions"),
                  fit: true,
                  card: compact ? "action" : undefined,
                  cell: (p) => <span className="row">
                    <Button className={s.actionBtn} aria-label={t("account.passkey.renameOne", { name: p.name })} onClick={() => { setReceipt(null); rename.reset(); add.reset(); setLabel(p.name); setNaming(p); }}>{t("account.passkey.rename")}</Button>
                    {!only && <Button className={s.actionBtn} aria-label={t("account.passkey.removeOne", { name: p.name })} onClick={() => (setReceipt(null), setRemoving(p))}>
                      <Trash2 size={16} aria-hidden /> {t("account.passkey.remove")}
                    </Button>}
                  </span>,
                },
              ]}
            />
          );
        }}
      </QueryState>

      <Dialog open={naming !== null} title={editing ? t("account.passkey.renameOne", { name: editing.name }) : t("account.passkey.add")} onClose={closeNaming} read>
        <QueryState q={policy}>
          {() => <Field label={t("account.passkey.label")} required={!!editing} hint={max === undefined ? undefined : t("account.passkey.labelHint", { max })} error={invalidLabel ? t("account.passkey.labelInvalid") : undefined}>
            {(c) => <TextInput {...c} maxLength={max} value={label} placeholder={editing ? undefined : t("account.passkey.name", { n: (passkeys.data?.length ?? 0) + 1 })} onChange={(e) => setLabel(e.target.value)} />}
          </Field>}
        </QueryState>
        <ActionBar notice={<PasskeyError error={editing ? rename.error : add.error} />} actions={<>
          {passkeyExists(add.error) && furtherButton}
          <Button ref={dismissRef} disabled={activeSending} onClick={closeNaming}>{t("composer.dismiss")}</Button>
          <Button variant="primary" pending={activeSending} disabled={activeUnknown || policy.isError || max === undefined || invalidLabel || (!!editing && !label.trim())} onClick={() => {
            if (policy.isError || max === undefined || invalidLabel) return;
            if (editing) rename.mutate({ id: editing.id, label: label.trim() });
            else add.mutate({ before: passkeys.data!.length, label: label.trim() || t("account.passkey.name", { n: passkeys.data!.length + 1 }) });
          }}>{t(editing ? "account.passkey.renameCommit" : "account.passkey.addCommit")}</Button>
        </>} />
      </Dialog>

      {code && <FurtherPhone code={code} onClose={() => setCode(null)} onAdded={phoneAdded} />}
      <Dialog open={removing !== null} title={removing ? t("account.passkey.removeOne", { name: removing.name }) : ""} onClose={close}>
        {removing && (
          <>
            <span className="muted">{t("account.passkey.removeConsequence")} {removing.recent && t("account.passkey.removeRecent")}</span>
            <ActionBar
              notice={<PasskeyError error={remove.error} />}
              actions={
                <>
                  <Button onClick={close}>{t("composer.dismiss")}</Button>
                  <Button variant="danger" disabled={remove.isPending} onClick={() => remove.mutate(removing)}>
                    <KeyRound size={16} aria-hidden /> {t("account.passkey.removeCommit", { name: removing.name })}
                  </Button>
                </>
              }
            />
          </>
        )}
      </Dialog>
    </>
  );

  return { addButton, furtherButton, body };
}
