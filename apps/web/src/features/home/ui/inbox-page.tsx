// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useQuery } from "@tanstack/react-query";
import { useLiveHold } from "../../../lib/live/hold";
import { freshOnOpen } from "../../../lib/query";
import { useTabSearch } from "../../../lib/react/use-tab-search";
import { meQuery } from "../api";
import { inboxReadFilter, inboxView, INBOX_VIEWS, type InboxView } from "../domain/inbox-filter";
import type { RowAction } from "./grouped-queue";
import { InboxRead } from "./inbox-read";
import { useInboxRead } from "./use-inbox-read";
import { WorklistConsole, type WorklistConsoleProps } from "./worklist-console";

type ConsoleSlots = Pick<
  WorklistConsoleProps,
  "inlineRowAction" | "recordBody" | "recordFooter" | "orgNeed" | "canOrgStructure"
>;

export function InboxPage({ action, ...slots }: { action?: RowAction } & ConsoleSlots) {
  const tab = useTabSearch(INBOX_VIEWS.map(id => ({ id })));
  const view = inboxView(tab.selected);
  return (
    <InboxRead filter={inboxReadFilter(view)}>
      <InboxContent view={view} action={action} {...slots} />
    </InboxRead>
  );
}

function InboxContent({ view, action, ...slots }: { view: InboxView; action?: RowAction } & ConsoleSlots) {
  const me = freshOnOpen(useQuery({ ...meQuery, refetchOnMount: "always" }));
  const { inbox } = useInboxRead();
  useLiveHold(!me.isPending && !!inbox.data?.pages.some(page => page.items.length > 0), true);
  return (
    <WorklistConsole
      mode="inbox"
      view={view}
      meRead={me}
      title={t("home.inbox.title")}
      titleId="inbox-title"
      setupPhase={me.data?.tenant?.phase === "SETUP"}
      action={action}
      {...slots}
    />
  );
}
