import { useEffect, useState } from "react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { onRecordChange, type RecordChange } from "../../lib/live/live";
import { StatusDock } from "../status-dock/status-dock";
import s from "./live.module.css";

/**
 * FE-RT-6: says so when a record on screen was changed by someone else. The screen already shows the new content
 * (the stream re-read it); what the user is typing lives in the form's own draft, which a re-read never replaces,
 * and a save over the change still meets the server's 409 conflict view. The shell keys it by route, so a
 * navigation clears it; so does dismiss. A record that the address (`href`) names keeps it for as long as it is named:
 * through its tabs, since recording an act changes the tab by itself, and until its pane beside a list is closed. One
 * the address does not name goes with its tab and is back with it.
 */
export function ChangeNotice({ href = "", tab }: { href?: string; tab?: string }) {
  const [change, setChange] = useState<(RecordChange & { tab?: string; named: boolean }) | null>(null);
  // A change held behind a notice is not on screen yet, so this would say otherwise; the held notice offers it.
  useEffect(() => onRecordChange((c) => { if (!c.held) setChange({ ...c, tab, named: href.includes(c.id) }); }), [href, tab]);
  if (!change || (change.named ? !href.includes(change.id) : change.tab !== tab)) return null;
  return (
    <StatusDock><div className={`notice ${s.notice}`} role="status">
      <span>{t("live.notice.changed_elsewhere", { time: fmtDateTime(change.at) })}</span>
      <button className="btn btn--ghost" onClick={() => setChange(null)}>{t("live.notice.dismiss")}</button>
    </div></StatusDock>
  );
}
