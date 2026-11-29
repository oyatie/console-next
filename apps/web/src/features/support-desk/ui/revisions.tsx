// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { readsAreStale, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { Pager } from "../../../ui/pager";
import { KeyValue } from "../../../ui/key-value/key-value";
import { categories, priorities, tickets, type TicketDetail } from "../api";
import { historyPath, historyQuery, saveRevision, type Revision } from "../api/revisions";
import { DeskSelect } from "./fields";

type Comment = TicketDetail["comments"][number];
type Target =
  { kind: "classify"; detail: TicketDetail } | { kind: "correct"; detail: TicketDetail; comment: Comment };

function RevisionSheet({
  target,
  onClose,
  onSaved,
  reload,
}: {
  target: Target;
  onClose: () => void;
  onSaved: () => void;
  reload: () => Promise<void>;
}) {
  const { ticket } = target.detail;
  const [category, setCategory] = useState(ticket.category),
    [priority, setPriority] = useState(ticket.priority);
  const [reason, setReason] = useState(""),
    [body, setBody] = useState(target.kind === "correct" ? target.comment.body : "");
  const [readError, setReadError] = useState<unknown>();
  const save = useCommand({
    run: saveRevision,
    invalidates: [tickets, "/api/v1/support/tickets/{id}", historyPath],
    settle: true,
    onSuccess: onSaved,
  });
  const stale = !save.isChecking && readsAreStale(save.error);
  const busy = save.isPending || stale;
  let command: Revision | undefined;
  if (reason.trim()) {
    if (target.kind === "classify" && (ticket.category !== category || ticket.priority !== priority))
      command = {
        kind: "classify",
        id: ticket.id,
        body: { expected_updated_at: ticket.updated_at, category, priority, reason: reason.trim() },
      };
    if (
      target.kind === "correct" &&
      body.trim() &&
      body.trim() !== target.comment.body &&
      target.comment.can_correct &&
      target.comment.revision != null
    )
      command = {
        kind: "correct",
        id: ticket.id,
        comment_id: target.comment.id,
        body: { expected_revision: target.comment.revision, body: body.trim(), reason: reason.trim() },
      };
  }
  async function refreshStaleRevision() {
    try {
      await reload();
      onClose();
    } catch (error) {
      setReadError(error);
    }
  }
  return (
    <Composer
      open
      action={{ kind: "deskTicket", mode: "change" }}
      title={t(target.kind === "correct" ? "desk.revise.comment" : "desk.revise.class")}
      subtitle={ticket.title}
      dirty={
        !!reason ||
        !!command ||
        priority !== ticket.priority ||
        category !== ticket.category ||
        (target.kind === "correct" && body !== target.comment.body)
      }
      incomplete={!command || stale}
      error={save.error}
      locked={save.isPending}
      pending={save.isPending && !save.isChecking}
      notice={
        <>
          <CommandError error={save.error} />
          {stale && (
            <>
              <CommandError read error={readError} />
              <Button onClick={refreshStaleRevision}>
                {t("desk.reload")}
              </Button>
            </>
          )}
        </>
      }
      onSubmit={() => {
        if (!command || busy) return false;
        save.mutate(command);
      }}
      onClose={onClose}
    >
      {target.kind === "classify" ? (
        <>
          <DeskSelect
            label={t("desk.category")}
            options={categories}
            value={category}
            disabled={busy}
            select={(v) => v && setCategory(v)}
            name={(v) => t(`desk.category.${v}`)}
          />
          <DeskSelect
            label={t("desk.priority")}
            options={priorities}
            value={priority}
            disabled={busy}
            select={(v) => v && setPriority(v)}
            name={(v) => t(`desk.priority.${v}`)}
          />
        </>
      ) : (
        <Field label={t("desk.revise.text")} required>
          {(p) => (
            <TextArea
              {...p}
              value={body}
              maxLength={8000}
              disabled={busy}
              onChange={(e) => setBody(e.target.value)}
            />
          )}
        </Field>
      )}
      <Field label={t("desk.revise.reason")} required>
        {(p) => (
          <TextArea
            {...p}
            value={reason}
            maxLength={1000}
            disabled={busy}
            onChange={(e) => setReason(e.target.value)}
          />
        )}
      </Field>
    </Composer>
  );
}
export function TicketRevisions({
  detail,
  reload,
  receipt,
}: {
  detail: TicketDetail;
  reload: () => Promise<void>;
  receipt: (text: string) => void;
}) {
  const [target, select] = useState<Target>(),
    [show, setShow] = useState(false),
    [offset, page] = useState(0);
  const { ticket } = detail;
  const q = useQuery({ ...historyQuery(ticket.id, offset), enabled: show });
  return (
    <>
      {ticket.status !== "RESOLVED" && ticket.status !== "CLOSED" && (
        <Button onClick={() => select({ kind: "classify", detail })}>{t("desk.revise.class")}</Button>
      )}
      <h3>{t("desk.comments")}</h3>
      <KeyValue
        empty={t("desk.noComments")}
        items={detail.comments.map((c) => ({
          key: c.id,
          label: (c.author_name ?? t("desk.system")) + " · " + fmtDateTime(c.created_at),
          value: (
            <>
              {c.is_internal_note && <strong>{t("desk.internalNote")} · </strong>}
              {c.body}
              {c.can_correct && (
                <Button onClick={() => select({ kind: "correct", comment: c, detail })}>
                  {t("desk.revise.comment")}
                </Button>
              )}
            </>
          ),
        }))}
      />
      <Button
        aria-expanded={show}
        onClick={() => {
          setShow(!show);
          page(0);
        }}
      >
        {t("desk.revise.history")}
      </Button>
      {show && (
        <section aria-label={t("desk.revise.history")}>
          <CommandError read error={q.error} />
          {q.isError && <Button onClick={() => void q.refetch()}>{t("common.retry")}</Button>}
          {q.isLoading && <p role="status">{t("common.loading")}</p>}
          {q.data && (
            <>
              <KeyValue
                empty={t("desk.revise.empty")}
                items={q.data.items.map((r, i) => ({
                  key: String(offset + i),
                  label:
                    t(r.kind === "classification" ? "desk.revise.class" : "desk.revise.comment") +
                    " · " +
                    fmtDateTime(r.occurred_at),
                  value: (
                    <div>
                      <div>
                        {r.actor_name ?? t("desk.system")} · {r.reason}
                      </div>
                      {r.old_category && r.new_category && (
                        <div>
                          {t("desk.category")} ·{" "}
                          {t("desk.revise.change", {
                            before: t(`desk.category.${r.old_category}`),
                            after: t(`desk.category.${r.new_category}`),
                          })}
                        </div>
                      )}
                      {r.old_priority && r.new_priority && (
                        <div>
                          {t("desk.priority")} ·{" "}
                          {t("desk.revise.change", {
                            before: t(`desk.priority.${r.old_priority}`),
                            after: t(`desk.priority.${r.new_priority}`),
                          })}
                        </div>
                      )}
                      {r.old_due_at !== r.new_due_at && (
                        <div>
                          {t("desk.due")} ·{" "}
                          {t("desk.revise.change", {
                            before: r.old_due_at ? fmtDateTime(r.old_due_at) : t("desk.unset"),
                            after: r.new_due_at ? fmtDateTime(r.new_due_at) : t("desk.unset"),
                          })}
                        </div>
                      )}
                      {r.original_body && (
                        <div>
                          {t("desk.revise.previous")} · {r.original_body}
                        </div>
                      )}
                      {r.corrected_body && (
                        <div>
                          {t("desk.revise.text")} · {r.corrected_body}
                        </div>
                      )}
                    </div>
                  ),
                }))}
              />
              <Pager offset={offset} limit={25} more={q.data.next_offset != null} onPage={page} />
            </>
          )}
        </section>
      )}
      {target && (
        <RevisionSheet
          target={target}
          onClose={() => select(undefined)}
          reload={reload}
          onSaved={() => {
            receipt(t("desk.revise.saved"));
            page(0);
            select(undefined);
          }}
        />
      )}
    </>
  );
}
