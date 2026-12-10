// SPDX-License-Identifier: LicenseRef-Proprietary
import { useContext, type ReactNode } from "react";
import { t } from "@console/i18n";
import { InboxRead } from "./ui/inbox-read";
import { InboxReadContext } from "./ui/use-inbox-read";
import { WorklistConsole, type WorklistConsoleProps } from "./ui/worklist-console";

type HomeProps = Pick<
  WorklistConsoleProps,
  "setup" | "setupPending" | "action" | "inlineRowAction" | "recordBody" | "recordFooter" | "orgNeed" | "canOrgStructure"
> & { receipt?: ReactNode };

export function Home({
  receipt,
  inlineRowAction,
  recordBody,
  recordFooter,
  orgNeed,
  canOrgStructure,
  ...props
}: HomeProps = {}) {
  const read = useContext(InboxReadContext);
  const content = (
    <WorklistConsole
      mode="home"
      title={t("home.inbox.title")}
      titleId="home-title"
      setup={props.setup}
      setupPending={props.setupPending}
      receipt={receipt}
      action={props.action}
      inlineRowAction={inlineRowAction}
      recordBody={recordBody}
      recordFooter={recordFooter}
      orgNeed={orgNeed}
      canOrgStructure={canOrgStructure}
    />
  );
  return read ? content : <InboxRead preview>{content}</InboxRead>;
}
