// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { Navigate, useLocation } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { lastDay } from "../lib/last-day";
import { useFormerUntil } from "../lib/react/former";
import { Ahead, part } from "../lib/react/part";
import { LogoutButton } from "../shell/frame/controls";
import { Button } from "../ui/button/button";
import s from "./former-shell.module.css";

const Certificates = part(() => import("../features/account/ui/me-certificates-sheet").then((m) => m.MeCertificatesSheet));
const ahead = [Certificates.ahead];

/** Somebody who has left: their pay slips below, their certificates and the way out above. No menu, no search, no company. */
export function FormerShell({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<boolean>();
  // A cold start draws before the route guard has met this session.
  const home = useLocation({ select: location => location.pathname === "/payslips" });
  const until = useFormerUntil();
  return (
    <div className={s.root}>
      <header className={s.bar}>
        {until && <span className="t-sm muted">{t("accounts.papers")} <bdi className="num">{t("accounts.papers.until", { date: lastDay(until * 1000) })}</bdi></span>}
        {open !== undefined && <Certificates open={open} employmentStatus="EXITED" onClose={() => setOpen(false)}
          frame={<span role="status" className="t-sm muted">{t("common.loading")}</span>} />}
        <Button onClick={() => setOpen(true)}>{t("account.certificates.title")}</Button>
        <LogoutButton />
      </header>
      {home ? children : <Navigate to="/payslips" replace />}
      <Ahead of={ahead} />
    </div>
  );
}
