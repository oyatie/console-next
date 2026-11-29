// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { Button } from "../../../ui/button/button";
import { FieldSet } from "../../../ui/field/field";
import { Pager } from "../../../ui/pager";
import { castVote, historyQuery, pollsPath, type Poll } from "../api";

export function Ballot({ poll }: { poll: Poll }) {
  const mobile = !useIsDesktop();
  const [selected, setSelected] = useState<string[]>(poll.my_vote.selected_option_ids ?? []);
  const command = useCommand({ run: (_: undefined, key) => castVote(poll.id, selected, mobile, key), invalidates: [pollsPath], settle: true });
  const expired = !!poll.closes_at && Date.parse(poll.closes_at) <= Date.now();
  const open = poll.status === "OPEN" && !expired;
  const change = (id: string, checked: boolean) => {
    if (!poll.allow_multiple) setSelected([id]);
    else setSelected(checked ? [...selected, id] : selected.filter(value => value !== id));
  };
  return <><p>{poll.question}</p><p>{t(poll.anonymity === "ANONYMOUS" ? "polls.anonymousLabel" : "polls.namedLabel")}</p>
    <FieldSet label={t(poll.allow_multiple ? "polls.many" : "polls.single")} required={null} disabled={!open || command.isPending}>
      {poll.options.map(o => <label key={o.id}><input type={poll.allow_multiple ? "checkbox" : "radio"} name={poll.id} checked={selected.includes(o.id)}
        onChange={e => change(o.id, e.target.checked)} />{o.label} · {t("polls.voteCount", { n: o.vote_count })}</label>)}</FieldSet>
    {poll.my_vote.submitted && <p role="status">{t("polls.voted")}</p>}
    {expired && poll.status === "OPEN" && <p>{t("polls.closingPassed")}</p>}
    {open && <Button disabled={!selected.length || command.isPending} onClick={() => command.mutate(undefined)}>{t(poll.my_vote.submitted ? "polls.replace" : "polls.vote")}</Button>}
    <CommandError error={command.error} /></>;
}

export function History({ id }: { id: string }) {
  const [show, setShow] = useState(false), [offset, page] = useState(0);
  const history = useQuery({ ...historyQuery(id, offset), enabled: show });
  return <><Button aria-expanded={show} onClick={() => setShow(!show)}>{t("polls.history")}</Button>
    {show && <QueryState q={history}>{() => <><ul>{history.data?.items.map((entry, index) => <li key={entry.created_at + index}>
      {fmtDateTime(entry.created_at)} · {t(entry.action.endsWith(".create") ? "polls.event.create" : entry.action.endsWith(".revise") ? "polls.event.revise" : "polls.event.transition")}
      {entry.status && (entry.status === "OPEN" || entry.status === "CLOSED" || entry.status === "DRAFT" || entry.status === "ARCHIVED") && <> · {t(`polls.status.${entry.status}`)}</>}</li>)}</ul>
      {!history.data?.items.length && <p>{t("polls.historyEmpty")}</p>}
      <Pager offset={offset} limit={25} more={history.data?.next_offset != null} onPage={page} /></>}</QueryState>}</>;
}
