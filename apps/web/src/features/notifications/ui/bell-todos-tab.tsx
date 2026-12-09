// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Send } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, Form } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { DateInput } from "../../../ui/date/date-input";
import { SelectInput } from "../../../ui/field/select-input";
import { TextInput } from "../../../ui/field/text-input";
import {
  changeTodo,
  isTodoAssignForbidden,
  todoAssigneesQuery,
  todoRequestsPath,
  todoRequestsQuery,
  todosPath,
  todosQuery,
} from "../api";
import m from "./bell-drawer.module.css";

export function BellTodosTab() {
  const [todoText, setTodoText] = useState("");
  const [assigneeId, setAssigneeId] = useState("");
  const [requestText, setRequestText] = useState("");
  const [dueOn, setDueOn] = useState("");
  const [dueInvalid, setDueInvalid] = useState(false);
  const [returningId, setReturningId] = useState<string | null>(null);
  const [returnNote, setReturnNote] = useState("");
  const [sentNotice, setSentNotice] = useState(false);

  const myTodos = useQuery(todosQuery());
  const sentRequests = useQuery(todoRequestsQuery());
  const assignees = useQuery({ ...todoAssigneesQuery(), retry: false });

  const todoCmd = useCommand({
    run: changeTodo,
    invalidates: [todosPath, todoRequestsPath],
    settle: true,
    onSuccess: (_, action) => {
      if (action.kind === "create") setTodoText("");
      if (action.kind === "return") {
        setReturningId(null);
        setReturnNote("");
      }
      if (action.kind === "ask") {
        setRequestText("");
        setDueOn("");
        setDueInvalid(false);
        setSentNotice(true);
      }
    },
  });

  const todoRows = myTodos.data?.items ?? [];
  const requestRows = sentRequests.data?.items ?? [];
  const assigneeRows = assignees.data?.items ?? [];
  const assignForbidden = isTodoAssignForbidden(assignees.error);

  const onCreateTodo = () => {
    const trimmed = todoText.trim();
    if (!trimmed || todoCmd.isPending) return;
    todoCmd.mutate({ kind: "create", text: trimmed });
  };

  const onAskColleague = () => {
    const trimmed = requestText.trim();
    if (!assigneeId || !trimmed || dueInvalid || todoCmd.isPending) return;
    setSentNotice(false);
    todoCmd.mutate({
      kind: "ask",
      assignee_account_id: assigneeId,
      text: trimmed,
      due_on: dueOn || undefined,
    });
  };

  return (
    <div className={m.section}>
      <CommandError error={todoCmd.error} />

      <section className={m.section}>
        <h3 className={m.sectionTitle}>{t("notificationCenter.myTodos")}</h3>
        <Form className={m.inlineForm} noValidate onSubmit={onCreateTodo}>
          <TextInput
            type="text"
            className={m.input}
            value={todoText}
            maxLength={500}
            aria-label={t("notificationCenter.addTodoLabel")}
            placeholder={t("notificationCenter.addTodoPlaceholder")}
            onChange={e => setTodoText(e.target.value)}
          />
          <Button size="sm" type="submit" disabled={todoCmd.isPending || !todoText.trim()}>
            {t("notificationCenter.addTodoSubmit")}
          </Button>
        </Form>
        {myTodos.isPending ? (
          <div role="status" className={m.status}>{t("common.loading")}</div>
        ) : todoRows.length === 0 ? (
          <div className={m.status}>{t("notificationCenter.noTodos")}</div>
        ) : (
          <ul className={m.list}>
            {todoRows.slice(0, 10).map(item => {
              const locked = Boolean(item.assigned_by_user_id && (item.done || item.returned_at));
              const canReturn = Boolean(item.assigned_by_user_id && !item.done && !item.returned_at);
              return (
                <li key={item.id} className={m.item}>
                  <div className={m.itemMain}>
                    <div className={item.done ? `${m.itemText} ${m.itemDone}` : m.itemText}>{item.text}</div>
                    {item.due_on ? (
                      <div className={m.meta}>{t("notificationCenter.dueBadge", { date: item.due_on })}</div>
                    ) : null}
                    {returningId === item.id ? (
                      <Form
                        className={m.inlineForm}
                        noValidate
                        onSubmit={() => {
                          const trimmed = returnNote.trim();
                          if (!trimmed || todoCmd.isPending) return;
                          todoCmd.mutate({ kind: "return", id: item.id, note: trimmed });
                        }}
                      >
                        <TextInput
                          type="text"
                          className={m.input}
                          value={returnNote}
                          maxLength={200}
                          aria-label={t("notificationCenter.returnNoteLabel")}
                          placeholder={t("notificationCenter.returnNotePlaceholder")}
                          onChange={e => setReturnNote(e.target.value)}
                        />
                        <Button size="sm" type="submit" disabled={todoCmd.isPending || !returnNote.trim()}>
                          {t("notificationCenter.returnConfirm")}
                        </Button>
                      </Form>
                    ) : null}
                  </div>
                  {canReturn ? (
                    <Button
                      size="sm"
                      disabled={todoCmd.isPending}
                      onClick={() => { setReturningId(returningId === item.id ? null : item.id); setReturnNote(""); }}
                    >
                      {t("notificationCenter.returnAction")}
                    </Button>
                  ) : null}
                  <Button
                    size="sm"
                    disabled={todoCmd.isPending || locked}
                    onClick={() => todoCmd.mutate({ kind: "done", id: item.id, done: !item.done })}
                  >
                    {t(item.done ? "notificationCenter.markUndone" : "notificationCenter.markDone")}
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <section className={m.section}>
        <h3 className={m.sectionTitle}>{t("notificationCenter.askColleague")}</h3>
        {assignForbidden ? (
          <div className={m.status}>{t("notificationCenter.askUnavailable")}</div>
        ) : assignees.isPending ? (
          <div role="status" className={m.status}>{t("common.loading")}</div>
        ) : assigneeRows.length === 0 ? (
          <div className={m.status}>{t("notificationCenter.noAssignees")}</div>
        ) : (
          <Form className={m.form} noValidate onSubmit={onAskColleague}>
            <div className={m.fieldRow}>
              <SelectInput
                className={m.select}
                value={assigneeId}
                aria-label={t("notificationCenter.assignee")}
                onChange={e => { setAssigneeId(e.target.value); setSentNotice(false); }}
              >
                <option value="">{t("notificationCenter.assigneePlaceholder")}</option>
                {assigneeRows.map(colleague => (
                  <option key={colleague.account_id} value={colleague.account_id}>
                    {colleague.display_name}
                  </option>
                ))}
              </SelectInput>
              <DateInput
                className={m.input}
                value={dueOn}
                label={t("notificationCenter.dueOn")}
                onChange={setDueOn}
                onInvalid={setDueInvalid}
              />
            </div>
            <div className={m.inlineForm}>
              <TextInput
                type="text"
                className={m.input}
                value={requestText}
                maxLength={500}
                aria-label={t("notificationCenter.requestText")}
                placeholder={t("notificationCenter.requestPlaceholder")}
                onChange={e => { setRequestText(e.target.value); setSentNotice(false); }}
              />
              <Button
                size="sm"
                type="submit"
                variant="primary"
                disabled={todoCmd.isPending || dueInvalid || !assigneeId || !requestText.trim()}
              >
                <Send size={12} aria-hidden="true" />
                {t("notificationCenter.sendRequest")}
              </Button>
            </div>
            {sentNotice ? <div role="status" className={m.status}>{t("notificationCenter.requestSent")}</div> : null}
          </Form>
        )}
      </section>

      <section className={m.section}>
        <h3 className={m.sectionTitle}>{t("notificationCenter.sentRequests")}</h3>
        {sentRequests.isPending ? (
          <div role="status" className={m.status}>{t("common.loading")}</div>
        ) : requestRows.length === 0 ? (
          <div className={m.status}>{t("notificationCenter.noRequests")}</div>
        ) : (
          <ul className={m.list}>
            {requestRows.slice(0, 8).map(item => (
              <li key={item.id} className={m.item}>
                <div className={m.itemMain}>
                  <div className={item.done ? `${m.itemText} ${m.itemDone}` : m.itemText}>{item.text}</div>
                  <div className={`${m.meta} muted t-xs`}>
                    <Chip tone={item.done ? "ok" : item.returned_at ? "warn" : undefined}>
                      {t(item.done ? "notificationCenter.done" : item.returned_at ? "notificationCenter.returned" : "notificationCenter.open")}
                    </Chip>
                    {item.due_on ? <bdi>{t("notificationCenter.dueBadge", { date: item.due_on })}</bdi> : null}
                    {item.return_note ? <bdi>{item.return_note}</bdi> : null}
                  </div>
                </div>
                {!item.done ? (
                  <Button
                    size="sm"
                    disabled={todoCmd.isPending}
                    onClick={() => todoCmd.mutate({ kind: "withdraw", id: item.id })}
                  >
                    {t("notificationCenter.withdraw")}
                  </Button>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
