import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { focusSoonAt } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { todayKst } from "../../../lib/pure/today";
import { reasonCodesQuery, reasonOptions, useNeedsNote } from "../../../lib/reason-codes";
import { useEmployeeLink } from "../../../reference/person/ui/use-employee-link";
import { ReasonCodeField } from "../../../reference/reason/ui/reason-code-field";
import { Dialog } from "../../../ui/dialog";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button, Form } from "../../../ui/button/button";
import { DateField } from "../../../ui/date/date-field";
import { addDays } from "../../../ui/date/days";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { isUnbound, LOCK_READS, settingsQuery, unlockPeriod, type PeriodLock, type UnlockOutcome } from "../api";
import { lastUnlockDay, relockAt } from "../domain/period";
import { dayText, domainText, periodText } from "../present";
import s from "./period-locks.module.css";
import { joinLate } from "../../../lib/query";
import { chunk } from "../../../lib/chunk-guard";

// Needed only after a refusal for an unlinked account: kept out of the page's own chunk.
const LinkMyRecord = lazy(() => chunk(import("../../../reference/person/ui/link-my-record")).then((m) => ({ default: m.LinkMyRecord })));

const FORM_ID = "period-unlock";
/** The last button of the form, whichever of its two states is drawn. */
const commitButton = () => [...document.querySelectorAll<HTMLElement>(`#${FORM_ID} button`)].at(-1) ?? null;
const NOTE_MAX = 1000;
/** The server's own bound when the settings read is unavailable (period_lock.unlock_max_days default). */
const FALLBACK_MAX_DAYS = 7;
/** Days entered after the close: a retroactive correction, open long enough for a second person to approve it. */
const LATE_DAYS = { reason: "RETRO_CORRECTION", days: 3 };

/**
 * Unlock one lock for a time box (BW-15): a reason code and its note, the last day the period stays open (it locks
 * again on its own after it, never later than the setting allows), then the user's passkey bound to exactly this
 * unlock. With another close authority the unlock waits for them; a sole holder's unlocks at once, flagged for review.
 */
export function UnlockDialog({ lock, lateDays = false, onClose, onDone }: { lock: PeriodLock | null; /** Opened to enter days a close left without a record: the reason and the days are filled in. */ lateDays?: boolean; onClose: () => void; onDone: (l: PeriodLock, out: UnlockOutcome) => void }) {
  const [picked, setCode] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [day, setUntil] = useState<string | null>(null);
  const [pressed, setPressed] = useState(false);
  const today = todayKst();
  const { me } = useEmployeeLink();
  const settings = useQuery({ ...settingsQuery, enabled: joinLate(lock !== null) });
  const max = Number(settings.data?.items.find((x) => x.key === "period_lock.unlock_max_days")?.value ?? FALLBACK_MAX_DAYS);
  const last = lastUnlockDay(today, max);
  const reasons = reasonOptions("period_unlock", useQuery(reasonCodesQuery("period_unlock")).data?.items);
  const code = picked ?? (lateDays && reasons.some((o) => o.value === LATE_DAYS.reason) ? LATE_DAYS.reason : null);
  const until = day ?? (lateDays ? lastUnlockDay(today, Math.min(LATE_DAYS.days, max)) : "");
  const needsNote = useNeedsNote("period_unlock", code);
  const missing = { code: !code, note: needsNote && !note.trim(), until: !until || until < today || until > last };
  const reset = () => {
    setCode(null);
    setNote("");
    setUntil(null);
    setPressed(false);
  };
  const unlock = useCommand({
    run: (_: void, key: string) => unlockPeriod(lock!.id, { reasonCode: code!, note: note.trim(), relockAt: relockAt(until) }, key),
    invalidates: LOCK_READS,
    onSuccess: (out) => {
      reset();
      onDone(lock!, out);
    },
  });
  const close = () => {
    reset();
    unlock.reset();
    onClose();
  };
  const dirty = Boolean(picked || note.trim() || day !== null);
  const title = lock ? t("periodLocks.unlockOne", { domain: domainText(lock.domain), period: periodText(lock) }) : "";
  // 1, 3 or 7 days, never past the setting's maximum.
  const presets = [...new Set([1, 3, 7].map((n) => Math.min(n, max)))].map((n) => ({ label: t("periodLocks.unlock.days", { days: n }), date: addDays(today, n - 1) }));
  const unbound = isUnbound(unlock.error);
  // Refused as well while somebody still reviews an existing link: then there is nothing to offer here.
  const unlinked = unbound && me.data !== undefined && !me.data.employee_id;
  const cancelled = unlock.error instanceof Error && unlock.error.message === "passkey_cancelled";
  return (
    <Dialog open={lock !== null} title={title} onClose={close} dismissable={!dirty && !unlock.isPending}>
      {lock && (
        <Form
          id={FORM_ID}
          className="form"
          noValidate
          onSubmit={() => {
            setPressed(true);
            if (!Object.values(missing).some(Boolean)) unlock.mutate(undefined);
          }}
        >
          <p className={s.consequence}>{t("periodLocks.unlock.window", { domain: domainText(lock.domain), period: periodText(lock) })}</p>
          <ReasonCodeField domain="period_unlock" label={t("periodLocks.unlock.reason")} value={code} onChange={setCode} error={pressed && missing.code ? t("reason.field.missing") : undefined} />
          <Field label={t("periodLocks.unlock.note")} required={needsNote} hint={t("periodLocks.unlock.noteCount", { count: note.length, max: NOTE_MAX })} error={pressed && missing.note ? t("periodLocks.unlock.noteMissing") : undefined}>
            {(p) => <TextArea {...p} maxLength={NOTE_MAX} value={note} onChange={(e) => setNote(e.target.value)} />}
          </Field>
          <DateField
            label={t("periodLocks.unlock.until")}
            required
            value={until}
            onChange={setUntil}
            today={today}
            min={today}
            max={last}
            basis={t("periodLocks.unlock.untilBasis", { days: max })}
            presets={presets}
            error={(pressed || day === "") && !until ? t("periodLocks.unlock.untilMissing") : undefined}
          />
          <ActionBar
            notice={cancelled ? <div className={s.reason} role="alert">{t("periodLocks.unlock.passkeyCancelled")}</div> : <CommandError error={unlock.error} own={() => unlinked ? t("periodLocks.unlock.unlinked") : undefined} />}
            consequence={
              <>
                {until && until >= today && until <= last && <p className={s.consequence}>{t("periodLocks.unlock.relock", { date: dayText(addDays(until, 1)) })}</p>}
                <p className={s.reason}>{t("periodLocks.unlock.passkey")}</p>
              </>
            }
            actions={
              <>
                <Button onClick={close} disabled={unlock.isPending}>{t("common.back")}</Button>
                {day === ""
                  ? <Button variant="danger" aria-disabled>{t("periodLocks.unlock.commit")}</Button>
                  : <Button type="submit" variant="danger" aria-disabled={unlock.isPending || undefined}>{t("periodLocks.unlock.commit")}</Button>}
              </>
            }
          />
        </Form>
      )}
      {unbound && <Suspense fallback={null}><LinkMyRecord onLinked={() => { unlock.reset(); focusSoonAt(commitButton); }} /></Suspense>}
    </Dialog>
  );
}
