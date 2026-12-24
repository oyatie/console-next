import { useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { todayKst } from "../../../lib/pure/today";
import { ORG_READS } from "../../../reference/org/api";
import { Composer } from "../../../ui/composer/composer";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { redraftChange, refusalOf, submitUnseen } from "../api";
import { datePresets, reasonNote } from "../present";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];

/** What the new draft's page is told of its submission. */
const ARRIVES = { sent: { done: "redrafted" }, unsent: { done: "drafted", unsent: true }, unread: { done: "unread" } } as const;

/**
 * A rejected change is not a dead end (D7): the same content becomes a new draft that names the rejected one
 * (`supersedesId`), with a date chosen again (empty, never the old one) and the old reason to rework.
 */
export function ChangeRedraft({ d, title, memo, onClose }: { d: Detail; title: string; memo?: string; onClose: () => void }) {
  const navigate = useNavigate();
  const today = todayKst();
  const [date, setDate] = useState("");
  const [reason, setReason] = useState(reasonNote(d));
  const [tried, setTried] = useState(false);
  const dateRef = useRef<HTMLDivElement>(null);
  const redraft = useCommand({
    run: async (submit: boolean, key: string) => {
      const draft = await redraftChange(d, { effectiveDate: date, reason: reason.trim() || d.kind }, key);
      if (!submit) return { id: draft.id, done: "drafted" as const };
      // Stopped, the draft still exists: its page shows why.
      return { id: draft.id, ...ARRIVES[await submitUnseen(draft.id)] };
    },
    invalidates: ORG_READS,
    onSuccess: ({ id, ...search }) => void navigate({ to: "/org/changes/$id", params: { id }, search }),
  });
  const errors = { date: tried && !date ? t("orgChange.date.required") : refusalOf(redraft.error) === "date" ? t("orgChange.date.min") : undefined };
  const press = (submit: boolean) => {
    setTried(true);
    const count = date ? 0 : 1;
    if (count === 0) return redraft.mutate(submit);
    announce(t("orgChange.errors", { count }));
    dateRef.current?.querySelector<HTMLElement>("input")?.focus();
  };
  return (
    <Composer title={t("orgChange.redraft")} subtitle={title} dirty={date !== "" || reason !== reasonNote(d)} onClose={onClose}
      error={redraft.error} pending={redraft.isPending} action={{ kind: "orgChange", mode: "request" }} onSubmit={() => press(true)} onSaveDraft={() => press(false)}
      notice={<CommandError error={refusalOf(redraft.error) === "date" ? undefined : redraft.error} />}
      consequence={t("orgChange.next.draft.consequence")}
    ><div className={css.form}>
      {memo && <blockquote className={css.quote}>{t("orgChange.rejected.memo", { memo })}</blockquote>}
      <div ref={dateRef} className={css.fix}>
        <DateField
          label={t("orgChange.date")}
          required
          value={date}
          onChange={setDate}
          today={today}
          min={today}
          basis={t("orgChange.redraft.prevDate", { date: fmtDate(d.effectiveDate) })}
          presets={datePresets(today)}
          suggestWeekday
          error={errors.date}
        />
        <Field label={t("orgChange.reason")} required={false}>
          {(p) => <TextArea {...p} value={reason} onChange={(e) => setReason(e.target.value)} />}
        </Field>
      </div>
    </div></Composer>
  );
}
