import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { placeRefusalText } from "../present";
import type { Held } from "./use-place-people";
import u from "./unplaced-extra.module.css";

/**
 * A placement the server would refuse in part (r3:hire-03): nothing was written; each refused person is named with
 * the reason and the way to fix them (their card), and the rest can be placed on their own, or the user cancels and
 * keeps the batch whole.
 */
export function UnplacedRefused({ held, place, pending, onRest, onCancel, consoleMode = false }: { held: Held; place: string; pending: boolean; onRest: () => void; onCancel: () => void; consoleMode?: boolean }) {
  const n = held.refused.length;
  return (
    <div className={consoleMode ? u.inlineDock : u.dock}>
      <Banner
        tone="warn"
        live="assertive"
        title={t("unplaced.refused.title", { n, total: n + held.rest.length, place })}
        actions={
          <>
            <Button onClick={onCancel}>{t("unplaced.refused.cancel")}</Button>
            {held.rest.length > 0 && <Button variant="primary" disabled={pending} onClick={onRest}>{t("unplaced.refused.rest", { n: held.rest.length })}</Button>}
          </>
        }
      >
        <p>{t("unplaced.refused.note")}</p>
        <ul className={u.refused} aria-label={t("unplaced.refused.list", { n })}>
          {held.refused.map((r) => (
            <li key={r.person.id}>
              <b>{r.person.name}</b>
              {r.person.employee_number && <span className="num"> {r.person.employee_number}</span>}
              <span> · {placeRefusalText(r.code, held.fromHire)}</span>
              <Link to="/people/$id" params={{ id: r.person.id }} search={{}} className={buttonClass("ghost")}>{t("unplaced.refused.fix")}</Link>
            </li>
          ))}
        </ul>
      </Banner>
    </div>
  );
}
