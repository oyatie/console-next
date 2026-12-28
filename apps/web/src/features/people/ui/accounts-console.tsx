// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { useCan, useMayInvite } from "../../../reference/authz/ui/use-can";
import { personName } from "../../../reference/person/present";
import { Button, ToggleButton } from "../../../ui/button/button";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { accountColumns } from "./account-columns";
import { AccountPanel } from "./account-panel";
import { useAccountsAdmin } from "./accounts-list";
import { AccountsEmptyState, AccountsOverlays, AccountsSearchField } from "./accounts-shared";
import { useAccountsModel } from "./use-accounts-model";

/**
 * Design D restyled Accounts screen (`people-accounts-d` release toggle): server-searched list in a ListRecord frame
 * with an embedded detail pane and invite sheet.
 */
export function AccountsConsole({ sel, tabs, switcher }: { sel?: string; tabs?: ReactNode; switcher?: ReactNode }) {
  const admin = useAccountsAdmin();
  const mayInvite = useMayInvite();
  const seesRoles = useCan()("user_manage", "tenant");
  const model = useAccountsModel(sel);

  return (
    <ListRecord
      q={model.list}
      tabs={tabs}
      head={{
        title: t("accounts.title"),
        titleId: "accounts-title",
        actions: switcher,
        primary: mayInvite ? (
          <Button variant="primary" onClick={() => model.set({ act: "invite" }, true)}>
            <UserPlus size={16} aria-hidden /> {t("accounts.invite")}
          </Button>
        ) : undefined,
      }}
      find={<AccountsSearchField model={model} sel={sel} />}
      filters={
        <>
          <ToggleButton size="sm" pressed={Boolean(model.search.inactive)} onClick={() => model.set({ inactive: model.search.inactive ? undefined : true })}>
            {t("accounts.includeInactive")}
          </ToggleButton>
          {seesRoles && <ToggleButton size="sm" pressed={Boolean(model.search.norole)} onClick={() => model.set({ norole: model.search.norole ? undefined : true })}>{t("accounts.withoutRole")}</ToggleButton>}
        </>
      }
      list={
        <LongTable
          label={t("accounts.table")}
          columns={accountColumns(model.rows, sel)}
          rows={model.rows}
          rowId={(p) => p.id}
          activeRowId={sel}
          density="compact"
          mobileLayout="compact"
          total={model.total}
          hasMore={model.list.hasNextPage}
          loadingMore={model.list.isFetchingNextPage}
          onLoadMore={() => void model.list.fetchNextPage()}
          loading={model.list.isPending}
          empty={<AccountsEmptyState model={model} />}
          onRowAction={model.select}
        />
      }
      onSelect={model.select}
      record={
        sel
          ? {
              id: sel,
              label: model.selectedRow ? personName(model.selectedRow.display_name) : t("accounts.title"),
              title: model.selectedRow ? personName(model.selectedRow.display_name) : t("accounts.title"),
              closeLabel: t("common.closePanel"),
              onClose: () => model.set({ sel: undefined }),
              children: (
                <AccountPanel
                  key={sel}
                  id={sel}
                  row={model.selectedRow}
                  admin={admin}
                  embedded
                  receipt={model.receipt?.id === sel ? model.receipt.message : undefined}
                  onClose={() => model.set({ sel: undefined })}
                  onIssued={model.setIssued}
                  onRecorded={model.recorded(sel)}
                />
              ),
            }
          : null
      }
      statusSegments={model.total !== undefined ? [{ id: "count", content: t("accounts.count", { count: model.total }) }] : undefined}
      overlays={<AccountsOverlays model={model} mayInvite={mayInvite} />}
    />
  );
}
