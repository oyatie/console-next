import { useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import { LogOut } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { outcomeUnknown, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { todayKst } from "../../../lib/pure/today";
import { refusalText } from "../../../reference/crud/present";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { Composer } from "../../../ui/composer/composer";
import { reportExits, type BulkExitRow } from "../api/bulk-chunks";
import { ChunksLeft } from "./chunks-left";

const NOTE_MAX = 1000;

/**
 * exit for the people picked on the roster (CRUD; bulk equals one-by-one): one last working day and one note, then one report
 * each with the same server checks as the record's own exit report. Each person's answer is listed — reported, or refused
 * with its reason (an open case, a exit date before the hire date, no permission) — and the cases continue in the exits list.
 */
export function BulkExitSheet({ picked, onClose }: { picked: Map<string, string>; onClose: () => void }) {
  const [date, setDate] = useState("");
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const [rows, setRows] = useState<BulkExitRow[] | null>(null);
  const [left, setLeft] = useState<Pick<Awaited<ReturnType<typeof reportExits>>, "failed" | "unsent">>({ failed: null, unsent: [] });
  // One intent key per request, kept across sending the same people again (a lost answer replays, never reports twice).
  const keys = useRef(new Map<string, string>());
  const people = [...picked].map(([id, name]) => ({ id, name }));
  const missing = !date || !note.trim();
  const run = useCommand({
    run: async ({ who, resume }: { who: typeof people; resume: boolean }) => {
      const out = await reportExits(who, date, note.trim(), keys.current);
      // Stopped at the first request: refused, the form stays to fix; unknown with no one after it, the command's own
      // check. Sending the rest again always records its answer here.
      if (!resume && out.rows.length === 0 && out.failed && (!outcomeUnknown(out.failed.error) || out.unsent.length === 0)) throw out.failed.error;
      return out;
    },
    invalidates: ["/api/v1/employees", "/api/v1/hr/exit-cases"],
    onSuccess: (out) => (setRows((r) => [...(r ?? []), ...out.rows]), setLeft(out)),
  });
  const submit = () => {
    setTried(true);
    if (!missing) run.mutate({ who: people, resume: false });
  };
  const rest = left.failed ? [...left.failed.items, ...left.unsent] : [];
  const busy = run.isPending;
  const ok = rows?.filter((r) => r.ok).length ?? 0;
  return (
    <Composer
      commitId="crud-bulk-exit"
      kicker={<><LogOut size={14} aria-hidden />{t("crud.bulkExit.kicker", { count: people.length })}</>}
      title={t("crud.bulkExit.title", { count: people.length })}
      subtitle={t("crud.bulkExit.subtitle")}
      onClose={onClose}
      pending={busy}
      notice={<>
        {rows && <ChunksLeft done={rows.length} failed={left.failed} unsent={left.unsent.length} busy={busy} onResume={() => run.mutate({ who: rest, resume: true })} />}
        {left.failed && !outcomeUnknown(left.failed.error) ? <CommandError error={left.failed.error} /> : <CommandError error={run.error} />}
      </>}
      consequence={rows ? <span role="status">{t("crud.bulkExit.done", { ok, refused: rows.length - ok })}</span> : <span>{date ? t("crud.bulkExit.consequence", { count: people.length, date: fmtDate(date) }) : t("crud.bulkExit.needDate")}</span>}
      action={{ kind: "exitReport", mode: "apply", count: people.length }}
      tone="danger"
      onSubmit={submit}
      recovery={rows ? <><Link className={buttonClass("secondary")} to="/people/exits" search={{}}>{t("crud.bulkExit.openList")}</Link><Button onClick={onClose}>{t("composer.dismiss")}</Button></> : undefined}

    >
      {rows ? (
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- A long list of answers scrolls the sheet and must be keyboard reachable (WCAG 2.1.1).
        <ul className="list-plain" aria-label={t("crud.bulkExit.results")} tabIndex={0}>
          {rows.map((r) => (
            <li key={r.id} className="row">
              <span className="grow">{r.name}</span>
              <span className={r.ok ? undefined : "muted"}>{r.ok ? t("crud.bulkExit.reported") : (refusalText(r.code) ?? t("crud.refused.unknown"))}</span>
            </li>
          ))}
        </ul>
      ) : (
        <div className="form">
          <DateField label={t("exit.field.date")} required value={date} onChange={setDate} today={todayKst()} error={tried && !date ? t("exit.error.date") : undefined} />
          <Field label={t("exit.field.note")} required hint={t("exit.field.count", { count: note.length, max: NOTE_MAX })} error={tried && !note.trim() ? t("exit.error.text") : undefined}>
            {(p) => <TextArea {...p} maxLength={NOTE_MAX} value={note} onChange={(e) => setNote(e.target.value)} />}
          </Field>
        </div>
      )}
    </Composer>
  );
}
