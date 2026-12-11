// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { TextArea } from "../../../ui/field/text-area";
import { itemCommentsQuery, meQuery, postItemComment, redactItemComment } from "../api";

/** Append-only record comments and composer for one action inbox item. */
export function InboxComments({ id }: { id: string }) {
  const me = useQuery(meQuery);
  const comments = useQuery({ ...itemCommentsQuery(id), retry: false });
  const [draft, setDraft] = useState("");
  const post = useCommand({
    run: (body: string, key: string) => postItemComment(id, body, key),
    invalidates: ["/api/v1/me/action-inbox"],
    announce: () => t("home.inbox.comments.posted"),
    onSuccess: () => setDraft(""),
  });
  const redact = useCommand({
    run: (commentId: string) => redactItemComment(id, commentId),
    invalidates: ["/api/v1/me/action-inbox"],
    announce: () => t("home.inbox.comments.redacted"),
  });

  const submit = () => {
    const trimmed = draft.trim();
    if (!trimmed || post.isPending) return;
    post.mutate(trimmed);
  };

  return (
    <section aria-labelledby="inbox-comments" className="stack">
      <h4 id="inbox-comments">{t("home.inbox.comments.title")}</h4>
      <QueryState q={comments} layout="list">
        {(data) => (
          <ol className="list-plain stack">
            {data.items.map((row) => (
              <li key={row.id} className="stack">
                <div className="row">
                  <strong>{row.author_name ?? t("home.inbox.activity.system")}</strong>
                  <time className="muted num t-xs" dateTime={row.created_at}>
                    {fmtDateTime(row.created_at)}
                  </time>
                  {!row.redacted_at && me.data?.id && row.author_id === me.data.id ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={redact.isPending}
                      onClick={() => redact.mutate(row.id)}
                    >
                      {t("home.inbox.comments.redact")}
                    </Button>
                  ) : null}
                </div>
                <bdi>{row.body}</bdi>
              </li>
            ))}
            {data.items.length === 0 ? <li className="muted">{t("home.inbox.comments.empty")}</li> : null}
          </ol>
        )}
      </QueryState>
      <div className="stack">
        <TextArea
          rows={2}
          maxLength={2000}
          aria-label={t("home.inbox.comments.inputLabel")}
          placeholder={t("home.inbox.comments.placeholder")}
          value={draft}
          onChange={(e) => setDraft(e.currentTarget.value)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
              e.preventDefault();
              submit();
            }
          }}
        />
        <div className="row">
          <Button
            size="sm"
            variant="primary"
            disabled={!draft.trim() || post.isPending}
            pending={post.isPending}
            onClick={submit}
          >
            {t("home.inbox.comments.submit")}
          </Button>
        </div>
        <CommandError error={post.error ?? redact.error} />
      </div>
    </section>
  );
}
