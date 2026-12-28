// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { kstDayIso } from "../../../lib/pure/kst-day";
import { todayKst } from "../../../lib/pure/today";
import { COMMAND_NOT_APPLIED, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useNeedsNote } from "../../../lib/reason-codes";
import { myAccessQuery } from "../../../reference/authz/api";
import { ReasonCodeField } from "../../../reference/reason/ui/reason-code-field";
import { ApiError, assertSettingsChangeStepUp, changeSetting, planSetting } from "../../../reference/settings/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Composer } from "../../../ui/composer/composer";
import { DateInput } from "../../../ui/date/date-input";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { NumberField } from "../../../ui/number-field/number-field";
import { SelectField } from "../../../ui/select/select-field";
import { savedSetting } from "../api";
import { formatEntryLabel, formatEntryValue, formatSaved, parseSettingInput, waitsForConfirmation, type SettingEntry } from "../domain/catalog";
import { type SummaryCopy } from "../domain/summaries";
import { PolicyConsentCheck } from "./overtime-attestation-panel";
import { useSettingScopes } from "./use-setting-scopes";
import s from "./settings-hub.module.css";

const DOMAIN = "settings_change";
const NOTE_MAX = 1000;
const settingsCopy: SummaryCopy = (id, values) => (isMessageId(id) ? t(id, values) : t("settingsHub.unknown"));

const CONSENT = "consent";

type Plan = components["schemas"]["SettingChangePlan"];

/** The first day that begins under the new value: the day of the change itself only when it starts at midnight. */
const firstWholeDay = (from: string) => kstDayIso(new Date(Date.parse(from) + 86_399_999).toISOString());

export function PolicyEditSheet({
  entry,
  scopeEntityId = null,
  onSaved,
  onClose,
}: {
  entry: SettingEntry;
  scopeEntityId?: string | null;
  onSaved?: (saved: components["schemas"]["SettingChange"]) => void;
  onClose: () => void;
}) {
  const initialRaw = entry.value === null ? "" : String(entry.value);
  const [rawValue, setRawValue] = useState<string>(initialRaw);
  const [reason, setReason] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [day, setDay] = useState("");
  const [badDay, setBadDay] = useState(false);
  const { nameOf } = useSettingScopes(scopeEntityId !== null);
  const setup = useQuery(myAccessQuery).data?.phase === "SETUP";
  const [workerConsent, setWorkerConsent] = useState<string[]>([]);
  const [plan, setPlan] = useState<Plan | null>(null);
  const needsNote = useNeedsNote(DOMAIN, reason);
  const needsConsent = Boolean(plan?.requires.worker_consent);
  const consented = workerConsent.includes(CONSENT);

  const parsed = parseSettingInput(entry, rawValue);
  // The value in force is a change while another one is planned: it takes that one back.
  const unchanged = parsed.ok && entry.value !== null && parsed.value === entry.value && entry.scheduled.length === 0;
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
          : needsConsent && !consented
            ? t("settingsHub.policy.problem.consent")
            : null;

  const change = (next: string) => {
    setRawValue(next);
    setPlan(null);
    setWorkerConsent([]);
  };

  const request = {
    value: parsed.ok ? parsed.value : rawValue,
    reason_code: reason ?? (setup ? undefined : "POLICY_REVIEW"),
    ...(scopeEntityId ? { scope_entity_id: scopeEntityId } : {}),
    ...(entry.version != null ? { expected_version: entry.version } : {}),
    ...(needsNote && note.trim() ? { reason_note: note.trim() } : {}),
    ...(day ? { effective_from: `${day}T00:00:00+09:00` } : {}),
  };

  const planChange = async () => {
    const next = await planSetting(entry.key, request);
    setPlan(next);
    return next;
  };

  const preview = useCommand({ run: planChange });

  /** The value already planned for the same place that takes over from the one `next` plans. */
  const overtaking = (next: Plan | null) => next ? entry.scheduled
    .filter((row) => (row.scope_entity_id ?? null) === scopeEntityId && !next.ends.some((ended) => ended.id === row.id)
      && Date.parse(row.effective_from) > Date.parse(next.effective_from))
    .sort((a, b) => Date.parse(a.effective_from) - Date.parse(b.effective_from))[0] : undefined;
  const overtakenBy = overtaking(plan);

  // The request that carries the change itself: a lost answer before it leaves nothing saved.
  const sentAs = useRef<string | null>(null);
  const save = useCommand({
    run: async (_: void, requestKey: string) => {
      sentAs.current = null;
      if (!parsed.ok) throw new Error("invalid");
      const next = await planChange();
      // What the sheet has not said yet is said before anything is saved; the next press saves.
      const untold = next.ends.some((row) => !plan?.ends.some((told) => told.id === row.id)) || overtaking(next)?.id !== overtakenBy?.id;
      if (untold || (next.requires.worker_consent && !consented)) return null;
      const body = {
        ...request,
        ...(next.requires.worker_consent ? { worker_consent: true } : {}),
        ...(next.requires.step_up ? { step_up: await assertSettingsChangeStepUp(entry.key, parsed.value, scopeEntityId) } : {}),
      };
      sentAs.current = requestKey;
      return changeSetting(entry.key, body, requestKey);
    },
    verify: async () => sentAs.current ? savedSetting(entry.key, scopeEntityId, sentAs.current) : COMMAND_NOT_APPLIED,
    invalidates: ["/api/v1/settings", "/api/v1/settings/{key}/history", "/api/v1/me/action-inbox"],
    awaitFirstRead: true,
    announce: (saved) => saved ? formatSaved(entry, saved, settingsCopy, fmtDateTime) : t("settingsHub.policy.notSavedYet"),
    onSuccess: (saved) => {
      if (!saved) return;
      onSaved?.(saved);
      onClose();
    },
  });

  const currentError = save.error ?? preview.error;
  const refusedUntil = currentError instanceof ApiError ? currentError.details.earliest_effective_from as string | undefined : undefined;
  const earliest = refusedUntil ?? plan?.earliest_effective_from;
  // The date field says it itself, where it is corrected.
  const saidAtDay = Boolean(refusedUntil && day && day < (kstDayIso(refusedUntil) ?? ""));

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
  const runPreview = () => {
    save.reset();
    preview.mutate(undefined);
  };

  const label = formatEntryLabel(entry, settingsCopy);

  return (
    <Composer
      open
      title={label}
      subtitle={nameOf(scopeEntityId, entry)}
      action={{ kind: "settingPolicy", mode: "change" }}
      onClose={onClose}
      pending={save.isPending || preview.isPending}
      error={currentError}
      notice={!saidAtDay && <CommandError error={currentError} own={own} />}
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
              min={(earliest && kstDayIso(earliest)) || todayKst()}
              minReason={earliest ? t("settingsHub.error.setting_loosening_too_soon", { earliest: fmtDateTime(earliest) }) : undefined}
              value={day}
              onInvalid={setBadDay}
              onChange={(next) => {
                setDay(next);
                setPlan(null);
                // A refusal of the day before this one says nothing about it.
                save.reset();
                preview.reset();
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
            {entry.key === "attendance.overtime_recognition" && !setup && (
              <div>{parsed.ok && waitsForConfirmation(entry, parsed.value)
                ? t("settingsHub.policy.heldAfterConfirmation")
                : t("settingsHub.policy.countsFromDay", { date: fmtDate(firstWholeDay(plan.effective_from)) })}</div>
            )}
            {plan.ends.map((row) => (
              <div key={row.id}>{t("settingsHub.policy.endsPlanned", { value: formatEntryValue(entry, row.value, settingsCopy) })}</div>
            ))}
            {overtakenBy && (
              <div>{t("settingsHub.policy.overtaken", { date: fmtDateTime(overtakenBy.effective_from), value: formatEntryValue(entry, overtakenBy.value, settingsCopy) })}</div>
            )}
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
