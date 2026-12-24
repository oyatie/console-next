// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { MASK } from "../../../reference/person/present";

const HIDE_PAY_KEY = "console.hidePay";

/** An amount as shown: a dash where the payslip states none, dots while amounts are hidden. */
export type ShowPay = (won: number | null, unit?: boolean) => ReactNode;

/** The reader's choice on this device to keep amounts off the screen, and every amount drawn by it. */
export function useHiddenPay() {
  const [hidden, setHidden] = useState(() => {
    try { return localStorage.getItem(HIDE_PAY_KEY) === "on"; } catch { return false; }
  });
  const pay: ShowPay = (won, unit) =>
    won === null ? "—"
      : hidden ? <><span aria-hidden="true">{MASK}</span><span className="sr-only">{t("payslip.desk.hidden")}</span></>
      : unit ? t("payslip.netAmount", { amount: fmtNumber(won) }) : fmtNumber(won);
  return {
    hidden,
    pay,
    /** A ledger line as shown. A hidden amount leaves the page, its machine-readable value included. */
    payLine: <R extends { amount: ReactNode; numericValue?: number }>(row: R): R =>
      hidden && row.numericValue !== undefined ? { ...row, amount: pay(row.numericValue), numericValue: undefined } : row,
    setHidden: (on: boolean) => {
      setHidden(on);
      try { if (on) localStorage.setItem(HIDE_PAY_KEY, "on"); else localStorage.removeItem(HIDE_PAY_KEY); } catch { return; /* the choice lasts until the page closes */ }
    },
  };
}
