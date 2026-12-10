<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Date range picker

`DateRangePicker` enters a start and end ISO date pair (`YYYY-MM-DD`) built on `DateInput`, with explicit endpoint
labels, built-in `end >= start` validation, and an optional quick-presets bar.

It lives in `apps/web/src/ui/date-range`: `DateRangePicker` in `date-range-picker.tsx`, pure range helpers in
`date-range-utils.ts`, and styles in `date-range-picker.module.css`.

## When to use it, and when not

| Use it for | Do not use it for |
|---|---|
| Any start-and-end business date span in forms or filters. | A single effective date (`DateField` / `DateInput` in `ui/date`). |
| Date filters with quick presets (current month, quarter). | Clock times without calendar dates (`TimeField`). |

## Anatomy

- `<fieldset>` with `<legend>` carrying `label` and optional `Marker` (`required !== null`).
- Optional `<div role="group">` of quick-pick preset buttons (`aria-pressed`).
- Wrapping endpoint row holding a `<label htmlFor>` + `DateInput` for `start`, a decorative `–` separator
  (`aria-hidden="true"`), and a `<label htmlFor>` + `DateInput` for `end`.
- Optional hint `<p>` and error `<p>` (`role="alert"` when triggered by a reversed range).

## Looks and sizes

- Reuses `DateInput`'s control box (`--field-h`) and lazy-loaded calendar popover without adding bundle bloat.
- Preset buttons match `--target` minimum height with `--control-border` border and `--primary-soft` active fill.

## States

- **Valid range:** Both endpoints format via `DateInput` with no range alert.
- **Reversed range (`end < start`):** Sets `aria-invalid="true"` on the end input, links both inputs via
  `aria-describedby`, and renders an alert message (`rangeError` or `uiDate.outOfRange`).
- **Disabled:** Natively disables the enclosing `<fieldset>`, both `DateInput`s, and all preset buttons.
- **Forced colours (`@media (forced-colors: active)`):** Preset buttons use `ButtonBorder`, `Canvas`, `ButtonText`,
  `Highlight`, `HighlightText`, and `GrayText`.

## Keyboard

| Key | Where | What it does |
|---|---|---|
| Tab, Shift+Tab | Group | Moves through presets, start input + calendar button, and end input + calendar button. |
| Enter, Space | Preset button | Applies the preset range unless `aria-disabled="true"`. |
| Typing / Enter / Calendar keys | Start or end `DateInput` | Standard `DateInput` keyboard and calendar navigation. |

## Accessibility contract

- **Grouping:** `<fieldset>` named by `<legend>`.
- **Inputs:** Explicit `<label htmlFor>` association on both `start` and `end` inputs, sharing `aria-describedby` for
  hint and range error lines.
- **Alerts:** Reversed-range errors render with `role="alert"` and `aria-invalid="true"`.

## Phone behaviour at 390 px

The endpoint row wraps cleanly (`flex-wrap: wrap`) when viewport width is narrow; each endpoint keeps a readable
minimum width (`calc(var(--space-6) * 4)`).

## Copy rules

- Reuses `uiDate.presets` and `uiDate.outOfRange` from `@console/i18n`, plus `Marker` copy from `Field`.
- Callers provide localized `label`, `startLabel`, `endLabel`, preset labels, and optional `rangeError`.

## Props

<!-- ds:props apps/web/src/ui/date-range/date-range-picker.tsx -->

### DateRangePicker

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `endLabel` | yes | `string` |  | Accessible label for the end date input. |
| `label` | yes | `ReactNode` |  | Group legend describing the date range. |
| `onChange` | yes | `(range: DateRange) => void` |  | Emits the updated ISO date pair. |
| `required` | yes | `boolean \| null` |  | Required marker behavior (`null` omits the marker for filter bars). |
| `startLabel` | yes | `string` |  | Accessible label for the start date input. |
| `value` | yes | `DateRange` |  | Current ISO date pair (`YYYY-MM-DD` or `""`). |
| `className` | no | `string` |  | Optional container class name. |
| `disabled` | no | `boolean` | `false` | Disables both date inputs and all quick-pick presets. |
| `error` | no | `ReactNode` |  | Caller-supplied validation error. |
| `hint` | no | `ReactNode` |  | Optional supplementary helper line. |
| `max` | no | `string` |  | Latest allowed ISO date. |
| `min` | no | `string` |  | Earliest allowed ISO date. |
| `onInvalid` | no | `(invalid: boolean) => void` |  | Notifies the caller when either endpoint or the ordering (`end >= start`) is invalid. |
| `presets` | no | `readonly DateRangePreset[]` |  | Optional quick-pick range presets. |
| `rangeError` | no | `ReactNode` |  | Custom error shown when `end < start`; defaults to `uiDate.outOfRange`. |
| `today` | no | `string` | `todayKst()` | Reference business date for opening an empty calendar. |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/date-range/date-range-picker.module.css -->

| Token | Read by |
| --- | --- |
| `--control-border` | `border` |
| `--danger-tx` | `color` |
| `--field-h` | `height` |
| `--fw-medium` | `font-weight` |
| `--fw-semibold` | `font-weight` |
| `--ink` | `color` |
| `--muted` | `background` |
| `--primary` | `border-color`, `color`, `outline` |
| `--primary-soft` | `background` |
| `--radius` | `border-radius` |
| `--space-1` | `gap`, `margin-bottom` |
| `--space-2` | `gap`, `padding` |
| `--space-6` | `min-width` |
| `--space-half` | `gap` |
| `--steel` | `color` |
| `--surface` | `background` |
| `--target` | `min-height` |
| `--text-sm` | `font-size` |
| `--text-xs` | `font-size` |

<!-- /ds:tokens -->
