import { QueryState } from "../../../lib/react/query-state";
import { PageReadGate } from "../../../reference/authz/ui/access-gate";
import type { ReactNode } from "react";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { LongTable } from "../../../ui/long-table/long-table";
import { useCan, useMayInvite } from "../../../reference/authz/ui/use-can";
import { accountColumns } from "./account-columns";
import { AccountPanel } from "./account-panel";
import { AccountsEmptyState, AccountsOverlays, AccountsSearchField } from "./accounts-shared";
import { useAccountsModel } from "./use-accounts-model";

/** May the reader manage accounts? Both accounts views read it from the capability list, here. */
// oxlint-disable-next-line react/only-export-components -- The classic list and the accounts console share this one decision.
export const useAccountsAdmin = () => useCan()("user_manage");

/**
 * Accounts: a server-searched list (deactivated accounts behind a toggle), loaded a page at a time; the selected
 * account's panel; and the invite sheet, opened by `act` so Back closes it. `q` is the page's search box (a name or
 * employee number, kept out of the URL). There are no preset roles (governance-01): an account carries no access, and
 * the panel links to Access for what it may do.
 */
export function Accounts({ sel, head }: { sel?: string; head?: (available: boolean, search?: ReactNode) => ReactNode }) {
  const admin = useAccountsAdmin();
  const mayInvite = useMayInvite();
  const seesRoles = useCan()("user_manage", "tenant");
  const model = useAccountsModel(sel);
  const searchField = <AccountsSearchField model={model} sel={sel} />;

  return (
    <PageReadGate q={model.list} head={available => head?.(available, available ? searchField : undefined)}><div className="split" data-open={Boolean(sel)}>
      <section className="card" aria-labelledby="accounts-title">
        <div className="toolbar">
          <h2 id="accounts-title" className="toolbar__title" tabIndex={-1}>{t("accounts.title")}</h2>
          {mayInvite && <Button variant="primary" onClick={() => model.set({ act: "invite" }, true)}><UserPlus size={16} aria-hidden /> {t("accounts.invite")}</Button>}
        </div>
        <div className="toolbar">
          <Button variant={model.search.inactive ? "secondary" : "ghost"} aria-pressed={model.search.inactive ?? false} onClick={() => model.set({ inactive: model.search.inactive ? undefined : true })}>{t("accounts.includeInactive")}</Button>
          {seesRoles && <Button variant={model.search.norole ? "secondary" : "ghost"} aria-pressed={model.search.norole ?? false} onClick={() => model.set({ norole: model.search.norole ? undefined : true })}>{t("accounts.withoutRole")}</Button>}
        </div>
        <QueryState q={model.list} layout="list">{() => <LongTable
          label={t("accounts.table")}
          caption={model.total === undefined ? undefined : t("accounts.count", { count: model.total })}
          columns={accountColumns(model.rows, sel)}
          rows={model.rows}
          rowId={(p) => p.id}
          total={model.total}
          hasMore={model.list.hasNextPage}
          loadingMore={model.list.isFetchingNextPage}
          onLoadMore={() => void model.list.fetchNextPage()}
          loading={model.list.isPending}
          empty={<AccountsEmptyState model={model} />}
          onRowAction={model.select}
        />}</QueryState>
      </section>
      {/* Keyed per account: switching accounts must not carry one account's choices or errors to another. */}
      {sel && (
        <AccountPanel
          key={sel}
          id={sel}
          row={model.selectedRow}
          admin={admin}
          receipt={model.receipt?.id === sel ? model.receipt.message : undefined}
          onClose={() => model.set({ sel: undefined })}
          onIssued={model.setIssued}
          onRecorded={model.recorded(sel)}
        />
      )}
      <AccountsOverlays model={model} mayInvite={mayInvite} />
    </div></PageReadGate>
  );
}
