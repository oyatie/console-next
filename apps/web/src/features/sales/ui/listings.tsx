// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime, fmtKrw } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Pager } from "../../../ui/pager";
import { Receipt } from "../../../ui/receipt/receipt";
import { Composer } from "../../../ui/composer/composer";
import { archiveListing, listingPath, listingQuery, type Listing } from "../api";
import { numbers, optionalText } from "../domain/listing-input";
import { Choice } from "./choice";
import { conditions, kinds, types } from "../domain/choices";
import { ListingForm } from "./listing-form";

export function SalesListings() {
  const [offset, page] = useState(0);
  const [filters, filter] = useState<Partial<Pick<Listing, "kind" | "condition" | "listing_type">>>({});
  const [selected, select] = useState<string>();
  const [mode, edit] = useState<"create" | "edit" | "archive">();
  const [message, receipt] = useState("");
  const query = useQuery(listingQuery(offset, filters.kind, filters.condition, filters.listing_type));
  const rows = query.data?.items ?? [];
  const row = rows.find((r) => r.id === selected);
  const archive = useCommand({
    run: archiveListing,
    invalidates: [listingPath],
    awaitFirstRead: true,
    onSuccess: () => {
      receipt(t("sales.archived", { name: row?.model_name ?? "" }));
      edit(undefined);
    },
  });
  const changePage = (n: number) => {
    page(n);
    select(undefined);
    edit(undefined);
  };
  const title = t("sales.listings");
  return (
    <ListRecord
      q={query}
      head={{
        title,
        actions: (
          <Button variant="primary" onClick={() => edit("create")}>
            {t("sales.create")}
          </Button>
        ),
      }}
      filters={
        <Toolbar>
          <Choice
            all
            label="sales.field.kind"
            values={kinds}
            value={filters.kind ?? ""}
            change={(v) => {
              filter({ ...filters, kind: v || undefined });
              changePage(0);
            }}
          />
          <Choice
            all
            label="sales.field.condition"
            values={conditions}
            value={filters.condition ?? ""}
            change={(v) => {
              filter({ ...filters, condition: v || undefined });
              changePage(0);
            }}
          />
          <Choice
            all
            label="sales.field.listing_type"
            values={types}
            value={filters.listing_type ?? ""}
            change={(v) => {
              filter({ ...filters, listing_type: v || undefined });
              changePage(0);
            }}
          />
        </Toolbar>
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
          empty={<EmptyState title={t("sales.emptyListings")} reason={null} />}
          columns={[
            {
              id: "model",
              header: t("sales.field.model_name"),
              rowHeader: true,
              card: "title",
              cell: (r) => r.model_name,
            },
            {
              id: "status",
              header: t("sales.field.status"),
              card: "status",
              cell: (r) => t(`sales.code.${r.status}`),
            },
            {
              id: "type",
              header: t("sales.field.listing_type"),
              card: "fact",
              cell: (r) => t(`sales.code.${r.listing_type}`),
            },
            {
              id: "price",
              header: t("sales.field.price_won"),
              card: "fact",
              cell: (r) => (r.price_won == null ? "—" : fmtKrw(String(r.price_won))),
            },
          ]}
        />
      }
      record={
        row && {
          id: row.id,
          label: t("sales.listing"),
          title: row.model_name,
          onClose: () => select(undefined),
          expand: (
            <>
              <Button onClick={() => edit("edit")}>{t("sales.edit")}</Button>
              {row.status !== "WITHDRAWN" && (
                <Button onClick={() => edit("archive")}>{t("sales.archive")}</Button>
              )}
            </>
          ),
          children: (
            <KeyValue
              items={[
                ...(["kind", "condition", "listing_type", "status"] as const).map((k) => ({
                  key: k,
                  label: t(`sales.field.${k}`),
                  value: t(`sales.code.${row[k]}`),
                })),
                ...[...numbers, ...optionalText]
                  .filter((k) => row[k] != null)
                  .map((k) => ({
                    key: k,
                    label: t(`sales.field.${k}`),
                    value: k === "price_won" ? fmtKrw(String(row.price_won)) : String(row[k]),
                  })),
                { key: "updated", label: t("sales.updated"), value: fmtDateTime(row.updated_at) },
              ]}
            />
          ),
        }
      }
      notes={message && <Receipt state="recorded" message={message} />}
      foot={query.data && <Pager offset={offset} total={query.data.total} limit={25} onPage={changePage} />}
      overlays={
        mode === "create" || (mode === "edit" && row) ? (
          <ListingForm
            key={mode === "create" ? "create" : row?.id}
            row={mode === "edit" ? row : undefined}
            close={() => edit(undefined)}
            done={receipt}
          />
        ) : (
          mode === "archive" &&
          row && (
            <Composer
              open
              title={t("sales.archive")}
              consequence={row.model_name}
              tone="danger"
              action={{ kind: "salesListing", mode: "withdraw" }}
              onClose={() => edit(undefined)}
              pending={archive.isPending}
              error={archive.error}
              notice={<CommandError error={archive.error} />}
              onSubmit={() => archive.mutate(row.id)}
            >
              {t("sales.archiveEffect")}
            </Composer>
          )
        )
      }
    />
  );
}
