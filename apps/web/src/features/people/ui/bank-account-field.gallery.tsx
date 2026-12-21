// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { BankAccountRow } from "./bank-account-field";

const read = <T,>(data: T | undefined, error: unknown = null) => ({ isPending: false, error, data, refetch: () => {} });
const account = {
  bank_code: "088", bank_name: "Synthetic Bank", account_last4: "6789", holder_name: "Kim Synthetic",
  source: "HR", recorded_at: "2026-12-01T00:00:00Z", confirmed_at: null,
};

/** The salary account row: none on file, HR's unconfirmed entry as a second holder sees it, the employee's confirmed one, read only. */
export default function BankAccountGallery() {
  return <section id="gallery-bank-account"><h2>{t("identifiers.bank.field")}</h2>
    <BankAccountRow employeeId="gallery-none" who="Kim Synthetic" q={read({ employee_id: "gallery-none", account: null, can_edit: true, can_confirm: false })} />
    <BankAccountRow employeeId="gallery-hr" who="Kim Synthetic" q={read({ employee_id: "gallery-hr", account, can_edit: true, can_confirm: true })} />
    <BankAccountRow employeeId="gallery-self" who="Kim Synthetic" q={read({ employee_id: "gallery-self", account: { ...account, source: "SELF", confirmed_at: "2026-12-02T00:00:00Z" }, can_edit: false, can_confirm: false })} />
  </section>;
}
