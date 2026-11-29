// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { Worklist } from "../../../ui/patterns/worklist";
import { Pager } from "../../../ui/pager";
import { Receipt } from "../../../ui/receipt/receipt";
import { inquiryPath, inquiryQuery, updateInquiry, type Inquiry } from "../api";
import { Choice } from "./choice";
import { states } from "../domain/choices";

export function SalesInquiries() {
  const [offset, page] = useState(0);
  const [status, filter] = useState<Inquiry["status"] | "">("");
  const [selected, select] = useState<string>();
  const [message, receipt] = useState("");
  const query = useQuery(inquiryQuery(offset, status || undefined));
  const rows = query.data?.items ?? [];
  const row = rows.find((r) => r.id === selected);
  const command = useCommand({
    run: (next: { id: string; status: Inquiry["status"] }, key: string) =>
      updateInquiry(next.id, next.status, key),
    invalidates: [inquiryPath],
    awaitFirstRead: true,
    onSuccess: (_, input) => {
      receipt(t("sales.triaged", { status: t(`sales.code.${input.status}`) }));
      if (status && status !== input.status) select(undefined);
    },
  });
  const title = t("sales.inquiries");
  const changePage = (n: number) => {
    page(n);
    select(undefined);
  };
  return (
    <Worklist
      q={query}
      head={{ title }}
      filters={
        <Choice
          all
          label="sales.field.status"
          values={states}
          value={status}
          change={(v) => {
            filter(v);
            changePage(0);
          }}
        />
      }
      list={
        <LongTable
          label={title}
          rows={rows}
          rowId={(r) => r.id}
          total={rows.length}
          hasMore={false}
          onLoadMore={() => {}}
          activeRowId={selected}
          onRowAction={select}
          empty={<EmptyState title={t("sales.emptyInquiries")} reason={null} />}
          columns={[
            { id: "name", header: t("sales.customer"), rowHeader: true, card: "title", cell: (r) => r.name },
            { id: "topic", header: t("sales.topic"), card: "fact", cell: (r) => t(`sales.code.${r.topic}`) },
            {
              id: "status",
              header: t("sales.field.status"),
              card: "status",
              cell: (r) => t(`sales.code.${r.status}`),
            },
            {
              id: "created",
              header: t("sales.received"),
              card: "fact",
              cell: (r) => fmtDateTime(r.created_at),
            },
          ]}
        />
      }
      record={
        row && {
          id: row.id,
          label: title,
          title: row.name,
          onClose: () => select(undefined),
          children: (
            <>
              <KeyValue
                items={[
                  { key: "status", label: t("sales.field.status"), value: t(`sales.code.${row.status}`) },
                  { key: "topic", label: t("sales.topic"), value: t(`sales.code.${row.topic}`) },
                  { key: "phone", label: t("sales.phone"), value: row.phone },
                  { key: "location", label: t("sales.field.location"), value: row.location ?? "—" },
                  { key: "message", label: t("sales.message"), value: row.message ?? "—" },
                  { key: "listing", label: t("sales.listing"), value: row.listing_id ?? "—" },
                  { key: "updated", label: t("sales.updated"), value: fmtDateTime(row.updated_at) },
                ]}
              />
              <Toolbar>
                {states
                  .filter((v) => v !== row.status)
                  .map((v) => (
                    <Button
                      key={v}
                      disabled={command.isPending}
                      onClick={() => command.mutate({ id: row.id, status: v })}
                    >
                      {t(`sales.triage.${v}`)}
                    </Button>
                  ))}
              </Toolbar>
              <CommandError error={command.error} />
            </>
          ),
        }
      }
      notes={message && <Receipt state="recorded" message={message} />}
      foot={query.data && <Pager offset={offset} total={query.data.total} limit={25} onPage={changePage} />}
    />
  );
}
