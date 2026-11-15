# TraceForge — Day 2 Completion Report

Date: 2026-11-15. Machine: Windows 11 Pro, Chrome 157.0.8103.52, Rust 1.99.1, Playwright 1.65.1.

Day 2 delivers: locators generated and checked by Playwright's own engine, five more action kinds, recovery and deletion of interrupted recordings, bounded queues with backpressure, and a storage interface over the session files. Nothing generates tests yet (Day 4). Day 3 has not been started.

Every result below has a command in the evidence ledger (`DESIGN.md` §10.2).

## Commits

| Commit | Content |
|---|---|
| `9b05183` | Performance baseline (tag `perf-baseline-day1`), unchanged |
| `f375ff0`, `09644b2` | Before Day 2: A13 recorded as open, budget test reports warmed / cold / load, ledger correction |
| `b7ac099` | Increment 1: locators through the Playwright engine |
| `1e3393b` | Increment 2: select, checkbox, radio, Enter-to-submit, link navigation |
| `8f2233f` | Increment 3: quarantine recovery, re-sanitisation, deletion |
| `fa4d6dc` | Increment 4: bounded queues with backpressure |
| `a8b2fe5` | Storage interface (`tf-store`) and SQLite migration path |
| final Day 2 commit | This report and the 30-minute soak result |

Full suite on the final code: `cargo test --workspace`, 137 passed, 0 failed.

## Increment 1 — locators through the Playwright engine

- The recorder loads **Playwright's own in-page selector engine** (vendored from `playwright-core` 1.65.1, Apache-2.0) and uses it both to generate each locator and to count what it matches. Nothing is estimated.
- Each action carries up to two locators: the one Playwright's recorder would choose, and a structure-only fallback. Each has the selector, the code (`getByRole('button', { name: 'Save' })`), the match count and whether the single match is the element acted on.
- Only a locator with exactly one match that is the target is offered for generation. An action with none is flagged `locator_unverified`. The recorder never guesses.
- The recorder script now runs in an isolated JavaScript world. The page cannot see it or call its reporting channel.

| Evidence | Result |
|---|---|
| 10 fixtures: test id, duplicate button text, duplicate labels, click on a child, aria-label, duplicate links, open shadow root, closed shadow root, generated ids | Every action has a verified locator |
| Independent check with the real Playwright library in a separate browser | 17 of 17 recorded locators resolve to exactly one element, the target |
| Action before the engine has loaded | No locator, flagged |
| Locator whose text is a secret | Redacted and marked unverified |

Security review: the page can no longer forge recorder messages (they are still validated). Locators quote page text, so they go through the redactor; a redacted locator is unusable by design. The vendored engine is 330 KB of third-party code that runs inside the recorded page's isolated world, not in the recorder process; its licence and notice are in `crates/tf-capture/vendor/`.

## Increment 2 — action coverage

- New kinds: `select`, `check`, `uncheck`, `press` (Enter in a text field). Radio buttons are `check`.
- **One action per user action.** A click on a label is not recorded separately from the checkbox it toggles. Enter in a form with a submit button is one key press, not a key press plus the click the browser performs for the user.
- **Replay order.** The typed value is reported before the Enter that follows it (the browser itself reports it after).
- **Dispatch evidence is kept.** The browser's own continuation of an action (the `change` after a toggle, the `submit` after a click or Enter) re-opens that action's window. It is recognised by the element, the form's `submitter`, or Enter still being held, never by time.
- Multi-select and file upload are not recorded and are flagged `unsupported_feature`.

| Evidence | Result |
|---|---|
| Nine actions in one flow | Recorded once each, in replay order, each with a verified locator |
| Requests issued in click, change and submit handlers | 9 of 9 attributed to the right action with sync evidence |
| Link navigation | One click, then the navigation |
| Form submitted by a timer 300 ms after a cancelled click | Not credited to the click with sync evidence (confidence 0.5, not assertable) |
| Repeat runs | 8 of 8 |

Security review: `select` values follow the same secret-field rule as text fields. No new data leaves the page.

## Increment 3 — quarantine recovery, re-sanitisation, deletion

- **While recording:** when a secret is named after it was written in the clear, the partial file is rewritten at once (next rewrite waits ten times as long as the last one took). This shortens the Day 1 gap "on disk until finalisation, for ever if the recorder dies".
- **`traceforge recover <dir>`:** runs the whole rule set again with a fresh redactor in two passes, drops a torn last line, attributes, and publishes the session flagged `recovered_session`, ended `interrupted`.
- **`traceforge discard <dir>`:** deletes an interrupted recording. Refuses finished sessions and other directories; removes only the recorder's own files.

| Evidence | Result |
|---|---|
| Secret in a comment, named by a later login | Absent from the partial file while still recording (unit test and through the browser) |
| Recorder killed through the OS, then `recover` | Loadable flagged session with the recorded traffic; seeded-secret scan of the data directory: 0 hits |
| `discard` | Deletes interrupted recordings only; a file the recorder did not write is untouched |
| **Limit, demonstrated by a test** | A recorder killed between naming a secret and rewriting the file leaves a clear copy that recovery cannot find |

Security review: recovery cannot know what the dead recorder knew. That is why a recovered session is flagged and must be reviewed before it is shared; export (Day 6) must refuse or warn on the flag. `discard` is an ordinary delete: the data stays on the disk until the file system reuses the blocks.

## Increment 4 — bounded queues with backpressure

Policy: every queue is bounded; a full queue makes the stage before it wait, back to the paused response in the browser; **nothing is dropped**. The only thing given up is a response body that finds no room within the 30 s copy limit. It is recorded as `unavailable(recorder overloaded)`, listed as a replay blocker, and the page still receives the response. Falling behind is written into the session as `recorder_overloaded`.

| Bound | Default |
|---|---|
| Browser events waiting for the capture loop | 8,192 |
| Captured events waiting for the writer | 1,024 |
| Response body text held at once, from copy to written record | 128 MB |

| Required test | Result |
|---|---|
| Sustained high-volume network events (30 minutes, 40 calls a second, final code) | 72,040 of 72,040 recorded with body; 0 copy timeouts; memory 15.2 MB mid-run, 15.9 MB at the end (about 3 MB more than Day 1); peak 71.3 MB at finalisation; finalisation 5.4 s |
| Bursty request traffic (queues of 16 and 2) | 400 of 400 recorded with body; the capture waited 383 times |
| Slow disk writes (4 ms per record, production writer) | 320 of 320 in the session; the writer made the capture wait 320 times, 4.1 s in total |
| Full queues (consumer stopped 4 s, 200 requests in flight) | 200 of 200 recorded; the page's requests waited 4.7 s and all completed; session ended `stopped` |
| Large response bodies (60 MB at once, 4 MB budget) | 40 of 40 recorded whole; recorder memory grew 6.9 MB |
| Explicit overflow | Page got the body after 30.0 s; recorded `unavailable(recorder overloaded)`; replay blocker; warning |
| Cancellation during active recording | Server received 400, recorded 400 (23 with body, 377 with an explicit state); end marker last; no call left waiting |
| Graceful shutdown with pending events | 102 pending events delivered after the stop; 100 of 100 bodies; one end marker |
| Zero silent loss | Asserted in each test against the server's own counter |

Security review: backpressure means a slow disk slows the recorded application (bounded at 30 s per response). That is a deliberate trade of speed for completeness, and it is reported. No new data is stored.

## Storage interface

- New crate `tf-store`: `trait SessionStore` / `SessionSink`, the `Session` value consumers read, the file backend, and `contract::check`, a test any backend can be put through.
- The unit of storage is a sealed (redacted) record as JSON text. A backend never serialises a record or sees an unredacted one.
- The recorder reaches storage through the interface. The generator will read a `Session` and never open a file.
- The mapping to SQLite and the migration steps for Day 5 are in `DESIGN.md` §5.4a.
- Not built on purpose: query layer, async trait, pooling, schema migrations.

## Performance (A13 stays OPEN)

| Measure | Budget | Result | Status |
|---|---|---|---|
| Page load, warmed, idle machine, after increment 4 | +10 ms | +9.5 / +9.0 / +9.2 ms (3 invocations) | Within budget, margin under 1 ms. **Not accepted**: needs 10 consecutive valid idle invocations |
| Per API call | +2 ms | +0.42 to +0.44 ms | Within budget |
| **Per action handler** | < 2 ms | Small pages up to 5.5 ms; look-alike rows: 50 rows 10.2 ms, 300 rows 35.2 ms, 3,000 rows 369 ms | **Failed** |

The action-handler figure is the cost of Playwright's generator running inside the click. It is what makes locators trustworthy, and it is why the clause fails. See "Decisions needed".

No architecture change was made to move these numbers. The baseline tag is untouched.

## Decisions needed

1. **Locator cost inside the click (A13 clause, failed).** Options: (a) accept and change the clause to a measured limit for ordinary pages, with a warning in the session when a locator took over 50 ms; (b) generate on pointer-down, which moves the cost before the click but does not remove it; (c) return to my own approximations, which are fast and were the reason for this increment. I recommend (a). I have not changed the clause.
2. **Recovered sessions.** I recommend that export refuses a `recovered_session` unless the user confirms. Not built (export is Day 6).
3. **Backpressure limit.** A stuck disk now stalls each response for up to 30 s before its body is given up. If that is too long for an interactive recording, the wait for room can get its own shorter limit.

## Limitations (new or changed on Day 2)

- Locators are verified against the page as it was at the moment of the action. A page that differs on replay can still break one; Day 4 verification is what catches that.
- Elements inside a closed shadow root cannot be addressed; the action is recorded on the host element.
- Actions inside same-origin frames get locators relative to the frame; the generator must refuse or flag them (`top_frame` is false). Cross-origin frames are flagged, not recorded.
- A checkbox whose click handler cancels the toggle is still recorded as `check`.
- Only Enter in a text field is recorded among key presses. Drag, hover, file upload, multi-select and rich-text editing are not recorded. File upload and multi-select are flagged; drag, hover and rich-text editing are not yet.
- Recovery cannot scrub a secret that the dead recorder had only just learned (test `gap_recovery_...`).
- The redaction gaps listed in `DAY1.md` are unchanged, including the measured leak rate for random tokens with no digit.
- WebSocket traffic is still flagged, not recorded.

## Mistakes and corrections

- A command of mine would have discarded uncommitted recorder changes (`git checkout` of a file mid-increment). It was blocked before it ran. I now make experiments with edits, not checkouts.
- The first cold-start figure compared unlike things (corrected in the ledger before Day 2).
- Two body-reservation schemes were tried and withdrawn after measurement: one deadlocked copies against each other, the other let 53 MB pile up outside a 4 MB budget.
- A backpressure test of mine called into the page while the pipe was deliberately not being read, and hung. A second one raced its own pause. Both were test errors; one real defect was found on the way (shutdown waited on a blocked pipe reader, 10 s instead of 2–4 s).

## Outstanding issues

1. A13: ten consecutive idle invocations still to be run; action-handler clause needs the decision above.
2. `std::process::Command` still inherits all inheritable handles (worked around on Day 1).
3. No reference applications yet: every figure is from the spike test app and fixtures.
4. Assertions are not recorded; locators have not been exercised by a generated test (Day 4).
5. The vendored engine is tied to Playwright 1.65.1 and is read out of Playwright's bundle by name. `scripts/vendor-playwright-engine.mjs` fails loudly if a new version moves it.
6. Chrome keeps its own unbounded buffer when the recorder stops reading the pipe; the recorder's memory is bounded, Chrome's is not under our control.

## Reproduce

```bash
cargo test --workspace
```

```bash
cargo test -p tf-capture --test locators --test actions --test backpressure -- --nocapture
```

```bash
cargo test -p tf-store
```

```bash
cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture
```

```bash
cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture
```
