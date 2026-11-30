// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { authzQuery } from "../../../reference/authz/api";
import { useServedCapability } from "../../../reference/authz/ui/use-documents-served";
import { Button, Check } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { LongTable } from "../../../ui/long-table/long-table";
import { Worklist } from "../../../ui/patterns/worklist";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Receipt } from "../../../ui/receipt/receipt";
import { routing, queue, ticketQuery, transitions, type Ticket, type TicketDetail } from "../api";
import { TicketRevisions } from "./revisions";
import { DeskAction, type Action } from "./action";

export function SupportDesk() {
  const auth = useQuery(authzQuery);
  const manage = auth.data?.capabilities.find((c) => c.feature === "served_support_desk");
  const canReviewRetention = useServedCapability("lifecycle_manage");
  const comment = useServedCapability("served_support_comment");
  const [untriaged, include] = useState(false),
    [status, filter] = useState<Ticket["status"]>();
  const [pages, setPages] = useState<string[]>([]),
    [selected, select] = useState<string>();
  const list = useQuery(queue(pages.at(-1), !!manage?.org_wide && untriaged, status));
  const detail = useQuery({ ...ticketQuery(selected ?? ""), enabled: !!selected });
  const row = selected && detail.isSuccess && !detail.isPlaceholderData ? detail.data : undefined;
  const [intent, setIntent] = useState<{ kind: Action; detail?: TicketDetail; generation: number }>();
  const [receipt, received] = useState("");
  const captured = (kind: Action) => setIntent({ kind, detail: kind === "create" ? undefined : row, generation: 0 });
  const changeFilter = () => {
    setPages([]);
    select(undefined);
    received("");
  };
  const ticket = row?.ticket;
  const rows = list.data?.items ?? [];
  const branch = ticket && routing(ticket).branch_id;
  const canComment =
    !!ticket &&
    comment &&
    auth.data?.capabilities.some(
      (c) =>
        c.feature === "served_support_comment" &&
        (c.org_wide ||
          (branch != null && (c.branch_scope.kind === "all" || c.branch_scope.branches?.includes(branch)))),
    );
  const actions: Action[] = ticket && !row?.content_disposed
    ? [
        "assign",
        ...(ticket.status !== "CLOSED" ? ["link" as const, "transition" as const] : []),
        ...(ticket.status === "RESOLVED" ? ["acceptance" as const] : []),
        ...(canComment ? ["comment" as const] : []),
      ]
    : [];
  return (
    <Worklist
      q={list}
      head={{
        title: t("desk.title"),
        titleId: "support-desk",
        actions: (
          <Button variant="primary" onClick={() => captured("create")}>
            {t("desk.action.create")}
          </Button>
        ),
      }}
      filters={
        <>
          <Field label={t("desk.status")} required={false}>
            {(p) => (
              <SelectInput
                {...p}
                value={status ?? ""}
                onChange={(e) => {
                  filter((Object.keys(transitions) as Ticket["status"][]).find((v) => v === e.target.value));
                  changeFilter();
                }}
              >
                <option value="">{t("desk.allStatus")}</option>
                {(Object.keys(transitions) as Ticket["status"][]).map((v) => (
                  <option key={v} value={v}>
                    {t(`desk.status.${v}`)}
                  </option>
                ))}
              </SelectInput>
            )}
          </Field>
          {manage?.org_wide && (
            <Check
              checked={untriaged}
              onChange={(v) => {
                include(v);
                changeFilter();
              }}
            >
              {t("desk.includeUntriaged")}
            </Check>
          )}
        </>
      }
      list={
        <LongTable
          label={t("desk.title")}
          rows={rows}
          rowId={(r) => r.id}
          total={list.data?.total ?? 0}
          hasMore={false}
          onLoadMore={() => {}}
          activeRowId={selected}
          onRowAction={select}
          empty={<EmptyState title={t("desk.empty")} reason={null} />}
          columns={[
            { id: "title", header: t("desk.subject"), rowHeader: true, card: "title", cell: (r) => r.title },
            {
              id: "priority",
              header: t("desk.priority"),
              card: "fact",
              cell: (r) => t(`desk.priority.${r.priority}`),
            },
            { id: "status", header: t("desk.status"), card: "status", cell: (r) => t(`desk.status.${r.status}`) },
            {
              id: "assignee",
              header: t("desk.option.assignee"),
              card: "fact",
              cell: (r) => r.assignee_name ?? t("desk.unassigned"),
            },
            {
              id: "due",
              header: t("desk.due"),
              card: "fact",
              cell: (r) => (r.due_at ? fmtDateTime(r.due_at) : t("desk.unset")),
            },
          ]}
        />
      }
      record={
        selected && {
          id: selected,
          title: ticket?.title ?? t("desk.ticket"),
          label: t("desk.details"),
          onClose: () => select(undefined),
          children: (
            <>
              <CommandError read error={detail.error} />
              {detail.isError && <Button onClick={() => void detail.refetch()}>{t("common.retry")}</Button>}
              {detail.isLoading && <p role="status">{t("common.loading")}</p>}
              {row && ticket && (
                <>
                  <KeyValue
                    items={[
                      { key: "body", label: t("desk.body"), value: row.body ?? t("desk.unset") },
                      {
                        key: "branch",
                        label: t("desk.option.branch"),
                        value: row.branch_name ?? t("desk.notTriaged"),
                      },
                      { key: "category", label: t("desk.category"), value: t(`desk.category.${ticket.category}`) },
                      { key: "origin", label: t("desk.origin"), value: t(`desk.origin.${ticket.origin}`) },
                      ...(ticket.requester_name
                        ? [{ key: "requester", label: t("desk.name"), value: ticket.requester_name }]
                        : []),
                      ...(row.requester_contact
                        ? [{ key: "contact", label: t("desk.contact"), value: row.requester_contact }]
                        : []),
                      ...(ticket.site_name
                        ? [{ key: "site", label: t("desk.option.site"), value: ticket.site_name }]
                        : []),
                      ...(row.work_order_no
                        ? [{ key: "order", label: t("desk.option.work_order"), value: row.work_order_no }]
                        : []),
                    ]}
                  />
                  {actions.map((kind) => (
                    <Button key={kind} onClick={() => captured(kind)}>
                      {t(`desk.action.${kind}`)}
                    </Button>
                  ))}
                  {canReviewRetention && <Link to="/audit/lifecycles/$objectType/$objectId" params={{objectType:"support_ticket",objectId:row.ticket.id}}>{t("desk.retention")}</Link>}
                  <TicketRevisions
                    key={ticket.id}
                    detail={row}
                    receipt={received}
                    reload={async () => {
                      await detail.refetch({ throwOnError: true });
                    }}
                  />
                  <h3>{t("desk.acceptances")}</h3>
                  <KeyValue
                    empty={t("desk.noAcceptances")}
                    items={(row.acceptances ?? []).map((a) => ({
                      key: a.id,
                      label: t(`desk.outcome.${a.kind}`),
                      value: [a.accepted_by, t(`desk.channel.${a.channel}`), fmtDateTime(a.occurred_at), a.note]
                        .filter(Boolean)
                        .join(" · "),
                    }))}
                  />
                </>
              )}
            </>
          ),
        }
      }
      foot={
        <>
          {receipt && <Receipt state="applied" message={receipt} onDismiss={() => received("")} />}
          {pages.length > 0 && (
            <Button
              onClick={() => {
                setPages(pages.slice(0, -1));
                select(undefined);
              }}
            >
              {t("common.page.prev")}
            </Button>
          )}
          {list.data?.next_cursor && (
            <Button
              onClick={() => {
                setPages([...pages, list.data!.next_cursor!]);
                select(undefined);
              }}
            >
              {t("common.page.next")}
            </Button>
          )}
        </>
      }
      overlays={
        intent && (intent.kind === "create" || (row && row.ticket.id === intent.detail?.ticket.id)) && (
          <DeskAction
            key={intent.kind + intent.generation}
            kind={intent.kind}
            detail={intent.detail}
            onClose={() => setIntent(undefined)}
            reload={async () => {
              const fresh = (await detail.refetch({ throwOnError: true })).data;
              setIntent(undefined);
              if (fresh) select(fresh.ticket.id);
            }}
            onSaved={(id) => {
              setIntent(undefined);
              if (intent.kind === "create") {
                changeFilter();
                filter(undefined);
              }
              if (id) select(id);
              received(t(`desk.applied.${intent.kind}`));
            }}
          />
        )
      }
    />
  );
}
