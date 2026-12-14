<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Tooltip

`Tooltip` attaches a short supplementary label or hint to an interactive trigger, revealed on pointer hover and
keyboard focus without relying on raw HTML `title` attributes.

It lives in `apps/web/src/ui/tooltip`: the component in `tooltip.tsx` and its styles in `tooltip.module.css`.

## When to use it, and when not

| Use it for | Do not use it for |
|---|---|
| Short supplementary descriptions on icon buttons or compact controls. | Essential instructions, validation errors, or disabled reasons (`DisabledReason`). |
| Keyboard-reachable hover hints with `Escape` dismissal. | Rich interactive menus, links, or forms (`ActionMenu`, `Dialog`, `Sheet`). |

## Anatomy

`Tooltip` wraps its trigger in a relative `<span class="root">`, merges `aria-describedby` onto the interactive
trigger element, and renders a `<span role="tooltip">` sibling linked to that id.

## Looks and sizes

- High-contrast dark chrome surface (`--chrome` fill, `--on-chrome` text, 1 px `--chrome-border` edge, `--shadow-pop`).
- Text is `--text-xs` (`--fw-body`, `--lh-tight`), padded by `--space-1` vertically and `--space-2` horizontally,
  clamped to `calc(var(--space-6) * 8)` wide.
- `placement` selects `"top"` (default), `"bottom"`, `"start"`, or `"end"`.

## States

- **Closed:** Bubble is hidden (`hidden` attribute); `aria-describedby` remains wired when active so assistive
  technology can read the description.
- **Hover / Focus:** Hover opens after `delay` ms (default 250 ms) and stays open when the pointer moves onto the
  tooltip bubble; keyboard focus opens immediately.
- **Disabled:** Omits `aria-describedby` and renders no tooltip element.
- **Forced colours (`@media (forced-colors: active)`):** Uses `Canvas` background, `CanvasText` text and 1 px solid
  border, and drops `box-shadow`.

## Keyboard

| Key | Where | What it does |
|---|---|---|
| Tab, Shift+Tab | Trigger | Moves focus to the trigger and opens the tooltip immediately; blurring closes it. |
| Escape | Trigger or document while open | Dismisses the tooltip without moving focus. |

## Accessibility contract

- **Role:** `tooltip` on the bubble; the trigger keeps its native interactive role.
- **Accessible relationship:** Trigger receives `aria-describedby` pointing at the tooltip `id`, preserving any existing
  `aria-describedby` tokens.
- **WCAG 1.4.13 (Content on Hover or Focus):** Dismissible (`Escape`), hoverable (moving pointer across wrapper/bubble
  keeps it open), and persistent until hover/focus leaves or `Escape` is pressed.

## Phone behaviour at 390 px

`tooltip.module.css` uses relative positioning with `max-width: calc(var(--space-6) * 8)` and wraps long lines cleanly.
Do not place critical touch-only information inside a tooltip.

## Copy rules

- `Tooltip` owns no catalog message ids; callers pass localized `content` from `@console/i18n`.
- Never duplicate information that is already visible in the trigger's own label.

## Props

<!-- ds:props apps/web/src/ui/tooltip/tooltip.tsx -->

### Tooltip

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `children` | yes | `ReactElement<TriggerChildProps, JSXElementConstructor<any> \| string>` |  | Interactive element that triggers the tooltip. |
| `content` | yes | `ReactNode` |  | Short supplementary label or hint displayed on hover, touch, and keyboard focus. |
| `className` | no | `string` |  | Optional wrapper class name. |
| `defaultOpen` | no | `boolean` | `false` | Opens the tooltip initially (useful for static snapshots and tests). |
| `delay` | no | `number` | `250` | Hover open delay in milliseconds; keyboard focus and touch open immediately. |
| `disabled` | no | `boolean` | `false` | Disables tooltip display and omits aria-describedby wiring. |
| `placement` | no | `TooltipPlacement` | `"top"` | Preferred side relative to the trigger. |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/tooltip/tooltip.module.css -->

| Token | Read by |
| --- | --- |
| `--chrome` | `background` |
| `--chrome-border` | `border` |
| `--fw-body` | `font-weight` |
| `--lh-tight` | `line-height` |
| `--on-chrome` | `color` |
| `--radius` | `border-radius` |
| `--shadow-pop` | `box-shadow` |
| `--space-1` | `bottom`, `left`, `padding`, `right`, `top` |
| `--space-2` | `padding` |
| `--space-6` | `max-width` |
| `--text-xs` | `font-size` |
| `--z-sheet` | `z-index` |

<!-- /ds:tokens -->
