<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Period stepper

`PeriodStepper` steps a controlled business period (`day`, `week`, `month`, or `year`) backward, forward, or back to the current period, and opens a picker for any other, without owning URL or dirty-form state.

It lives in `apps/web/src/ui/period-stepper/period-stepper.tsx`, with styles in `period-stepper.module.css` and barrel exports in `index.ts`.

## When to use it, and when not

Use it in a command strip, toolbar, or mobile statement bar where a page shows one day, week, month, or year at a time.

| Do not use it for | Use instead |
|---|---|
| A date that is part of what a form saves, or a date range | [`DateField`](date.md). |
| Stepping through an approval chain | [`ChainStepper`](chain-stepper.md). |
| Switching between named page views or tabs | View tabs or [`ModuleNavBar`](module-nav.md). |

## Anatomy

| Part | Element | Purpose |
|---|---|---|
| Group | `<div role="group">` | Pairs the stepper cluster and optional quick-jump button under `aria-label`. |
| Cluster | `<div>` (`data-variant`) | Holds the previous button, period reading, and next button. |
| Step buttons | `IconButton` (`size="sm"`) | Steps backward (`ChevronLeft`) or forward (`ChevronRight`) by one unit. |
| Period | `<button>` with `<strong>` | Tabular-numeral formatted period string (`fmtDate`, `fmtMonth`, or year format). A press opens the picker under it. |
| Picker | Popover with a dialog | Day and week: a field that takes a typed date, and the calendar. Month: the twelve months, with arrows for the year. Year: twelve years. |
| Date field | the `field` prop | Takes the period's place where a person goes to a day many steps away. Pass a [`DateInput`](date.md) with `displayFormat="weekday"`, loaded with `lazy`: the period holds its place until then. |
| Jump button | `Button` (`size="sm"`, `variant="ghost"`) | Optional quick-jump to today / this week / this month / this year when `showCurrent` is true. |

## Looks and sizes

- `variant="plain"` (default): ghost chevron icon buttons flanking the tabular reading, matching inline statement toolbars (`390/payslip`) and classic attendance strips.
- `variant="boxed"`: unified bordered control (`1px solid var(--control-border)` outer frame with `1px solid var(--border)` inner vertical dividers) sized to `--target` (`24px` in Console desktop, `44px` on phone, `32px` in baseline).
- `showCurrent`: defaults to `true` for attendance toolbars; set `showCurrent={false}` on compact Console command strips (`1440/attendance`, `1440/payroll`) and phone statement headers (`390/payslip`).

## States

Rest, hover, and `:focus-visible` states are inherited from `Button` and `IconButton`. In `boxed` mode, `:focus-visible` uses a negative `outline-offset` so the focus ring stays crisp inside the bordered frame. With `min` or `max` the arrow at the limit is disabled, and the picker offers nothing past it. The picker, and the calendar in it, load when they are first wanted; until then a skeleton stands in their place. The typed field works without the calendar. A typed date that does not exist or lies outside the limits says so under the field.

## Keyboard

Each chevron `IconButton`, the period, and the optional quick-jump `Button` are native `<button>` elements, operated via `Tab`, `Enter`, and `Space`.

In the open picker:
- Day and week: the field has the focus with its text selected, so a typed date replaces it (`20241204`, `2024-12-04` and `2024. 12. 4.` alike) and `Enter` takes it. With a touch keyboard the calendar has the focus instead, so nothing covers it.
- Month and year: the one shown has the focus.
- `Escape` closes it and changes nothing. The focus returns to the period.

## Accessibility contract

| Part | Role | Accessible name | Also exposed |
|---|---|---|---|
| Root | `group` | `label` prop, defaulting to `attendance.period.label`. | None. |
| Period | `button` | The period as shown. | `aria-expanded`, `aria-haspopup="dialog"`. |
| Picker | `dialog` | The name of the group. | In a month or year picker the one shown is `aria-pressed`, the current one `aria-current="date"`. |
| Step buttons | `button` | Unit-specific prev/next label from `@console/i18n`. | Tooltip via `title`. |
| Jump button | `button` | Unit-specific current-period label (`uiDate.today` or `attendance.period.*`). | None. |

WCAG 2.2 criteria:
- 1.3.1 Info and Relationships: `role="group"` groups the controls with a shared label.
- 2.1.1 Keyboard & 2.4.7 Focus Visible: native buttons with visible `:focus-visible` outlines.
- 2.5.8 Target Size: `--target` (`24px` desktop, `44px` phone) meets minimum target size requirements.

## Phone behaviour at 390 px

In Console at `--phone`, `--target` steps up to `44px` for touch operation, and `.controls` wraps cleanly (`flex-wrap: wrap`) if `showCurrent` is enabled alongside a long `week` range.

## Copy rules

Built-in labels read existing catalog keys from `@console/i18n`:
- `attendance.period.label`
- `attendanceRecords.toolbar.prevDay`, `attendanceRecords.toolbar.nextDay`, `uiDate.today`
- `attendance.week.prev`, `attendance.week.next`, `attendance.period.thisWeek`
- `attendanceRecords.toolbar.prevMonth`, `attendanceRecords.toolbar.nextMonth`, `attendance.period.thisMonth`
- `uiDate.period.failed`, `uiDate.calendar.label`, `uiDate.placeholder`, `uiDate.outOfRange` and the problems of a typed date (`uiDate.bad.*`)
- `attendanceHolidays.year.prev`, `attendanceHolidays.year.next`, `attendanceHolidays.year`, `attendance.period.thisYear`

Dates are formatted via `fmtDate` and `fmtMonth` from `@console/i18n/format`.

## Props

<!-- ds:props apps/web/src/ui/period-stepper/period-stepper.tsx -->

### PeriodStepper

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `onChange` | yes | `(value: string) => void` |  | Called with the shifted or current ISO period string. |
| `unit` | yes | `"day" \| "month" \| "week" \| "year"` |  | Calendar granularity stepped by prev/next and current-period jump. |
| `value` | yes | `string` |  | Current business period (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`). |
| `field` | no | `ReactNode` |  | A date field in place of the reading, for a day many steps away. The reading stands there until its script has loaded. |
| `label` | no | `string` |  | Accessible group label override (defaults to `attendance.period.label`). |
| `max` | no | `string` |  | The latest period there is, in the form of `value`. |
| `min` | no | `string` |  | The oldest period there is, in the form of `value`: neither the arrows nor the picker go before it. |
| `showCurrent` | no | `boolean` | `true` | Show the quick-jump button (`today` / `this week` / `this month` / `this year`). |
| `variant` | no | `"boxed" \| "plain"` | `"plain"` | Visual chrome: `plain` (inline chevrons) or `boxed` (unified bordered control). |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/period-stepper/period-stepper.module.css -->

| Token | Read by |
| --- | --- |
| `--border` | `border`, `border-inline`, `border-left`, `border-right` |
| `--control-border` | `border` |
| `--fw-semibold` | `font-weight` |
| `--muted` | `background` |
| `--primary` | `outline` |
| `--radius` | `border-radius` |
| `--radius-lg` | `border-radius` |
| `--shadow-pop` | `box-shadow` |
| `--space-1` | `gap`, `padding` |
| `--space-2` | `padding`, `width` |
| `--space-3` | `max-width`, `padding`, `width` |
| `--space-6` | `min-width`, `width` |
| `--space-half` | `height`, `min-height` |
| `--surface` | `background` |
| `--target` | `height`, `min-height`, `width` |
| `--target-touch` | `width` |
| `--text-sm` | `font-size` |

<!-- /ds:tokens -->
