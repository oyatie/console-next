// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { kstDayIso } from "../../../lib/pure/kst-day";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useNeedsNote } from "../../../lib/reason-codes";
import { myAccessQuery } from "../../../reference/authz/api";
import { ReasonCodeField } from "../../../reference/reason/ui/reason-code-field";
import { assertSettingsChangeStepUp, changeSetting, planSetting } from "../../../reference/settings/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Composer } from "../../../ui/composer/composer";
import { DateInput } from "../../../ui/date/date-input";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { NumberField } from "../../../ui/number-field/number-field";
import { SelectField } from "../../../ui/select/select-field";
import { formatEntryLabel, formatEntryValue, parseSettingInput, type SettingEntry } from "../domain/catalog";
import { type SummaryCopy } from "../domain/summaries";
import { PolicyConsentCheck } from "./overtime-attestation-panel";
import s from "./settings-hub.module.css";

const DOMAIN = "settings_change";
const NOTE_MAX = 1000;
const settingsCopy: SummaryCopy = (id, values) => (isMessageId(id) ? t(id, values) : t("settingsHub.unknown"));

type Plan = components["schemas"]["SettingChangePlan"];

/**
 * When a change picked for `day` starts. Midnight of the first day allowed is already over, so that day means as early
 * as it can, as no day does: the server then names the moment itself.
 */
const startOf = (day: string, earliest: string) =>
  day && day !== kstDayIso(earliest) ? { effective_from: `${day}T00:00:00+09:00` } : {};

export function PolicyEditSheet({
  entry,
  scopeEntityId,
  scopeLabel,
  onSaved,
  onClose,
}: {
  entry: SettingEntry;
  scopeEntityId?: string | null;
  scopeLabel?: string;
  onSaved?: (saved: components["schemas"]["SettingChange"]) => void;
  onClose: () => void;
}) {
  const initialRaw = entry.value === null ? "" : String(entry.value);
  const [rawValue, setRawValue] = useState<string>(initialRaw);
  const [reason, setReason] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [day, setDay] = useState("");
  const [badDay, setBadDay] = useState(false);
  const setup = useQuery(myAccessQuery).data?.phase === "SETUP";
  const [workerConsent, setWorkerConsent] = useState<string[]>([]);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [earliest, setEarliest] = useState<string | null>(null);
  const needsNote = useNeedsNote(DOMAIN, reason);
  const needsConsent = Boolean(plan?.requires.worker_consent);

  const parsed = parseSettingInput(entry, rawValue);
  const unchanged = parsed.ok && entry.value !== null && parsed.value === entry.value;
  const blockedReason = !parsed.ok
    ? t(`settingsHub.policy.${parsed.problem}`)
    : unchanged
      ? t("settingsHub.policy.noChange")
      : !reason && !setup
        ? t("settingsHub.experience.problem.reason")
        : needsNote && !note.trim()
          ? t("settingsHub.experience.problem.note")
          : badDay
          ? t("settingsHub.policy.problem.day")
          : needsConsent && !workerConsent.includes("consent")
            ? t("settingsHub.policy.problem.consent")
            : null;

  const change = (next: string) => {
    setRawValue(next);
    setPlan(null);
    setEarliest(null);
  };

  const request = {
    value: parsed.ok ? parsed.value : rawValue,
    reason_code: reason ?? (setup ? undefined : "POLICY_REVIEW"),
    ...(scopeEntityId ? { scope_entity_id: scopeEntityId } : {}),
    ...(entry.version != null ? { expected_version: entry.version } : {}),
    ...(needsNote && note.trim() ? { reason_note: note.trim() } : {}),
  };

  /** Plans the change as soon as it can start, then for the day picked. A day that is too early is refused with the earliest moment. */
  const planChange = async () => {
    const soonest = await planSetting(entry.key, request);
    setEarliest(soonest.earliest_effective_from);
    const start = startOf(day, soonest.earliest_effective_from);
    const next = start.effective_from ? await planSetting(entry.key, { ...request, ...start }) : soonest;
    setPlan(next);
    return { next, start };
  };

  const preview = useCommand({ run: planChange });

  const save = useCommand({
    run: async () => {
      if (!parsed.ok) throw new Error("invalid");
      const { next, start } = await planChange();
      return changeSetting(entry.key, {
        ...request,
        ...start,
        ...(next.requires.step_up ? { step_up: await assertSettingsChangeStepUp(entry.key, parsed.value, scopeEntityId) } : {}),
      });
    },
    invalidates: ["/api/v1/settings", "/api/v1/settings/{key}/history"],
    awaitFirstRead: true,
    announce: (saved) => t("settingsHub.policy.saved", {
      key: formatEntryLabel(entry, settingsCopy),
      value: formatEntryValue(entry, saved.value, settingsCopy),
      date: fmtDateTime(saved.effective_from),
    }),
    onSuccess: (saved) => {
      onSaved?.(saved);
      onClose();
    },
  });

  const options = entry.kind.type === "bool"
    ? [
        { value: "true", label: t("settingsHub.on") },
        { value: "false", label: t("settingsHub.off") },
      ]
    : (entry.kind.allowed ?? []).map((code) => ({
        value: code,
        label: settingsCopy(`settingsHub.code.${code}`),
      }));
  const own = (code: string) => {
    const id = `settingsHub.error.${code}`;
    return isMessageId(id) ? t(id, { earliest: fmtDateTime(earliest) }) : undefined;
  };

  const currentError = save.error ?? preview.error;
  const runPreview = () => {
    preview.mutate(undefined);
  };

  const label = formatEntryLabel(entry, settingsCopy);

  return (
    <Composer
      open
      title={label}
      subtitle={scopeLabel ?? t("settingsHub.workplace.tenantScope")}
      action={{ kind: "settingPolicy", mode: "change" }}
      onClose={onClose}
      pending={save.isPending || preview.isPending}
      error={currentError}
      notice={<CommandError error={currentError} own={own} />}
      consequence={plan ? t(`settingsHub.policy.direction.${plan.direction}`) : undefined}
      dirty={rawValue !== initialRaw || reason !== null || note.trim() !== "" || day !== ""}
      blocked={blockedReason ? { reason: blockedReason } : undefined}
      secondary={
        <Button
          size="sm"
          variant="secondary"
          disabled={!parsed.ok || unchanged || preview.isPending}
          onClick={runPreview}
        >
          {t("settingsHub.policy.dryRun")}
        </Button>
      }
      onSubmit={() => {
        save.mutate(undefined);
      }}
    >
      {entry.kind.unit === "hour_of_day" ? (
        <SelectField
          label={t("settingsHub.policy.valueLabel")}
          placeholder={t("settingsHub.policy.valueLabel")}
          options={Array.from({ length: 24 }, (_, hour) => ({ id: String(hour), label: formatEntryValue(entry, hour, settingsCopy) }))}
          value={rawValue || null}
          onChange={change}
        />
      ) : entry.kind.type === "int" ? (
        <Field
          label={t("settingsHub.policy.valueLabel")}
          required
          hint={[
            entry.kind.min != null ? t("settingsHub.policy.atLeast", { value: formatEntryValue(entry, entry.kind.min, settingsCopy) }) : null,
            entry.kind.max != null ? t("settingsHub.policy.atMost", { value: formatEntryValue(entry, entry.kind.max, settingsCopy) }) : null,
          ].filter(Boolean).join(" · ") || undefined}
        >
          {(props) => (
            <NumberField
              {...props}
              variant="integer"
              min={entry.kind.min ?? undefined}
              max={entry.kind.max ?? undefined}
              step={1}
              value={rawValue}
              onChange={change}
            />
          )}
        </Field>
      ) : (
        <ChoiceField
          label={t("settingsHub.policy.valueLabel")}
          required
          options={options}
          value={rawValue || null}
          onChange={change}
        />
      )}

      {/* In setup no reason is asked (owner): the server records its own. */}
      {!setup && (
        <ReasonCodeField
          domain={DOMAIN}
          label={t("settingsHub.experience.reason")}
          value={reason}
          onChange={setReason}
        />
      )}

      {needsNote && (
        <Field label={t("settingsHub.experience.note")} required>
          {(props) => (
            <TextArea
              {...props}
              value={note}
              maxLength={NOTE_MAX}
              onChange={(event) => setNote(event.target.value)}
            />
          )}
        </Field>
      )}

      {/* Setup applies a change now, so it asks no date. */}
      {!setup && (
        <Field label={t("settingsHub.policy.effectiveFrom")} required={false} hint={t("settingsHub.policy.effectiveFromHint")}>
          {(props) => (
            <DateInput
              {...props}
              min={kstDayIso(earliest) ?? todayKst()}
              minReason={earliest ? t("settingsHub.error.setting_loosening_too_soon", { earliest: fmtDateTime(earliest) }) : undefined}
              value={day}
              onInvalid={setBadDay}
              onChange={(next) => {
                setDay(next);
                setPlan(null);
              }}
            />
          )}
        </Field>
      )}

      {plan && (
        <div className={s.stack}>
          <Banner tone={plan.direction === "loosen" ? "warn" : "info"} title={t(`settingsHub.policy.direction.${plan.direction}`)}>
            <div>{plan.path === "step_up_delayed" || plan.effective_from !== plan.earliest_effective_from
              ? t("settingsHub.policy.startsAt", { date: fmtDateTime(plan.effective_from) })
              : t("settingsHub.policy.startsNow")}</div>
            {plan.requires.step_up && <div>{t("settingsHub.policy.stepUpRequired")}</div>}
            {plan.reaches.keeps_own_value.length > 0 && (
              <div>{t("settingsHub.policy.keepsOwnValue", { count: plan.reaches.keeps_own_value.length })}</div>
            )}
            {plan.reaches.affected_people_count !== undefined && (
              <div>
                {t("settingsHub.policy.impactSummary", {
                  affected: plan.reaches.affected_people_count,
                  outOfScope: plan.reaches.out_of_scope_people_count ?? 0,
                  disfavored: plan.reaches.disfavored_people_count ?? 0,
                })}
              </div>
            )}
          </Banner>
          {plan.requires.worker_consent && (
            <PolicyConsentCheck value={workerConsent} onChange={setWorkerConsent} />
          )}
        </div>
      )}
    </Composer>
  );
}
