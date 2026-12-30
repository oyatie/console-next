// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { readFailureText } from "../../../lib/refusal";
import { personOption } from "../../../reference/person/ui/person-option";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { InviteSheet } from "./account-invite-sheet";
import { IssuedCode } from "./account-issued-code";
import type { useAccountsModel } from "./use-accounts-model";

type AccountsModel = ReturnType<typeof useAccountsModel>;

/** Shared server-searched account picker used by both the default and Design D Accounts screens. */
export function AccountsSearchField({ model, sel }: { model: AccountsModel; sel?: string }) {
  return (
    <div
      onCompositionStart={() => model.setComposing(true)}
      onCompositionEnd={e => {
        model.setComposing(false);
        // Firefox ends the composition before it reports the text: drawn without it, the box would empty itself.
        if (e.target instanceof HTMLInputElement) model.setQ(e.target.value);
      }}
    >
      <ServerPicker
        reserveError
        label={t("accounts.search.label")}
        group={t("accounts.title")}
        query={model.q}
        onQueryChange={model.setQ}
        value={sel ?? null}
        onChange={model.select}
        options={model.options.map((p) => personOption(p, model.options))}
        total={model.stale ? undefined : model.total}
        loading={model.waiting || model.list.isFetching}
        readError={!model.waiting && model.list.isError ? readFailureText(model.list.error) : undefined}
        empty={t("accounts.noMatch.reason", { q: model.q })}
      />
    </div>
  );
}

/** Shared empty state when no account matches the current search or filter. */
export function AccountsEmptyState({ model }: { model: AccountsModel }) {
  return (
    <EmptyState
      title={t("accounts.noMatch.title")}
      reason={model.q ? t("accounts.noMatch.reason", { q: model.q }) : t("accounts.noMatch.filtered")}
      actions={model.filtered ? <Button onClick={() => model.set({ inactive: undefined, norole: undefined })}>{t("accounts.filter.reset")}</Button> : undefined}
    />
  );
}

/** Shared invite composer and issued-code dialog for both Accounts views. */
export function AccountsOverlays({ model, mayInvite }: { model: AccountsModel; mayInvite: boolean }) {
  return (
    <>
      {mayInvite && model.sheet?.kind === "invite" && (
        <InviteSheet
          employeeId={model.search.employee}
          onClose={() => model.closeSheet()}
          onIssued={(r) => (
            model.closeSheet({ sel: r.userId }),
            model.setIssued(r),
            model.setReceipt({
              id: r.userId,
              message: r.grantedCount
                ? t("accounts.invite.doneWithRoles", { name: r.name, count: r.grantedCount })
                : t("accounts.invite.done", { name: r.name }),
            })
          )}
          onOpenAccount={(id) => model.closeSheet({ sel: id })}
        />
      )}
      {/* The sheet or panel that opened the code is gone, so focus goes to a stable heading after it. */}
      <IssuedCode issued={model.issued} onDone={() => (model.setIssued(null), focusSoon("acct-title", "accounts-title"))} />
    </>
  );
}
