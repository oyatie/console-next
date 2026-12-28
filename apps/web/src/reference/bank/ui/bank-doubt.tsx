// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";
import { bankListQuery } from "../api";
import { bankFor } from "../domain/find";

/** Why the bank of a stored account needs a look; the code of a bank that was merged away names the one to ask for. */
export function BankDoubt({ doubt, code, className }: { doubt: "NAME_DIFFERS" | "UNKNOWN_CODE"; code: string; className?: string }) {
  const { data } = useQuery({ ...bankListQuery, retry: false, enabled: doubt === "UNKNOWN_CODE" });
  const bank = doubt === "UNKNOWN_CODE" ? bankFor(data?.items ?? [], code) : undefined;
  return (
    <Chip tone="danger" className={className}>
      {bank ? t("identifiers.bank.doubt.other", { code, bank: bank.label, now: bank.code }) : t(`identifiers.bank.doubt.${doubt}`, { code })}
    </Chip>
  );
}
