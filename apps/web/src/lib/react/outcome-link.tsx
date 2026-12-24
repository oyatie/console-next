import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
export function OutcomeLink({id, className}:{id?:string|null; className?: string}) {
  // What became of a request is the way to finish it, so a page holding unsaved input lets it through.
  return id ? <Link ignoreBlocker className={className} to="/requests/$id" params={{id}}>{t("requestOutcome.open")}</Link> : null;
}
