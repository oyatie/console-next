// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { cancelPlannedSetting } from "../../../reference/settings/api";
import { Button } from "../../../ui/button/button-base";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { formatEntryValue, type SettingEntry } from "../domain/catalog";
import { type SummaryCopy } from "../domain/summaries";
import s from "./settings-hub.module.css";

const settingsCopy: SummaryCopy = (id, values) => (isMessageId(id) ? t(id, values) : t("settingsHub.unknown"));
const ownError = (code: string) => {
  const id = `settingsHub.error.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};

/** What is planned for a setting. One planned above this scope is taken back there. */
export function PlannedChanges({ entry, scopeEntityId, canCancel }: { entry: SettingEntry; scopeEntityId: string | null; canCancel: boolean }) {
  const cancel = useCommand({
    run: (id: string) => cancelPlannedSetting(entry.key, id),
    invalidates: ["/api/v1/settings", "/api/v1/settings/{key}/history", "/api/v1/me/action-inbox"],
    announce: () => t("settingsHub.inspector.cancelled"),
  });
  return (
    <RecordPaneSection title={t("settingsHub.inspector.scheduled")}>
      <div className={s.stack}>
        {entry.scheduled.map((next) => (
          <div key={next.id} className={s.row}>
            <span>
              {[
                formatEntryValue(entry, next.value, settingsCopy),
                t("settingsHub.inspector.from", { date: fmtDateTime(next.effective_from) }),
                next.set_by_name,
              ].filter(Boolean).join(" · ")}
            </span>
            {canCancel && (next.scope_entity_id ?? null) === scopeEntityId && (
              <Button size="sm" variant="secondary" disabled={cancel.isPending} onClick={() => cancel.mutate(next.id)}>
                {t("common.cancel")}
              </Button>
            )}
          </div>
        ))}
        <CommandError error={cancel.error} own={ownError} />
      </div>
    </RecordPaneSection>
  );
}
