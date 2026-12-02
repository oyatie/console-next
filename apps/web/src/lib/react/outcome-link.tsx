import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
export function OutcomeLink({id, className}:{id?:string|null; className?: string}) {
  return id ? <Link className={className} to="/requests/$id" params={{id}}>{t("requestOutcome.open")}</Link> : null;
}
