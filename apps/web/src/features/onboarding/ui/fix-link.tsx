import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { codeText } from "../../../lib/code-text";
import { buttonClass } from "../../../ui/button/button-class";
import { fixFor } from "../domain/rail";

/** The server's remedy as a link to where it is fixed; a remedy with no screen renders nothing (its text says why). */
export function FixLink({ code, primary = false, sm = false }: { code: string | null | undefined; primary?: boolean; sm?: boolean }) {
  const fix = fixFor(code);
  if (!fix || !code) return null;
  return (
    <Link to={fix.to} search={fix.search ?? {}} className={buttonClass(primary ? "primary" : undefined, sm ? { size: "sm" } : undefined)}>
      {codeText(`setup.fix.${code}`, t("setup.fix.open"))}
    </Link>
  );
}
