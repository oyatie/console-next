import { renderToStaticMarkup } from "react-dom/server";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { RegisterPage } from "../../../reference/statutory/api";
import { RecordRows } from "../../../ui/record/rows";

// The server's headers lead with the number and name; the seventh repeats the workplace the title already names.
const WORKPLACE = 6;
/** A number, date or telephone is never split over two lines; a period breaks after its "~". */
const whole = (text: string) => (/^[\w.~-]+$/.test(text) ? text.split(/(?<=~)/).map((part) => <bdi key={part} className="whole">{part}</bdi>) : text);

/** Only audited, scoped export rows become the standalone browser print document. */
export function registerPrintHtml(page: RegisterPage) {
  const title = `${t("statutory.register")} · ${page.workplace_name}`;
  return "<!doctype html>" + renderToStaticMarkup(<html lang="ko"><head>
    <meta charSet="utf-8" /><title>{title}</title><link rel="stylesheet" href="/statutory-register-print.css" />
  </head><body className="register"><h1 className="print-title">{title}</h1><div>{t("statutory.asOf")} <time dateTime={page.as_of}>{fmtDate(page.as_of, { style: "locale" })}</time></div>
    <RecordRows<RegisterPage["items"][number]> label={title} rows={page.items} rowId={(r) => r.employee_id}
      columns={page.headers.map((header, i) => ({ header, cell: (r: RegisterPage["items"][number]) => whole(r.cells[i] ?? "") })).filter((_, i) => i !== WORKPLACE)} />
  </body></html>);
}
