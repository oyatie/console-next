// SPDX-License-Identifier: LicenseRef-Proprietary
import { categoryLabel } from "../present";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Check, X } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button, IconButton } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import {
  changeNotification,
  itemsPath,
  notificationsQuery,
  unreadCountPath,
} from "../api";
import { noticeText } from "../../../lib/notice-text";
import m from "./bell-drawer.module.css";

export function BellDrawer({ onClose }: { onClose: () => void }) {
  const centerEnabled = useReleaseToggle("notification-center");
  const unreadList = useQuery(notificationsQuery(true));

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

      <div className={m.body}>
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
                    <div className={m.itemText}>{noticeText(item.text)}</div>
                    <div className={`${m.meta} muted t-xs`}>
                      <Chip>{categoryLabel(item.category)}</Chip>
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
      </div>

      {centerEnabled ? (
        <div className={m.foot}>
          <Link to="/notifications" className={m.centerLink} onClick={onClose}>
            {t("notificationCenter.openCenter")}
          </Link>
        </div>
      ) : null}
    </div>
  );
}
