// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Check, X } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, IconButton, ToggleButton } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import {
  changeNotification,
  itemsPath,
  notificationsQuery,
  unreadCountPath,
} from "../api";
import { BellTodosTab } from "./bell-todos-tab";
import m from "./bell-drawer.module.css";

type Tab = "notifications" | "todos";

export function BellDrawer({ onClose }: { onClose: () => void }) {
  const [tab, setTab] = useState<Tab>("notifications");
  const unreadList = useQuery({ ...notificationsQuery(true), enabled: tab === "notifications" });

  const notifyCmd = useCommand({
    run: changeNotification,
    invalidates: [itemsPath, unreadCountPath],
    settle: true,
  });

  const unreadRows = unreadList.data?.items ?? [];

  return (
    <div className={m.drawer}>
      <div className={m.head}>
        <h2 className={m.title}>{t("notificationCenter.drawerTitle")}</h2>
        <IconButton label={t("notificationCenter.close")} size="sm" onClick={onClose}>
          <X size={14} aria-hidden="true" />
        </IconButton>
      </div>

      <div className={m.tabs} role="group" aria-label={t("notificationCenter.drawerTitle")}>
        <ToggleButton
          size="sm"
          pressed={tab === "notifications"}
          onClick={() => setTab("notifications")}
        >
          {t("notificationCenter.tabNotifications")}
        </ToggleButton>
        <ToggleButton
          size="sm"
          pressed={tab === "todos"}
          onClick={() => setTab("todos")}
        >
          {t("notificationCenter.tabTodos")}
        </ToggleButton>
      </div>

      <div className={m.body}>
        {tab === "notifications" ? (
          <div className={m.section}>
            <div className={m.sectionHead}>
              <h3 className={m.sectionTitle}>{t("notificationCenter.onlyUnread")}</h3>
              {unreadRows.length > 0 ? (
                <Button
                  size="sm"
                  disabled={notifyCmd.isPending}
                  onClick={() => notifyCmd.mutate({ kind: "readAll" })}
                >
                  {t("notificationCenter.readAll")}
                </Button>
              ) : null}
            </div>
            <CommandError error={notifyCmd.error} />
            {unreadList.isPending ? (
              <div role="status" className={m.status}>{t("common.loading")}</div>
            ) : unreadList.isError ? (
              <div role="status" className={m.status}>{t("common.read.failedReason")}</div>
            ) : unreadRows.length === 0 ? (
              <div className={m.status}>{t("notificationCenter.noUnread")}</div>
            ) : (
              <ul className={m.list}>
                {unreadRows.map(item => (
                  <li key={item.id} className={m.item}>
                    <div className={m.itemMain}>
                      <div className={m.itemText}>{item.text}</div>
                      <div className={`${m.meta} muted t-xs`}>
                        <Chip>{item.category}</Chip>
                        <time dateTime={item.created_at}>{fmtDateTime(item.created_at)}</time>
                      </div>
                    </div>
                    <Button
                      size="sm"
                      disabled={notifyCmd.isPending}
                      onClick={() => notifyCmd.mutate({ kind: "read", id: item.id })}
                    >
                      <Check size={12} aria-hidden="true" />
                      {t("notificationCenter.markRead")}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : (
          <BellTodosTab />
        )}
      </div>

      <div className={m.foot}>
        <Link to="/notifications" className={m.centerLink} onClick={onClose}>
          {t("notificationCenter.openCenter")}
        </Link>
      </div>
    </div>
  );
}
