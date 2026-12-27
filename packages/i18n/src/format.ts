// Display formats are fixed to the app language and Korean business time, never the browser locale.
import { i18n, INTL_LOCALE, t, type DateStyle, type Locale } from "./index";

export { fmtNumber } from "./index";

const TZ = "Asia/Seoul";
type Formatters = {
  date: Intl.DateTimeFormat;
  weekdayShort: Intl.DateTimeFormat;
  weekdayLong: Intl.DateTimeFormat;
  dateTime: Intl.DateTimeFormat;
  time: Intl.DateTimeFormat;
  month: Intl.DateTimeFormat;
  monthShort: Intl.DateTimeFormat;
  monthName: Intl.DateTimeFormat;
};
const cache = new Map<Locale, Formatters>();
const fmt = () => {
  const locale = i18n.locale;
  let f = cache.get(locale);
  if (!f) {
    const tag = INTL_LOCALE[locale];
    cache.set(
      locale,
      (f = {
        date: new Intl.DateTimeFormat(tag, { timeZone: TZ, year: "numeric", month: "2-digit", day: "2-digit" }),
        weekdayShort: new Intl.DateTimeFormat(tag, { timeZone: TZ, weekday: "short" }),
        weekdayLong: new Intl.DateTimeFormat(tag, { timeZone: TZ, weekday: "long" }),
        dateTime: new Intl.DateTimeFormat(tag, { timeZone: TZ, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
        time: new Intl.DateTimeFormat(tag, { timeZone: TZ, hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
        month: new Intl.DateTimeFormat(tag, { timeZone: "UTC", year: "numeric", month: "long" }),
        monthShort: new Intl.DateTimeFormat(tag, { timeZone: "UTC", year: "numeric", month: "short" }),
        monthName: new Intl.DateTimeFormat(tag, { timeZone: "UTC", month: "long" }),
      }),
    );
  }
  return f;
};

const dateOnly = (value: string): Date | null => {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!m) return null;
  const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const check = new Date(Date.UTC(year, month - 1, day));
  if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) return null;
  // Noon: Korea's clock stood half an hour back in some years, where midnight at +09:00 is still the day before.
  return new Date(`${value}T12:00:00+09:00`);
};

/** Parse an RFC 3339 backend timestamp. */
export function parseTimestamp(v: unknown): Date | null {
  if (typeof v !== "string") return null;
  const d = new Date(v);
  return Number.isNaN(d.getTime()) ? null : d;
}

type DateFormatOptions = { weekday?: "short" | "long"; style?: DateStyle };
const isoDay = (d: Date) => {
  const p = Object.fromEntries(fmt().date.formatToParts(d).map(({ type, value }) => [type, value]));
  return `${p.year}-${p.month}-${p.day}`;
};

/**
 * A business date as YYYY. MM. DD. in Korean or a localized English date, or as YYYY-MM-DD in the ISO day style,
 * optionally with its weekday. The style is the screen style's unless `style` names one (a printed paper does).
 */
export function fmtDate(v: unknown, options: DateFormatOptions = {}) {
  const d = typeof v === "string" ? (/^\d{4}-\d{2}-\d{2}$/.test(v) ? dateOnly(v) : parseTimestamp(v)) : null;
  if (!d) return "—";
  const date = (options.style ?? i18n.dateStyle()) === "iso" ? isoDay(d) : fmt().date.format(d);
  if (!options.weekday) return date;
  const weekday = (options.weekday === "long" ? fmt().weekdayLong : fmt().weekdayShort).format(d);
  return i18n.locale === "ko" ? `${date} (${weekday})` : `${weekday}, ${date}`;
}

/** A month label with its year, for a YYYY-MM business month; `name` is the month alone. */
export function fmtMonth(v: unknown, style: "long" | "short" | "name" = "long") {
  if (typeof v !== "string" || !/^\d{4}-\d{2}$/.test(v)) return "—";
  if (Number(v.slice(5, 7)) < 1 || Number(v.slice(5, 7)) > 12) return "—";
  const d = new Date(`${v}-15T00:00:00Z`);
  return (style === "short" ? fmt().monthShort : style === "name" ? fmt().monthName : fmt().month).format(d);
}

/** A weekday label for a business date. */
export function fmtWeekday(v: unknown, style: "short" | "long" = "short") {
  const d = typeof v === "string" ? dateOnly(v) : null;
  return d ? (style === "long" ? fmt().weekdayLong : fmt().weekdayShort).format(d) : "—";
}

/** The keyboard format of a date field, independent of the browser's language. */
export function fmtDateInput(v: unknown) {
  if (typeof v !== "string" || !dateOnly(v)) return "";
  const [year, month, day] = v.split("-");
  return i18n.locale === "ko" ? `${year}. ${month}. ${day}.` : `${month}/${day}/${year}`;
}

/** A compact month-day and short weekday display (e.g. `MM-DD (weekday)` in Korean), or `""` when invalid. */
export function fmtDateShortWeekday(v: unknown) {
  const d = typeof v === "string" ? dateOnly(v) : null;
  if (!d) return "";
  const [, month, day] = (v as string).split("-");
  const weekday = fmt().weekdayShort.format(d);
  return i18n.locale === "ko" ? `${month}-${day} (${weekday})` : `${weekday}, ${month}/${day}`;
}

/** A timestamp in Korean business time; every display includes the KST zone label. */
export function fmtDateTime(v: unknown) {
  const d = parseTimestamp(v);
  return d ? `${fmt().dateTime.format(d)} KST` : "—";
}

/** A clock time (HH:MM KST) in Korean business time for live staleness labels. */
export function fmtTimeKst(v: unknown) {
  const d = typeof v === "number" && Number.isFinite(v) ? new Date(v) : parseTimestamp(v);
  return d && Number.isFinite(d.getTime()) ? `${fmt().time.format(d)} KST` : "—";
}

/** A clock time (HH:MM, Korean business time) beside a day that is already said, such as a row under its day's heading. */
export function fmtClock(v: unknown) {
  const d = parseTimestamp(v);
  return d ? fmt().time.format(d) : "—";
}

/** A recorded moment as its business day and the clock on it, where a list would repeat the zone on every line. */
export const fmtDayClock = (v: unknown) => (parseTimestamp(v) ? `${fmtDate(v)} ${fmtClock(v)}` : "—");

/** A record's time as a history rail shows it: today's clock time, or the date of a record from an earlier Korean day. */
export function fmtRecordTime(v: unknown, now = new Date()) {
  const d = parseTimestamp(v);
  if (!d) return "—";
  return isoDay(d) === isoDay(now) ? t("format.todayAt", { time: fmt().time.format(d) }) : fmtDate(v);
}

/** Compatibility export for callers owned by other lanes. */
export const fmtDateTimeShort = fmtDateTime;
/** Full record timestamp with the business time zone visible (fmtDateTime already carries KST). */
export const fmtZonedDateTime = fmtDateTime;

/** A duration of whole minutes as hours and minutes ("36 h 40 min"); never a decimal hour. */
export const fmtMinutes = (minutes: number | null | undefined) =>
  minutes == null || !Number.isSafeInteger(minutes) || minutes < 0
    ? t("format.notComputable")
    : t("format.hoursMinutes", { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
/**
 * Money arrives as a decimal string; never coerce a missing value to 0. The string goes to the formatter as it is
 * (Intl reads a string as an exact decimal), so no amount passes through a float on its way to the screen.
 */
export const fmtKrw = (v: string | null | undefined) =>
  v == null || v === "" ? t("format.notComputable") : t("format.krw", { amount: v });
