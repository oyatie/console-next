// SPDX-License-Identifier: LicenseRef-Proprietary
import { routing } from "../api";
import { useState } from "react";
import { t } from "@console/i18n";
import { readsAreStale, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, Check } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { blank, send, tickets, transitions, type Choice, type DeskCommand, type TicketDetail } from "../api";
import { DeskSelect, OptionField, RequestFields } from "./fields";

export type Action = Exclude<DeskCommand["kind"], "intake">;
const modes = {
  create: "save",
  assign: "assign",
  transition: "change",
  comment: "record",
  link: "change",
  acceptance: "record",
} as const;
const channels = ["IN_PERSON", "PHONE", "EMAIL", "MESSENGER"] as const;
const outcomes = ["CUSTOMER_ACCEPTED", "CUSTOMER_DECLINED"] as const;

export function DeskAction({
  kind,
  detail,
  onClose,
  onSaved,
  reload,
}: {
  kind: Action;
  detail?: TicketDetail;
  onClose: () => void;
  onSaved: (id: string | null) => void;
  reload: () => Promise<void>;
}) {
  const ticket = detail?.ticket;
  const pinned = ticket && routing(ticket).branch_id;
  const [branch, setBranch] = useState<Choice | null>(null);
  const [assignee, setAssignee] = useState<Choice | null>(null);
  const [site, setSite] = useState<Choice | null>(() =>
    ticket?.site_id && pinned && ticket.site_name
      ? { id: ticket.site_id, branch_id: pinned, label: ticket.site_name }
      : null,
  );
  const [order, setOrder] = useState<Choice | null>(() =>
    ticket?.work_order_id && pinned && detail?.work_order_no
      ? { id: ticket.work_order_id, branch_id: pinned, label: detail.work_order_no }
      : null,
  );
  const [siteCleared, clearSite] = useState(false),
    [orderCleared, clearOrder] = useState(false);
  const [draft, setDraft] = useState(blank);
  const [text, setText] = useState(""),
    [person, setPerson] = useState(""),
    [internal, setInternal] = useState(false);
  const [status, setStatus] = useState<TicketDetail["ticket"]["status"]>();
  const [channel, setChannel] = useState<(typeof channels)[number]>();
  const [outcome, setOutcome] = useState<(typeof outcomes)[number]>();
  const [failure, setFailure] = useState<unknown>();
  const save = useCommand({
    run: send,
    invalidates: [tickets, "/api/v1/support/tickets/{id}"],
    settle: true,
    onSuccess: onSaved,
  });
  const stale = !save.isChecking && readsAreStale(save.error);
  const busy = save.isPending || stale;
  const selectedBranch = pinned ?? branch?.id;
  const next = ticket ? transitions[ticket.status] : [];
  let command: DeskCommand | undefined;
  if (kind === "create" && branch && draft.title.trim() && draft.body.trim())
    command = {
      kind,
      body: {
        branch_id: branch.id,
        title: draft.title.trim(),
        body: draft.body.trim(),
        priority: draft.priority,
        category: draft.category,
      },
    };
  else if (ticket) {
    const id = ticket.id;
    if (kind === "assign" && selectedBranch && assignee && assignee.id !== routing(ticket).assignee_user_id)
      command = { kind, id, body: { assignee_user_id: assignee.id, branch_id: selectedBranch } };
    if (kind === "transition" && status && next.includes(status))
      command = { kind, id, body: { to_status: status } };
    if (kind === "comment" && text.trim())
      command = { kind, id, body: { body: text.trim(), is_internal_note: internal } };
    if (kind === "link") {
      const siteId = site?.id ?? (siteCleared ? null : ticket.site_id);
      const orderId = order?.id ?? (orderCleared ? null : ticket.work_order_id);
      if (siteId !== ticket.site_id || orderId !== ticket.work_order_id)
        command = { kind, id, body: { site_id: siteId, work_order_id: orderId } };
    }
    if (
      kind === "acceptance" &&
      ticket.status === "RESOLVED" &&
      channel &&
      outcome &&
      person.trim() &&
      (outcome === "CUSTOMER_ACCEPTED" || text.trim())
    )
      command = {
        kind,
        id,
        body: { kind: outcome, channel, accepted_by: person.trim(), note: text.trim() || null },
      };
  }
  const chooseBranch = (choice: Choice | null) => {
    setBranch(choice);
    setAssignee(null);
    setSite(null);
    setOrder(null);
  };
  return (
    <Composer
      open
      title={t(`desk.action.${kind}`)}
      subtitle={ticket?.title}
      action={{ kind: "deskTicket", mode: modes[kind] }}
      dirty={
        !!command || !!text || !!person || !!draft.body || !!draft.title || !!branch || !!channel || !!outcome
      }
      incomplete={!command || stale}
      error={save.error}
      pending={save.isPending && !save.isChecking}
      locked={save.isPending}
      notice={
        <>
          <CommandError error={save.error} />
          {stale && (
            <>
              <CommandError read error={failure} />
              <Button
                onClick={async () => {
                  try {
                    await reload();
                  } catch (error) {
                    setFailure(error);
                  }
                }}
              >
                {t("desk.reload")}
              </Button>
            </>
          )}
        </>
      }
      onClose={onClose}
      onSubmit={() => {
        if (!command || busy) return false;
        save.mutate(command);
      }}
    >
      {(kind === "create" || (!pinned && (kind === "assign" || kind === "link"))) && (
        <OptionField kind="branch" chosen={branch} select={chooseBranch} busy={busy} />
      )}
      {kind === "create" && <RequestFields value={draft} set={setDraft} contact={false} busy={busy} />}
      {kind === "assign" && (
        <OptionField
          key={selectedBranch ?? ""}
          kind="assignee"
          branch={selectedBranch}
          chosen={assignee}
          select={setAssignee}
          busy={busy}
        />
      )}
      {kind === "link" && (
        <>
          <OptionField
            key={selectedBranch ?? ""}
            kind="site"
            branch={selectedBranch}
            chosen={site}
            select={(choice) => {
              setSite(choice);
              if (choice) {
                clearSite(false);
                if (choice.id !== site?.id) {
                  setOrder(null);
                  clearOrder(true);
                }
              }
            }}
            busy={busy}
          />
          {site && (
            <Button
              disabled={busy}
              onClick={() => {
                setSite(null);
                setOrder(null);
                clearSite(true);
                clearOrder(true);
              }}
            >
              {t("desk.clearSite")}
            </Button>
          )}
          <OptionField
            key={site?.id ?? ""}
            kind="work_order"
            branch={selectedBranch}
            site={site?.id}
            chosen={order}
            select={setOrder}
            busy={busy}
          />
          {order && (
            <Button
              disabled={busy}
              onClick={() => {
                setOrder(null);
                clearOrder(true);
              }}
            >
              {t("desk.clearOrder")}
            </Button>
          )}
        </>
      )}
      {kind === "transition" && (
        <DeskSelect
          label={t("desk.newStatus")}
          options={next}
          value={status}
          disabled={busy}
          select={setStatus}
          name={(v) => t(`desk.status.${v}`)}
        />
      )}
      {kind === "acceptance" && (
        <>
          <DeskSelect
            label={t("desk.outcome")}
            options={outcomes}
            value={outcome}
            disabled={busy}
            select={setOutcome}
            name={(v) => t(`desk.outcome.${v}`)}
          />
          <DeskSelect
            label={t("desk.channel")}
            options={channels}
            value={channel}
            disabled={busy}
            select={setChannel}
            name={(v) => t(`desk.channel.${v}`)}
          />
          <Field required label={t("desk.acceptedBy")}>
            {(p) => (
              <TextInput
                {...p}
                maxLength={200}
                disabled={busy}
                value={person}
                onChange={(e) => setPerson(e.target.value)}
              />
            )}
          </Field>
        </>
      )}
      {(kind === "comment" || kind === "acceptance") && (
        <Field
          required={kind === "comment" || outcome === "CUSTOMER_DECLINED"}
          label={t(kind === "comment" ? "desk.commentBody" : "desk.note")}
        >
          {(p) => (
            <TextArea
              {...p}
              disabled={busy}
              maxLength={kind === "acceptance" ? 2000 : 8000}
              value={text}
              onChange={(e) => setText(e.target.value)}
            />
          )}
        </Field>
      )}
      {kind === "comment" && (
        <fieldset disabled={busy}>
          <Check checked={internal} onChange={setInternal}>
            {t("desk.internalNote")}
          </Check>
        </fieldset>
      )}
    </Composer>
  );
}
