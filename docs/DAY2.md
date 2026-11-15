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
| Per action handler, as first built (locators generated inside the click) | < 2 ms | Small pages up to 5.5 ms; look-alike rows: 50 rows 10.2 ms, 300 rows 35.2 ms, 3,000 rows 369 ms | **Failed.** Replaced by A29 and A30; see "Capture separated from locator resolution" |

The action-handler figure is the cost of Playwright's generator running inside the click. It is what makes locators trustworthy, and it is why the clause fails. See "Decisions needed".

No architecture change was made to move these numbers. The baseline tag is untouched.

## Decisions needed

1. *(Decided: capture and resolution were separated; see the section below.)* ~~Locator cost inside the click (A13 clause, failed).~~ Options at the time: (a) accept and change the clause to a measured limit for ordinary pages, with a warning in the session when a locator took over 50 ms; (b) generate on pointer-down, which moves the cost before the click but does not remove it; (c) return to my own approximations, which are fast and were the reason for this increment. I recommend (a). I have not changed the clause.
2. **Recovered sessions.** I recommend that export refuses a `recovered_session` unless the user confirms. Not built (export is Day 6).
3. **Backpressure limit.** A stuck disk now stalls each response for up to 30 s before its body is given up. If that is too long for an interactive recording, the wait for room can get its own shorter limit.

## Capture separated from locator resolution (acceptance decision, rev 5)

Commit `aa52468`. Full suite: 144 passed.

**What changed.** The event handler no longer calls the locator engine. It records the action, the element, DOM evidence of the element (tag, key attributes, up to 80 characters of text, position path) and its place in the event order, then returns. Playwright's engine runs in a task of its own:

- **before the action**, when the pointer has rested on an element for 40 ms, is pressed on it, or focus enters it; or
- **after the action**, from a queue of at most 64, one job per task so that input gets a turn in between.

**The trust rule.** A result counts as `verified` only if the page did not change between the check and the action. A mutation observer is the witness; it runs only while a result or a job is outstanding. If the page changed, navigated, or the target was removed, the action is `unresolved` with that reason. A result is never transferred to another element and nothing is guessed. Finalisation leaves no action pending.

| Criterion | Result |
|---|---|
| **A29 synchronous capture within 2 ms** | Capturing handler 0.1 to 0.7 ms in every test, including on a 3,000-row table; intent handlers at most 0.4 ms. Asserted per action, not as a median |
| **A30 asynchronous resolution, measured** | Small pages 0.5 to 6.6 ms. Look-alike rows: 50 rows 10.4 ms, 300 rows 20.0 ms, **3,000 rows 374 ms** (122 ms when queued after a scripted click). Both 3,000-row results raised `locator_slow` |

| Required regression test | Outcome |
|---|---|
| Small pages; duplicate labels and nested buttons; dynamic ids | 10 of 10 verified before the action; 17 of 17 locators confirmed by the real Playwright library |
| 50, 300, 3,000 look-alike rows | Verified, each locator its own row's; handler under 1 ms; cost as above |
| Rapid consecutive clicks (20, no pause, page changes on each) | 20 actions in order; 13 verified, 7 unresolved in one run, 11 and 9 in another; none carries the other button's locator |
| Navigation immediately after a click | Pointed: verified before. Scripted: the check raced the navigation and won in the recorded run; if it loses the action is unresolved |
| DOM mutation immediately after a click | Scripted: unresolved (page changed). Pointed: verified with the button's name as it was when clicked |
| Target removal before verification | Unresolved (target removed); evidence still names what was clicked |
| High-volume interactions while the resolver is busy | 30 of 30 verified in order; the last waited 375 ms in the queue. 100 at once: 64 queued, 25 refused explicitly, 11 already verified |
| Cancellation and shutdown with pending locator work | Stopped in 174 ms; all 10 actions kept and settled as "recording ended" |

**What this does not solve.** Stated plainly, as asked:

- **The cost is moved, not removed.** A 3,000-row table still takes 374 ms of the page's thread per resolution. It now falls while the pointer rests or after the click, not inside the click. Input that arrives during a resolution waits for it; the wait is recorded per action (`input_delay_ms`).
- **Speculative work.** An element the pointer rests on is checked whether or not it is then clicked. *(Measured in the follow-up below, section 5.)*
- **Fast interactions on pages that react by changing.** With no pause between clicks, 7 to 9 of 20 actions were unresolved in the first measurement. *(Root cause and a speed matrix in the follow-up below, section 1.)*
- **A page that changes continuously** (DOM-driven animation, a ticking clock) keeps invalidating results; re-checks stop after four attempts and actions there will mostly be unresolved. **Not tested.**
- **What the mutation observer cannot see:** property changes (`value`, `checked`), style-only changes, and changes inside shadow roots other than the target's own. *(Mostly closed in the follow-up below, section 2; two boundaries remain and are pinned by tests.)*
- **Selecting from a `<select>` by keyboard** was verified after the action, not before, in the action test. *(Explained in the follow-up below, section 3: an artifact of how the test gave focus.)*
- When several actions are fired by one script, the handler time recorded for all but the last excludes the cost of sending its own report (the complete figure arrives too late to attach).

## Follow-up: locator reliability investigation

No architecture change. Per-action handler limit (A29, 2 ms) kept; the Playwright engine is still the only thing that verifies a locator; nothing is guessed or retargeted. Full suite: 154 passed. A13 stays OPEN. Day 3 not started.

"Checked ahead" below means the locator was resolved before the action, while the pointer was on the element or focus was in it.

### 1. Rapid interaction

**Root cause of the 13/20 and 11/20 results.** Not queue saturation: the queue never held more than one job. Each unresolved action has one of two recorded causes (`Action.ahead`, new), both ending in "the page changed before the target could be verified":

- *"the check ahead had not run yet"*: the check is posted at pointer-down and the click arrives about 1 ms later. With every core busy (those runs shared the machine with the parallel test suite) the check's task lost that race.
- *"checked ahead, but the page changed since"*: the previous click's handler changed the page, which correctly threw the result away, and the re-check lost the same race.

In both cases the click's own handler then changes the page, so the check after the action cannot vouch for the page as it was. So: delayed by scheduling, then invalidated by mutation. Never refused by the queue.

**Speed matrix** (20 pointer clicks, page changes on every click, idle machine; lead = pointer arrives before press, hold = press to release):

| Configuration | lead 0, hold 0 | any row with lead ≥ 20 ms or hold ≥ 20 ms |
|---|---|---|
| Check ahead, pointer must rest 40 ms (current) | 19 of 20 | 20 of 20 (7 rows) |
| Check ahead, no rest | 20 of 20 | 20 of 20 |
| No check ahead | 0 of 20 | 0 of 20 |

Same burst, zero pauses, all 24 hardware threads busy, 4 runs each: current setting 79 of 80 (an earlier set gave 73 of 80); no rest 80 of 80.

**Scripted clicks** (`element.click()`, no pointer, no focus): on a page that changes on click, 0 of 20 with or without checking ahead, each with the cause "no pointer or focus signalled this element". On a page that does not change, 20 of 20.

**Does checking ahead reduce unresolved actions?** Yes, and it is the whole effect: on a page that reacts to a click by changing, 0 of 20 without it at every speed, 19 to 20 of 20 with it.

**Can scheduling prioritise likely actions without adding handler latency?** Two things were tried. Posting the pointer-down check as a `user-blocking` task: 76 of 80 against 73 of 80, no reliable gain, removed. Starting the check when the pointer arrives instead of after a 40 ms rest: closes the machine-speed gap under contention, but costs 2.5 to 4 times the work when the pointer sweeps across elements (section 5). Handler time is unaffected either way (0.2 to 0.8 ms). **Kept at 40 ms**: a person's click is 20 of 20 already, and the case it would fix is automated input at machine speed on a saturated CPU.

### 2. Mutation detection

A locator checked ahead is now discarded, and a check after the action refused, when any of these happened in between:

| Change | How it is detected | Test |
|---|---|---|
| Input `value` set by a script | property compared at the action (the action's own typed value is exempt) | `input_value_property_changes` |
| `checked` set by a script (checkbox, radio) | property compared (the click's own flip is exempt) | `checkbox_and_radio_checked_property_changes` |
| Style sheet added, removed, disabled, or a rule added or removed | sheet and rule counts compared at the action | `style_only_changes` |
| Inline style or class change | already a mutation record | `style_only_changes` |
| Change inside any open shadow root on the page | all open roots are found and watched when a check runs | `open_shadow_dom_mutations_and_host_changes` |
| Attribute change on a shadow host | mutation record | same |

Conservative rule added: if the page has an open shadow root that was not being watched when an action happened, a check after the action is refused ("a shadow root on the page was not being watched"). Cost: on pages built from web components, an action that was not checked ahead is unresolved.

**Boundaries that remain**, each pinned by a test that fails if it is ever closed:

- **A declaration edited inside an existing rule** (`rule.style.display = ...`). Nothing reports it. `gap_style_edit_inside_a_rule_on_another_element_is_not_detected`: a hidden look-alike revealed this way leaves a verified locator that matches two elements. The same applies to changes driven by pseudo-classes, media queries and animations.
- **A shadow root attached after the check.** `gap_shadow_root_attached_after_the_check_is_not_detected`.

Both would need the page to be examined inside the event handler. That was tried for visibility (`checkVisibility`) and measured at **10.6 ms in one handler** on a 300-row page, because it forces a style recalculation; it was removed to keep A29. Affected actions cannot be identified without that read, so they cannot be marked unresolved either. Day 4 replay verification is what catches a locator that is wrong for either reason.

### 3. Keyboard `<select>` anomaly

Cause: the test, not the recorder. The test called `focus()` from a script. In a window that does not have focus (`document.hasFocus()` is false) that fires no `focusin`, so the recorder had nothing to check ahead. The first key press then focuses the page, and the sequence is `focusin`, `keydown`, `input`, `change` with nothing in between.

Correct sequence when focus arrives as a person's does: `focusin` (on Tab or click), a pause, then `keydown`, `input`, `change`. The select is then verified **before** the action.

`keyboard_select_event_sequence` asserts both sequences and both outcomes. The action test now reaches the select with Tab and asserts "before".

### 4. Queue saturation

- Every refused action is in the session as an action with `Unresolved { reason: "too many actions were waiting for a locator" }` plus a `locator_unverified` warning. Asserted: 131 clicks counted by the page, 131 actions in the session, none pending.
- Oldest first: the 64 places went to the earliest actions; no later action is served ahead of a refused one. Asserted.
- A generated test cannot skip them silently: `tf_analyze::step_blockers` lists every action without a verified locator and every interaction the recorder saw but does not record. The generator (Day 3) must stop on or flag each entry. Unit-tested, including "verified" with no usable locator.
- Memory: the queue is capped at 64. **Found and fixed:** the set of checked elements was unbounded on a page that never changes. Now capped at 256, oldest forgotten first. `memory_held_in_the_page_is_bounded`: 600 different elements clicked, 256 remembered, and a forgotten one is re-checked correctly.

### 5. Cost of checking ahead

Now counted per session (`Stats.speculative_checks`, `speculative_ms`, `speculative_unused`).

300 look-alike rows (about 12 to 20 ms per check). The pointer passes over 20 buttons, then 3 are clicked at a person's pace:

| Pointer rest before a check | Dwell per button | Checks | Engine time | Never used | Clicks verified |
|---|---|---|---|---|---|
| 40 ms (current) | 5 ms | 6 | 119 ms | 2 | 3 of 3 |
| 40 ms | 25 ms | 8 | 143 ms | 4 | 3 of 3 |
| 40 ms | 80 ms | 23 | 279 ms | 19 | 3 of 3 |
| none | any | 23 | 268 to 273 ms | 19 | 3 of 3 |
| no checking ahead | any | 0 | 0 | 0 | **0 of 3** |

- Page load: no effect. Nothing is checked and the engine is not even loaded until the first pointer or focus signal. Budgets, 3 idle runs: page load +9.8 / +9.6 / +9.3 ms, per call +0.44 / +0.43 / +0.42 ms.
- Interaction: input held up by a running check at most 2.6 ms in these runs; handlers at most 1.0 ms.
- Worst case is a slow sweep over many expensive elements: 19 of 23 checks wasted, 279 ms of the page's thread over 1.8 s.

The evidence supports keeping it: it is the difference between 0 and all actions verified on pages that react to clicks.

### Recommendations

1. Keep checking ahead, with the 40 ms rest.
2. Day 3 generator must call `step_blockers` and refuse or flag, never skip.
3. Treat scripted clicks on reactive pages as unresolved by design; the reason is recorded.
4. Leave the two style and shadow-root boundaries to Day 4 replay verification, and list them as limitations in the README.
5. Measure on a real web-component application before deciding whether the shadow-root rule is too conservative.

### Not done

- No real application measured: every figure is from fixtures.
- A page that changes continuously is still untested.
- A13: ten consecutive idle runs still not done (3 of 3 here, margin 0.2 to 0.7 ms).
- Tables are single runs per cell except the contention rows (4 each).

Reproduce the tables: `cargo test -p tf-capture --test investigate -- --ignored --nocapture --test-threads=1`.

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

1. A13: ten consecutive idle invocations still to be run.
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
