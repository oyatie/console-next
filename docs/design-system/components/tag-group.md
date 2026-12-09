<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Tag group

`TagGroup` displays a balanced wrapping list of compact tags with optional single or multiple toggle selection,
individual tag removal, and roving keyboard navigation.

It lives in `apps/web/src/ui/tag-group`: `TagGroup` in `tag-group.tsx` and its styles in `tag-group.module.css`.

## When to use it, and when not

| Use it for | Do not use it for |
|---|---|
| Active filter tokens that users can inspect and remove with `Backspace`/`Delete` or a dismiss button. | Single non-interactive status words (`Chip`). |
| Compact toggleable facet tags (`selectionMode="single" \| "multiple"`). | Form radio/checkbox questions with descriptions (`ChoiceField`, `Checks`). |

## Anatomy

- Container `<div class="root">` with optional visible `<span class="groupLabel">` linked to `<ul class="list">` via
  `aria-labelledby` (or `aria-label` when unlabelled).
- Each tag is an `<li>` styled by `tone` (`neutral`, `outline`, `accent`, `ok`, `warn`, `danger`, `info`):
  - **Static:** `<span class="text">`.
  - **Selectable:** `<button type="button" aria-pressed>` (never nesting another button inside it).
  - **Removable:** Trailing `<button type="button" class="remove">` holding a decorative `X` icon and an accessible
    `aria-label`.

## Looks and sizes

- Wraps across lines with `flex-wrap: wrap; flex-wrap: balance;` and `--space-1` gap.
- Tag height matches `--chip-h`, with `--radius-sm` corners and `--text-xs` medium text.
- Selected tags take `--primary-soft` fill, `--primary` border/text, and `--fw-semibold`.

## States

- **Rest / Hover:** Interactive toggle and remove buttons highlight with `--surface-hover`.
- **Selected (`data-selected`):** `aria-pressed="true"`, `--primary` border, `--primary-soft` fill.
- **Disabled (`data-disabled`):** Natively disables buttons, skips tag in roving focus, and dims text.
- **Empty:** Renders `empty` content when `items` is empty.
- **Forced colours (`@media (forced-colors: active)`):** Uses `ButtonBorder`, `Canvas`, `CanvasText`, `ButtonText`,
  `Highlight`, `HighlightText`, and `GrayText`, with a 2 px `Highlight` border and outline on selected tags.

## Keyboard

| Key | Where | What it does |
|---|---|---|
| Tab, Shift+Tab | Interactive tag group | Enters or leaves the group via its single roving tab stop (`tabIndex={0}`). |
| `ArrowLeft` / `ArrowRight` | Focused tag | Moves focus across enabled interactive tags, wrapping at edges. |
| `Home` / `End` | Focused tag | Moves focus to the first or last enabled interactive tag. |
| `Enter` / `Space` | Selectable or remove button | Toggles selection or removes the tag. |
| `Backspace` / `Delete` | Focused removable tag | Calls `onRemove(id)` and shifts focus to the adjacent enabled tag. |

## Accessibility contract

- **List structure:** Semantic `<ul>` + `<li>` with `aria-labelledby` or `aria-label`.
- **No nested interactives:** Toggle and remove controls are sibling `<button type="button">` elements inside `<li>`.
- **Remove button names:** Every remove button carries an explicit accessible label combining `uiSheet.close` (or
  `removeLabel`) with the tag's text.

## Phone behaviour at 390 px

Tags wrap cleanly across lines with `overflow-wrap: anywhere` and never force horizontal page overflow.

## Copy rules

- Default remove button prefix uses `uiSheet.close` from `@console/i18n`; callers may override via `removeLabel`.
- Tag labels and group headings come from `@console/i18n` or domain data.

## Props

<!-- ds:props apps/web/src/ui/tag-group/tag-group.tsx -->

### TagGroup

| Prop | Required | Type | Default | Description |
| --- | --- | --- | --- | --- |
| `items` | yes | `readonly TagItem[]` |  | Ordered tag items to render. |
| `aria-label` | no | `string` |  | Accessible name for the tag list when `label` is omitted. |
| `className` | no | `string` |  | Optional container class name. |
| `empty` | no | `ReactNode` |  | Content rendered when `items` is empty. |
| `label` | no | `ReactNode` |  | Visible heading rendered above the tag list. |
| `onRemove` | no | `(id: string) => void` |  | Enables tag removal via click and Backspace/Delete keys. |
| `onSelectionChange` | no | `(ids: string[]) => void` |  | Emits the updated list of selected tag ids. |
| `removeLabel` | no | `(tagText: string) => string` |  | Custom formatter for each tag's remove button `aria-label`. |
| `selectedIds` | no | `readonly string[]` | `[]` | Currently selected tag ids when `selectionMode` is `"single"` or `"multiple"`. |
| `selectionMode` | no | `TagSelectionMode` | `"none"` | Optional selection mode: `"none"`, `"single"`, or `"multiple"`. |

<!-- /ds:props -->

## Tokens it reads

<!-- ds:tokens apps/web/src/ui/tag-group/tag-group.module.css -->

| Token | Read by |
| --- | --- |
| `--accent-bd` | `border-color` |
| `--accent-bg` | `background` |
| `--accent-tx` | `color` |
| `--border` | `border` |
| `--border-soft` | `border-inline-start` |
| `--chip-h` | `min-height`, `min-width` |
| `--control-border` | `border-color` |
| `--danger-bd` | `border-color` |
| `--danger-bg` | `background` |
| `--danger-tx` | `color` |
| `--fw-medium` | `font-weight` |
| `--fw-semibold` | `font-weight` |
| `--info-bd` | `border-color` |
| `--info-bg` | `background` |
| `--info-tx` | `color` |
| `--ink` | `color` |
| `--lh-tight` | `line-height` |
| `--muted` | `background` |
| `--ok-bd` | `border-color` |
| `--ok-bg` | `background` |
| `--ok-tx` | `color` |
| `--primary` | `border-color`, `color`, `outline` |
| `--primary-soft` | `background` |
| `--radius-sm` | `border-radius` |
| `--space-1` | `gap` |
| `--space-2` | `padding` |
| `--space-half` | `padding` |
| `--steel` | `color` |
| `--surface` | `background` |
| `--surface-hover` | `background` |
| `--text-xs` | `font-size` |
| `--warn-bg` | `background` |
| `--warn-mark` | `border-color` |
| `--warn-tx` | `color` |

<!-- /ds:tokens -->
