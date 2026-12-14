<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Known live test failures

Focused evidence on 2026-11-03 used frontend `76de1ad50`, backend `a5125793d`, the served Chromium shape,
one worker, and CI retry/flaky semantics. It produced 4 passes, 1 owned fixme skip and 6 failures, of which
the 5 below remain; every retry failed earlier in tenant bootstrap, so the first-attempt product failure remains the
evidence.

| Test | Owner | Observed failure | Follow-up |
| --- | --- | --- | --- |
| `e2e/person-pickers.spec.ts:28` — namesake selection | `@jason931225` | The picker stability check scored 0.0552 against the 0.02 budget. The attendance popup contributed 0.0473 when it grew from 229 to 291 px and flipped from below the field to above it; moving controls on `/people/new` contributed another 0.0064. | Stabilize popup placement while results change and keep the people-list controls fixed. Preserve readable labels and namesake confirmation. |
| `e2e/life.spec.ts:12` — stale lifecycle sheet | `@jason931225` | The history list shifted by 0.0293 while stale-change rows settled. A status notice then covered the `발령` action until the 120-second timeout. | Stabilize history-row insertion and keep notices from covering record actions. |
| `e2e/life.spec.ts:118` — fixed-term renewal | `@jason931225` | At line 126, the one-year preset has `aria-disabled="true"` and the title says it exceeds the two-year limit. Clicking it times out. | Enter an over-limit date through the supported date field; preserve the disabled preset. |
| `e2e/lifecycle-trail.spec.ts:304` — hire case close | `@jason931225` | The people-list controls moved during the attestation audit. After passkey confirmation, the `증빙 확인 완료` dialog stayed visible, so the journey never reached case closure or the former raw-ID assertion. The raw-copy guard's false positive is fixed: `CommandError` marks diagnostic codes with `<code translate="no">`, which the guard preserves literally. Adjacent explanations and unmarked code remain checked. Forced HTTP 409 state tests cover the translated sentence, diagnostic code and blocking-item remedy in both browsers at desktop/phone widths and light/dark themes. | Keep the list controls fixed and close the dialog after successful attestation, then re-evaluate the later close refusal. A genuine `lifecycle.refuse.close_blocked` refusal can still keep the case open. Inspect and complete the remaining blocking items before expecting closure; the live journey still needs a successful rerun. |
| `e2e/lifecycle-trail.spec.ts:334` — workplace appointment | `@jason931225` | The target change can rename the retained `전보` dialog to `전근`; the today-preset locator then waited until the 240-second timeout. The filing preview was not reached. | Follow the sheet's derived name after target selection, then verify target persistence, the today preset and the workplace-change filing variant. |

The previously listed `e2e/lifecycle-trail.spec.ts:232` intercompany-transfer journey passed in this focused run
and is no longer a current red; keep measuring it for the earlier intermittent linked-case delay.

Reproduce with `CONSOLE_APP_BIN` pointing to the built backend:

```sh
E2E_AGENT=live-verification E2E_WORKERS=1 E2E_AUTOSHARD=0 \
CONSOLE_REPO="$PWD" CONSOLE_APP_BIN="$CONSOLE_APP_BIN" \
npm run e2e:agent -- e2e/lifecycle-trail.spec.ts e2e/life.spec.ts \
  --project=parallel \
  --grep 'one intercompany transfer|a renewal past the two-year fixed-term limit'
```

## Cancelled unload mutes the error beacon

- Owner: Error beacon.
- File: `apps/web/public/error-beacon.js`.
- Reproduced on `14217620e`: dispatch `beforeunload`, let all queued callbacks run without `pagehide` or `pageshow`, then dispatch an `error` event. Zero reports are sent; dispatching `pageshow` restores reporting.
- Cause: `beforeunload` sets `leaving = true`; only `pageshow` clears it. Cancelling navigation keeps the same document and need not emit `pageshow`, so later real failures remain muted indefinitely.
- Hand-off: reset the tentative unload mute if the document stays active, while preserving suppression of Firefox's aborted imports before `pagehide`, real unload suppression, bfcache restoration, deduplication and the report cap. Add fake-clock and Chromium regressions for a cancelled unload and the existing real-navigation case in `e2e/mock/error-beacon-navigation.spec.ts`.
