// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { PopoverButton } from "../../../ui/popover/popover-button";
import { SETUP_READS, setStepOwner, type SetupStepKey, type SetupStepOwner } from "../api";
import { onboardingError } from "../present";

type AccountOption = {
  id: string;
  display_name: string;
};

/** Inline persisted owner display and reassignment popover for one setup step. */
export function StepOwnerControl({
  stepKey,
  perm,
  owner,
  accounts,
  canAssign,
}: {
  stepKey: string;
  perm: string;
  owner?: SetupStepOwner | null;
  accounts: readonly AccountOption[];
  canAssign: boolean;
}) {
  const assign = useCommand({
    run: (ownerUserId: string | null) => setStepOwner(stepKey as SetupStepKey, ownerUserId),
    invalidates: SETUP_READS,
    announce: (_, uid) => (uid ? t("setup.owner.assigned") : t("setup.owner.cleared")),
  });

  const shown = t("setup.owner", { owner: owner?.display_name ?? perm });
  if (!canAssign) return <bdi>{shown}</bdi>;

  return (
    <>
      <bdi>{shown}</bdi>
      {" · "}
      <PopoverButton
        link
        label={t("setup.owner.changeLabel", { step: stepKey })}
        title={t("setup.owner.assignTitle")}
        trigger={t("setup.owner.change")}
      >
        {(close) => (
          <div className="stack">
            {accounts.length === 0 ? (
              <div className="muted t-xs">{t("setup.owner.noAccounts")}</div>
            ) : (
              accounts.map((acc) => (
                <Button
                  key={acc.id}
                  size="sm"
                  variant={owner?.user_id === acc.id ? "primary" : "ghost"}
                  pending={assign.isPending}
                  onClick={() => {
                    assign.mutate(acc.id);
                    close();
                  }}
                >
                  {acc.display_name}
                </Button>
              ))
            )}
            {owner ? (
              <Button
                size="sm"
                variant="ghost"
                disabled={assign.isPending}
                onClick={() => {
                  assign.mutate(null);
                  close();
                }}
              >
                {t("setup.owner.clear")}
              </Button>
            ) : null}
            <CommandError error={assign.error} own={onboardingError} />
          </div>
        )}
      </PopoverButton>
    </>
  );
}
