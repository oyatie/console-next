<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Time field

`TimeField` enters a 24-hour clock time (`HH:MM`) using a tabular numeric text input with flexible normalization,
`min`/`max` validation, and keyboard stepping.

It lives in `apps/web/src/ui/time-field`: `TimeField` in `time-field.tsx`, pure 24-hour time conversion and stepping
helpers in `time-format.ts`, and styles in `time-field.module.css`.

## When to use it, and when not

| Use it for | Do not use it for |
|---|---|
| 24-hour shift start/end times (`HH:MM`, optional `allow24` for `24:00`). | Durations in hours or minutes as plain quantities (`NumberField`). |
| Time inputs inside `<Field>` with `min`/`max` bounds. | Calendar dates (`DateField` / `DateInput`). |

## Anatomy

One `TextInput` (`type="text"`, `inputMode="numeric"`, `placeholder="HH:MM"`, `tabular-nums`) accepting `Field`'s
`ControlProps` (`id`, `aria-describedby`, `aria-invalid`, `required`).

## Looks and sizes

- Inherits `Field`'s `.field__input` box (`--field-h` height, `--control-border` border, `--radius` corners).
- Sets `font-variant-numeric: tabular-nums` and `min-width: calc(var(--space-6) * 3)`.

## States

- **Editing:** Accepts typed strings (`930`, `9:30`, `1430`, `09:00`, full-width numerals) without fighting cursor
  movement.
- **Committed (blur / Enter):** Normalizes valid times to zero-padded `HH:MM` and emits `(formatted, minutes)`.
- **Invalid / out of bounds:** Sets `aria-invalid="true"`, syncs native `setCustomValidity` (`uiField.badInput`,
  `uiField.rangeUnderflow`, `uiField.rangeOverflow`), and calls `onInvalid(true)`.
- **Disabled:** Uses `--muted` background and `--steel` text.
- **Forced colours (`@media (forced-colors: active)`):** Uses `ButtonBorder`, `Canvas`, `CanvasText`, `Highlight`, and
  `GrayText`.

## Keyboard

| Key | What it does |
|---|---|
| `ArrowUp` / `ArrowDown` | Steps by `step` minutes (or 60 minutes with `Shift` or when caret is on the hour digits with `step={1}`). |
| `PageUp` / `PageDown` | Steps by 60 minutes (1 hour), clamped to `[min, max]`. |
| `Enter` | Commits and normalizes typed input without submitting the form; respects Korean IME composition. |

## Accessibility contract

- **Role:** Native `textbox` (`<input type="text">`) with `inputMode="numeric"`.
- **Accessible name:** Supplied by `<Field>` `<label htmlFor>` or `aria-label` / `aria-labelledby`.
- **Error wiring:** Merges caller `aria-invalid` with internal parse/bound validation and exposes `aria-describedby`.

## Phone behaviour at 390 px

Fills its container width (`width: 100%`) and requests the numeric keypad via `inputMode="numeric"`.

## Copy rules

- Uses existing catalog ids `uiField.badInput`, `uiField.rangeUnderflow`, and `uiField.rangeOverflow` for native
  validity messages.
- Default placeholder is `"HH:MM"`.

## Props

<!-- ds:props apps/web/src/ui/time-field/time-field.tsx -->

### TimeField

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `onChange` | yes | `(value: string, minutes: number \| null) => void` |  | Called with canonical `HH:MM` (or raw text if invalid / `""` when cleared) and parsed minutes. |
| `value` | yes | `string` |  | Current 24-hour time string (`HH:MM`) or `""` while empty. |
| `allow24` | no | `boolean` | `false` | Permits `24:00` (1440 minutes) for end-of-day shift boundaries. |
| `aria-describedby` | no | `string` |  |  |
| `aria-invalid` | no | `boolean` |  |  |
| `aria-label` | no | `string` |  |  |
| `aria-labelledby` | no | `string` |  |  |
| `className` | no | `string` |  |  |
| `disabled` | no | `boolean` |  |  |
| `id` | no | `string` |  |  |
| `max` | no | `string` |  | Latest allowed 24-hour time (`HH:MM`). |
| `min` | no | `string` |  | Earliest allowed 24-hour time (`HH:MM`). |
| `name` | no | `string` |  |  |
| `onBlur` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onFocus` | no | `FocusEventHandler<HTMLInputElement>` |  |  |
| `onInvalid` | no | `(invalid: boolean) => void` |  | Reports whether the committed text is unreadable or outside `[min, max]`. |
| `onKeyDown` | no | `KeyboardEventHandler<HTMLInputElement>` |  |  |
| `placeholder` | no | `string` | `"HH:MM"` | Placeholder text; defaults to `HH:MM`. |
| `readOnly` | no | `boolean` |  |  |
| `ref` | no | `Ref<HTMLInputElement>` |  |  |
| `required` | no | `boolean` |  |  |
| `step` | no | `number` | `1` | ArrowUp/ArrowDown step in minutes (default `1`; PageUp/PageDown steps by 60 minutes). |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/time-field/time-field.module.css -->

| Token | Read by |
| --- | --- |
| `--danger-solid` | `border-color` |
| `--muted` | `background` |
| `--space-6` | `min-width` |
| `--steel` | `color` |
| `--tracking-label` | `letter-spacing` |

<!-- /ds:tokens -->
