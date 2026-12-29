import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { codeText } from "../../../lib/labels";
import { CommandError } from "../../../lib/react/command-error";
import { fieldLabel, fieldRefusal } from "../present";

/**
 * A failed entity command: a screen's own words first, then each refused field with its reason, then the shared copy.
 * `planned`: the day the record next changes, so a refusal because of it names that day and the way out.
 */
export function EntityError({ error, own, historyHref, focusOnRefusal, planned }: { error: unknown; planned?: string; focusOnRefusal?: boolean; historyHref?: string; own?: (code: string) => string | undefined }) {
  const reason = (code: string) => planned && code.endsWith("_change_scheduled") ? t("entityRecord.planned.first", { date: fmtDate(planned) }) : codeText(`entity.refusal.${code}`, "") || undefined;
  return <CommandError focusOnRefusal={focusOnRefusal} error={error} fieldLabel={fieldLabel} fieldReason={(_, code) => reason(code)} historyHref={historyHref} own={(code) => own?.(code) ?? fieldRefusal(error)(code)} />;
}
