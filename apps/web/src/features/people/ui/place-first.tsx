// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { supportReferenceFromError } from "../../../lib/support-reference";
import { BlockedPanel } from "../../../ui/blocker/blocked-panel";
import { buttonClass } from "../../../ui/button/button-class";
import { useCanPlace } from "./use-can-place";

/** The way on for somebody without a legal entity: to the unplaced people, or to one's own rights for whoever may not open them. */
export function PlaceLink({ can, primary }: { can: boolean; primary?: boolean }) {
  const look = buttonClass(primary ? "primary" : undefined);
  return can ? <Link to="/people/unplaced" className={look}>{t("groupTransfer.blocked.unplaced.do")}</Link>
    : <Link to="/account" className={look}>{t("groupTransfer.blocked.scoped.do")}</Link>;
}

/** Nobody is moved who has no legal entity: they are placed first. */
export function PlaceFirst({ error }: { error: unknown }) {
  const can = useCanPlace();
  return (
    <BlockedPanel domain="hr" supportRef={supportReferenceFromError(error)} kind="route" title={t("groupTransfer.refused.employee_unassigned")} code="employee_unassigned"
      unblockers={[{ name: t(can ? "lifecycle.blocker.you" : "people.placement.who") }]} actions={<PlaceLink can={can} />}>
      {t("groupTransfer.refused.employee_unassigned.why")}
    </BlockedPanel>
  );
}
