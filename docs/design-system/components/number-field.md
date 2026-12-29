<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Number field

`NumberField` is the shared numeric input for integers, decimals, and KRW amounts, replacing native
`<input type="number">` controls across the console. `MoneyField` wraps `NumberField` with integer KRW defaults.

The family lives in `apps/web/src/ui/number-field`: `NumberField` and `MoneyField` in `number-field.tsx`, pure parsing
and formatting helpers in `number-format.ts`, and styles in `number-field.module.css`.

## When to use it, and when not

| Component | Use it for |
|---|---|
| `NumberField` | Counts, durations, weights, percentages, ports (`useGrouping={false}`), years (`useGrouping={false}`), and decimal quantities (`variant="decimal"`). |
| `MoneyField` | Integer KRW amounts (`variant="money"`, `currency="KRW"`, zero floating-point drift). |

| Do not use it for | Use instead |
|---|---|
| Registration numbers, phone numbers, or formatted identifiers | `MaskedField` (`ui/masked-field`). |
| Clock times (`HH:MM`) | `TimeField` (`ui/time-field`). |
| Native `<input type="number">` | `NumberField` or `MoneyField`. |

## Anatomy

- Outer `.wrap` (`--field-h` high, `--control-border` border, `--radius` corners, `--surface` fill) holding optional
  `prefix` adornment (`aria-hidden="true"`), a `TextInput` (`type="text"`, `tabular-nums`, and
  `role="spinbutton"` unless it is money), and optional `unit` suffix (`aria-hidden="true"`).
- When `name` is supplied, a sibling `<input type="hidden" name={name}>` carries the ungrouped canonical numeric string
  so `FormData` reads clean numeric values without thousand-separator commas.

## Looks and sizes

- Matches `Field`'s control box height (`--field-h`), padding (`--space-3`), border (`--control-border`), and radius
  (`--radius`).
- Renders numerals with `font-variant-numeric: tabular-nums`.
- `align` defaults to `"end"` for `variant="money"` and `"start"` otherwise.

## States

- **At rest / blurred:** Formats valid values with locale thousand grouping (`fmtNumber`) when `useGrouping` is `true`,
  and leaves values ungrouped when `useGrouping` is `false`.
- **Focused / editing:** Displays the ungrouped canonical numeric text so cursor placement and editing never fight
  commas.
- **Invalid:** Sets `aria-invalid="true"` (from `Field` or caller), switches the wrapper border to `--danger-solid`,
  and synchronizes native `setCustomValidity` for `Form` / `reportValidity()`.
- **Disabled:** Applies `--muted` fill and `--steel` text with `not-allowed` cursor.
- **Forced colours (`@media (forced-colors: active)`):** Uses `ButtonBorder`, `Canvas`, `CanvasText`, `Highlight`, and
  `GrayText` system colours.

## Keyboard

| Key | What it does |
|---|---|
| `ArrowUp` / `ArrowDown` | Not for money. Steps value by `step` (or `10 * step` with `Shift`), clamped to `[min, max]`. |
| `PageUp` / `PageDown` | Not for money. Steps value by `10 * step`, clamped to `[min, max]`. |
| `Enter` | Inherited from `TextInput`: never submits the form, respects Korean IME composition. |
| Mouse wheel | Never mutates the value (renders `type="text"`). |

Money keeps what was typed: a stray arrow key would change somebody's pay by one won and nobody would notice.

## Accessibility contract

- **Role:** `spinbutton` on the `<input type="text">` element. Money is a plain text box, because a spin button promises
  the arrow keys.
- **Accessible name:** Supplied by an enclosing `<Field>` `<label htmlFor>` or `aria-label` / `aria-labelledby`.
- **Value attributes:** A spin button exposes `aria-valuenow`, `aria-valuemin`, `aria-valuemax`, and `aria-valuetext`; for
  money the text in the box is the value.
- **Mobile keyboard:** Sets `inputMode="numeric"` for integers and money, `inputMode="decimal"` for decimals.

## Phone behaviour at 390 px

Fills its container width (`width: 100%; min-width: 0`) and requests the numeric or decimal virtual keypad via
`inputMode`.

## Copy rules

- Uses existing catalog ids `uiField.badInput`, `uiField.rangeUnderflow`, `uiField.rangeOverflow`, and `format.krw`
  (to derive locale KRW prefix/suffix for `MoneyField`).
- Caller labels and custom `unit` text come from `@console/i18n` or universal symbols such as `%`.

## Props

<!-- ds:props apps/web/src/ui/number-field/number-field.tsx -->

### MoneyField

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `align` | no | `"end" \| "start"` |  | Text alignment inside the input; defaults to `"end"` for money and `"start"` otherwise. |
| `aria-describedby` | no | `string` |  |  |
| `aria-invalid` | no | `boolean` |  |  |
| `aria-label` | no | `string` |  |  |
| `aria-labelledby` | no | `string` |  |  |
| `autoComplete` | no | `string` |  |  |
| `className` | no | `string` |  |  |
| `currency` | no | `"KRW"` | `"KRW"` |  |
| `defaultValue` | no | `number \| string \| null` |  | Uncontrolled initial numeric or canonical string value. |
| `disabled` | no | `boolean` |  |  |
| `id` | no | `string` |  |  |
| `max` | no | `number` |  | Maximum allowed numeric value. |
| `min` | no | `number` | `0` | Minimum allowed numeric value. |
| `name` | no | `string` |  |  |
| `onBlur` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onChange` | no | `(value: string, numeric: number \| null) => void` |  | Called with the canonical ungrouped numeric string and parsed finite number (or `null`). |
| `onFocus` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onKeyDown` | no | `KeyboardEventHandler<HTMLInputElement>` |  |  |
| `placeholder` | no | `string` |  |  |
| `prefix` | no | `ReactNode` |  | Optional prefix adornment rendered inside the control. |
| `readOnly` | no | `boolean` |  |  |
| `ref` | no | `Ref<HTMLInputElement>` |  |  |
| `required` | no | `boolean` |  |  |
| `unit` | no | `ReactNode` |  | Optional suffix unit adornment (e.g. `%`, currency, or unit label). |
| `useGrouping` | no | `boolean` | `true` | Formats at-rest values with thousand separators (`false` for ports, IDs, and years). |
| `value` | no | `number \| string \| null` |  | Controlled numeric or canonical string value. |

### NumberField

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `align` | no | `"end" \| "start"` |  | Text alignment inside the input; defaults to `"end"` for money and `"start"` otherwise. |
| `aria-describedby` | no | `string` |  |  |
| `aria-invalid` | no | `boolean` |  |  |
| `aria-label` | no | `string` |  |  |
| `aria-labelledby` | no | `string` |  |  |
| `autoComplete` | no | `string` | `"off"` |  |
| `className` | no | `string` |  |  |
| `currency` | no | `"KRW"` | `"KRW"` | Currency code when `variant="money"`. |
| `defaultValue` | no | `number \| string \| null` |  | Uncontrolled initial numeric or canonical string value. |
| `disabled` | no | `boolean` |  |  |
| `id` | no | `string` |  |  |
| `max` | no | `number` |  | Maximum allowed numeric value. |
| `min` | no | `number` |  | Minimum allowed numeric value. |
| `name` | no | `string` |  |  |
| `onBlur` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onChange` | no | `(value: string, numeric: number \| null) => void` |  | Called with the canonical ungrouped numeric string and parsed finite number (or `null`). |
| `onFocus` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onKeyDown` | no | `KeyboardEventHandler<HTMLInputElement>` |  |  |
| `placeholder` | no | `string` |  |  |
| `prefix` | no | `ReactNode` |  | Optional prefix adornment rendered inside the control. |
| `readOnly` | no | `boolean` |  |  |
| `ref` | no | `Ref<HTMLInputElement>` |  |  |
| `required` | no | `boolean` |  |  |
| `step` | no | `"any" \| number` |  | Keyboard ArrowUp/ArrowDown step increment, or `"any"` for unconstrained decimals. |
| `unit` | no | `ReactNode` |  | Optional suffix unit adornment (e.g. `%`, currency, or unit label). |
| `useGrouping` | no | `boolean` | `true` | Formats at-rest values with thousand separators (`false` for ports, IDs, and years). |
| `value` | no | `number \| string \| null` |  | Controlled numeric or canonical string value. |
| `variant` | no | `NumberVariant` | `"integer"` | Numeric parsing mode: integer, decimal, or integer KRW money. |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/number-field/number-field.module.css -->

| Token | Read by |
| --- | --- |
| `--control-border` | `border` |
| `--danger-solid` | `border-color` |
| `--field-h` | `height` |
| `--fw-body` | `font-weight` |
| `--ink` | `color` |
| `--muted` | `background` |
| `--primary` | `outline` |
| `--radius` | `border-radius` |
| `--space-1` | `gap` |
| `--space-3` | `padding` |
| `--steel` | `color` |
| `--surface` | `background` |
| `--text-sm` | `font-size` |

<!-- /ds:tokens -->
