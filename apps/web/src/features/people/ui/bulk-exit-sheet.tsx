import { useState } from "react";
import { LogOut } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { todayKst } from "../../../lib/pure/today";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { Composer } from "../../../ui/composer/composer";
import { jobRefusalText, submitExitJob } from "../../../reference/bulk-job/api";

const NOTE_MAX = 1000;

/**
 * Exit for the people picked on the roster (CRUD; bulk equals one-by-one): one last working day and one note, then the
 * server reports each with the same checks as the record's own exit report, as one job for any number of people. The
 * sheet closes once the job is accepted; the roster follows it and lists who was refused and why.
 */
export function BulkExitSheet({ count, unseen, people, onClose, onStarted }: {
  count: number;
  /** Who of them is not on the screen. */
  unseen?: string;
  /** The people by id, or the roster's filter bound to `count`. */
  people: { employee_ids: string[] } | { selection: components["schemas"]["BulkJobSelection"] };
  onClose: () => void;
  onStarted: () => void;
}) {
  const [date, setDate] = useState("");
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const missing = !date || !note.trim();
  const named = "employee_ids" in people ? { items: people.employee_ids.map((id) => ({ employee_id: id })) } : { selection: people.selection };
  const run = useCommand({
    run: (_: void, key: string) => submitExitJob({ effective_exit_date: date, site_manager_note: note.trim(), ...named }, key),
    invalidates: ["/api/v1/employees/bulk-jobs"],
    onSuccess: onStarted,
  });
  const submit = () => {
    setTried(true);
    if (!missing) run.mutate(undefined);
  };
  return (
    <Composer
      commitId="crud-bulk-exit"
      kicker={<><LogOut size={14} aria-hidden />{t("crud.bulkExit.kicker", { count })}</>}
      title={t("crud.bulkExit.title", { count })}
      subtitle={unseen}
      onClose={onClose}
      pending={run.isPending}
      notice={<CommandError error={run.error} own={(code) => jobRefusalText("crud.bulkExit", code)} />}
      consequence={<span>{date ? t("crud.bulkExit.consequence", { count, date: fmtDate(date) }) : t("crud.bulkExit.needDate")}</span>}
      action={{ kind: "exitReport", mode: "apply", count }}
      tone="danger"
      onSubmit={submit}
    >
      <div className="form">
        <DateField label={t("exit.field.date")} required value={date} onChange={setDate} today={todayKst()} error={tried && !date ? t("exit.error.date") : undefined} />
        <Field label={t("exit.field.note")} required hint={t("exit.field.count", { count: note.length, max: NOTE_MAX })} error={tried && !note.trim() ? t("exit.error.text") : undefined}>
          {(p) => <TextArea {...p} maxLength={NOTE_MAX} value={note} onChange={(e) => setNote(e.target.value)} />}
        </Field>
      </div>
    </Composer>
  );
}
