# Press boundary, phase B: O3 implemented

**Date:** 2026-11-22
**Scope:** Phase B of [the press-time locator checks proposal](../proposals/press-time-locator-checks.md). O3, as worded in the proposal's section 6, is implemented in `recorder.js`, with the tests and runs that show what it does.
**Status:** not committed, not pushed. Every change is in the working tree for review.

## Summary

**The rule.** For an action a trusted press produces, only two things may verify it:
- a check made before pointer-down that still holds;
- A30's press-start entry, under all of A30's existing conditions.

A check made after pointer-down never verifies that press's actions. If neither of the two exists, the action is checked from the queue as before, but only if the recorder saw no change between pointer-down and that check. Otherwise it is `unresolved`, with the reason "the press changed the page, and no check from before it verifies this action".

**The change.**
- It is in `recorder.js` only: 13 lines of code added and 5 removed, plus comments.
- There is no session-format change and no new field. The reason is free text, like the existing ones.
- Two counters stand in for the proposal's timestamps.
- Two additions were needed beyond the sketch, so that the recorder sees every change a press makes:
  - the page is watched from pointer-down;
  - it is not unwatched during a press.

  Each is shown necessary by a test that fails without it (section 5).

**The defect is gone in the synthetic tests.**
- With HEAD's recorder, 24 verified locators were wrong on the page the replay acts on: the page before the press. Examples are "Saving…", "Paying", and a `getByRole` matching two buttons.
- With O3, 0 are wrong. All 80 verified locators find exactly the recorded element there, checked with the real Playwright library.

**Valid evidence is kept.**
- The reference workflows were run as in Phase A: 40 recordings, fast and 50 ms presses. They give exactly Phase A's results, action for action:
  - 460 actions: 100 `before_action`, 320 `at_press_start`, 40 `unresolved`;
  - 0 differences;
  - none of the 420 verified actions lost.
- Workflow 2's step 6 now has O3's reason, as predicted. Step 5 keeps its queue reasons.
- Port 3001 received 0 connections in every replay.

**What it costs.** On the synthetic pages, 27 results that HEAD verified, and that happened to be right, are now `unresolved`. Each comes from a press that changed the page with no evidence from before it. That is the rule as worded.

**Checks.**
- **The full suite:**
  - first run: 230 passed, 1 failed, 13 ignored. The failure was in `deadlines.rs`, which presses nothing. It passed in all 9 runs since.
  - second run: 231 passed, 0 failed, 13 ignored.
- **Clippy:** the 16 known warnings, none in the changed files.
- **rustfmt:** 31 more differences in a repository that is not rustfmt-clean.

**A29 was exceeded 4 times.** A capturing handler took more than 2 ms in 2 of 40 reference recordings (2.10 and 2.30 ms, each a single action) and in 2 of 22 synthetic runs (2.00 and 2.10 ms). The cause was not established. A run of 10 recordings with HEAD's recorder alternated with 10 with O3's showed the same distribution: median 0.3 ms, maximum 0.7 and 0.8 ms. Section 9 has the details.

**Not done:**
- the DESIGN.md wording and ledger row, left for the owner (11.4);
- the proposal's V1 (as written) and V8.

## 1. Repository state

| | At the start | At the end |
|---|---|---|
| Branch | `development` | `development` |
| HEAD | `30f677280ba19a0f5a64dd275fefcd50474de283` | the same; nothing committed |
| Staged | nothing | nothing |
| Modified | nothing | `crates/tf-capture/src/recorder.js`, `crates/tf-capture/src/testkit.rs`, `crates/tf-capture/tests/check-locators.mjs`, `crates/tf-capture/tests/press.rs`, `crates/tf-cli/tests/replay.rs` |
| Untracked | `docs/proposals/press-time-locator-checks.md`, `docs/validation/phase0-deadline-validation-2026-11-22.md`, `docs/validation/press-boundary-phase-a-2026-11-22.md` | the same three, plus `crates/tf-capture/tests/boundary.rs` and this report |

**The three documents are unchanged.** SHA-256 at the start and at the end:
- the proposal: `c947f0f39dd519c8…`;
- the Phase 0 report: `8a998f726b440a69…`;
- the Phase A report: `2122c543f0867737…`.

**Lines changed:**

| File | Added | Removed |
|---|---|---|
| `recorder.js` | 25 | 10 |
| `testkit.rs` | 15 | 0 |
| `check-locators.mjs` | 8 | 0 |
| `press.rs` | 37 | 13 |
| `replay.rs` | 5 | 1 |
| `boundary.rs` (new) | 434 | |

**Outside the repository:**
- **`reference/rwa`:** `data/database.json` differs from its committed version, as after every run of the reference tests.
- **Test working directories:** the repository's tests write them under the system temp folder (`tf-tests`). The roughly 600 made during this phase were left there, as the tests leave them, alongside the roughly 5,800 from earlier runs.
- **Scratch work** for this phase (drivers, parsers, logs, two test executables) was kept in a scratch directory outside the repository and deleted at the end.

## 2. What changed, and why

### `crates/tf-capture/src/recorder.js` (the rule)

25 lines added and 10 removed. Of these, 13 added and 5 removed are code; the rest are comments.

| Where | Change | Why |
|---|---|---|
| state, line 80 | `let seen = 0, pressed = 0;` | Two counters: the changes the recorder has seen, and the trusted presses begun. O3 compares counters, never times. |
| `changed()`, line 108 | `seen++` | Every change the recorder sees goes through `changed()`: mutation records from the observer, records taken by `flush()`, and the style-sheet signature. |
| `keep()`, line 71 | `entry.pressed = pressed` | Each check records how many presses had begun when it was made. A check made during press *n* has `pressed >= n`. |
| pointer-down listener, lines 309–311 | the pressed element `t` and the blurred field `field` are stored in `press`, with `n: ++pressed` and `seen`. `watch()` is called on both first. | The press's number, and the count of changes seen before it, after the existing `flush()` and before any page handler. The two elements are what A30 already uses to decide that an action came from this press. `watch()`: see 11.2. |
| `run()`, lines 166–167 | the observer is not disconnected while `press` is set | So that no change made during a press goes unseen (11.3). |
| `begin()`, line 245 | `p`: the press that produced this action, or none | A30's existing definition, unchanged (section 3, D). |
| `begin()`, line 246 | a cached check with `pressed >= p.n` is not used | O3: a check made after pointer-down never verifies the press's actions. |
| `begin()`, lines 249–253 | A30's press-start entry, rewritten to use `p` | The same conditions as before: an entry held at pointer-down, the same element, the same evidence, used once, and state drift checked after. |
| `begin()`, line 264 | if no evidence was used and `seen > p.seen`: `unresolved`, with the reason | O3: the press changed the page, and nothing from before it verifies the action. This comes before the queue-length check, so it is reported for what it is. |
| header comments, lines 28–33 and 298–299 | the rule, in words | |

Nothing else in the recorder changed. In particular, these are as they were:
- the queue check in `run()` (removed target, `job.changed`, state drift, shadow roots);
- `flush()`, `watch()` and the style-sheet signature;
- the speculative checks and their scheduling;
- the `ahead` text;
- pending-task and shutdown handling;
- every event listener and its order.

### Tests and test helpers

| File | Change |
|---|---|
| `crates/tf-capture/src/testkit.rs` | `press_held(x, y, hold)`: press, spin until `hold` after the press was sent, release. It is test-only, like the rest of `testkit`. |
| `crates/tf-capture/tests/check-locators.mjs` | An optional `wrong` list per case. Each entry is a locator that must **not** find the target alone on the page as it was before the press. `locators.rs` does not use it. |
| `crates/tf-capture/tests/boundary.rs` | New: V2 to V6 and the boundary cases, each under four press lengths (section 4). |
| `crates/tf-capture/tests/press.rs` | A30's existing cases, unchanged, now also run with every press held 50 ms. |
| `crates/tf-cli/tests/replay.rs` | `person_clicks` holds each press for `TF_PRESS_HOLD_MS` when it is set, and presses as before when it is not. This is how the reference workflows were run at 50 ms (section 6). |

## 3. How the implementation follows O3

The approved wording, in the proposal's section 6:

> For actions a trusted press produces (the click that ends the press, and the `change` of a text field that the press blurs), only evidence established before the press began may verify them:
> - a check made before pointer-down that still holds when the action is reported (`before_action`); or
> - a check that held at pointer-down, under the existing press-start conditions (`at_press_start`).
>
> A check made after pointer-down never verifies them. If neither exists, the action is checked from the queue after it (`after_action`) only if no change was seen between pointer-down and that check; otherwise it is `unresolved`, with the reason.

**A. A check made before pointer-down that still holds.**
- It is the cache entry, as before, with `pressed < p.n`.
- It holds only if no change was seen since it was made, because every change clears the whole cache. That is unchanged.
- Its state is compared with the target's (`differs`) after that. An entry with drift is not used. That is also unchanged.
- Tests: V3, and V5 drift on a check made before pointer-down.

**B. A30's press-start entry.**
- It is used only when nothing else is ready, as before.
- It needs an entry held at pointer-down (`holds()`, unchanged), the same element, the same evidence, and no state drift, and it is used once.
- None of these conditions was changed or weakened. The only difference is that a check made during the press no longer hides it (V4 reveals a look-alike).
- "Save" renamed "Saving…" during the press is refused by the evidence condition, as before. It then becomes `unresolved`, where HEAD gave `before_action` "Saving…" (V2, checked before).
- Tests: V4, V5, V6, and `press.rs`.

**C. A check made after pointer-down never verifies them.**
- **Before pointer-down or after it** is decided by the counters `pressed` and `p.n`.
- **Whether the page changed since pointer-down** is decided by `seen` and `p.seen`.
- **The queue, when nothing is held:** if no change was seen between pointer-down and the action, the action is queued exactly as before. Its queue check fails on any change after the action (`job.changed`), as before. Together the two cover the whole span from pointer-down to the queue check, as the wording requires.
- **Timing:** no timestamp and no threshold is involved.
- Tests: V2, the "only after pointer-down" cases, and the boundary cases.

**D. Which actions are press-produced.**
- **Unchanged from A30:**
  - a trusted `click` with `detail > 0` on the element pressed, dispatched before the task after pointer-up;
  - a trusted `change` of the text field that had focus at pointer-down, reported during the press while the field is no longer focused.
- **The only difference:** A30 recognised these only when a check had been held at pointer-down. O3 also needs them when nothing was held, so the two elements are kept in `press` either way.
- **Not press-produced:** a keyboard click, a script's `.click()`, a click on another element, and any action with no press keep the rule before. Test: the actions no press produced.

**The constraints in the brief:**

| Constraint | How it is met |
|---|---|
| Small and local | `recorder.js` only; 13 lines of code added and 5 removed. |
| Ordering and attribution | Untouched. No event listener was added, removed or reordered. |
| No timing thresholds; no timestamps in place of ordering | Two counters, compared. |
| The counter misses no change the recorder has observed | `begin()` calls `flush()` before comparing, as it did. The pointer-down listener takes its snapshot after its own `flush()`. The page is watched from pointer-down (11.2), and not unwatched during the press (11.3). |
| The pointer-down flush, then the snapshot | In that order (line 307, then line 311). |
| A cached check is not reusable across a disqualifying change | A change clears the cache, as before. A check made during the press is refused for that press's actions. |
| Pending tasks and shutdown | Not changed. |
| No extra handler work unless necessary | Per action: two comparisons. Per press: up to two `watch()` calls, which do nothing when the page is already watched. Section 9 has the measured times. |
| Nothing ambiguous becomes verified | O3 removes one kind of evidence (checks made after pointer-down) and adds a way to be `unresolved`. An action it does not make `unresolved` is verified only by a path that existed before: a check from before the press, A30's entry, or the queue. |
| No session-format change | None. The reason is free text; `resolution.when` keeps its four values. |

## 4. Tests, and what each proves

### `boundary.rs` (new)

**How it runs.**
- **The page.** Each case is a page with a button `#t` and, for some cases, a text field `#f` that is focused and typed into first. Each case is pressed four ways, in one recording per test:
  - **Fast:** as `press_at`;
  - **Held 50 ms** and **held 150 ms:** `press_held`;
  - **Until checked:** released only once the recorder has cached a check made after pointer-down. Polling the recorder's cache size proves such a check existed when the click was reported. Cases marked "late" assert this.
- **Press lengths.** Each is measured in the page by a listener independent of the recorder, and printed with its result (section 5).
- **Three recorder settings.**
  - **Ahead:** the defaults. The pointer rests first, so the element is checked before the press.
  - **Only after pointer-down:** checks ahead on, rest timer 60 s. The pointer is moved away before the page is installed, and reaches `#t` with the press itself, so the first check of `#t` is made after pointer-down.
  - **Off:** no checks ahead. Only the queue verifies.
- **Results.** The expected result per action is exact: when it was verified, or `unresolved` with the exact reason and no locator.
- **The independent check.** Every verified locator is resolved with the real Playwright library on the page as it was **before the press**: the same page, its scripts, and any change made before the press, but not the press. It must find exactly the recorded element, by its code and by its selector.
  - Each `wrong` locator must not find the target alone on that page. These are the locators a check made after pointer-down records.
- **Handler times.** These are asserted at the end, against the 2 ms budget (A29).

**What each case proves:**

| Case | Setting | Expected (all four presses) | What it proves |
|---|---|---|---|
| V2 self-renaming button, checked before | Ahead | `unresolved`, O3 | The defect. "Saving…" may not be verified; A30's evidence condition refuses the held check. |
| V2 self-renaming button, not checked before | Only after pointer-down | `unresolved`, O3 | The same, with no check before the press. |
| V3 a press that changes nothing | Ahead | `before_action` | A valid check from before the press still verifies. |
| V3 a typed field, then a press that changes nothing | Ahead | `before_action`, `before_action` | The same for the fill and the click of one press. |
| V4 the press reveals a look-alike | Ahead | `at_press_start`, `getByRole(… 'Pay')` | A check made during the press, which saw the look-alike, no longer hides A30's entry. |
| V4 the press hides a look-alike | Ahead | `at_press_start`, `locator('[id="t"]')` | The locator from before the press, not `getByRole(… 'Pay')`, which matches two elements before the press. |
| V4 the press reveals a look-alike, not checked before | Only after pointer-down | `unresolved`, O3 | No evidence from before the press, and the press changed the page. |
| V5 a ripple only | Ahead | `at_press_start` | A30 unchanged: the target's evidence is the same. |
| V5 the press changes its target's text | Ahead | `unresolved`, O3 | A30's evidence condition (text), then O3. |
| V5 the press changes its target's attribute | Ahead | `unresolved`, O3 | A30's evidence condition (attributes), then O3. |
| V5 the press moves its target among its siblings | Ahead | `unresolved`, O3 | A30's evidence condition (the element's position), then O3. |
| V5 state drift on the press-start entry | Ahead | `unresolved`, O3 | A checkbox ticked by the press's script: A30's entry fails on state drift, and the press changed the page. |
| V5 state drift on a check made before pointer-down | Ahead | `after_action` | The drifted check is not reused. Nothing else changed, so the queue verifies. |
| V5 the press replaces, moves or removes its target | Ahead | no click | This Chrome dispatches no click, so nothing is recorded and nothing can be verified wrongly (below). |
| V6 a typed field, a press that changes the page, both held | Ahead | `at_press_start`, `at_press_start` | A30 for the fill and the click. |
| V6 a typed field, no check held, a press that changes the page | Off | `unresolved` O3, `unresolved` O3 | Neither the fill nor the click is verified on the page after the press. |
| V6 a typed field, no check held, a press that changes nothing | Off | `after_action`, `after_action` | The queue verifies when nothing changed. |
| A check voided by a change before the press | Ahead | `before_action` or `after_action` | A change before the press voids the old check. Either result is right: which one depends only on whether the resolver's own re-check ran before the press. The locator must be true of the page before the press, and `getByRole(… 'Pay')` (two matches then) must not be it. |
| A press that changes nothing, not checked before | Only after pointer-down | `after_action` | A check made during the press is refused even when nothing changed. The queue verifies. |
| The click's handler changes the page | Only after pointer-down | `unresolved`, "the page changed before the target could be verified" | The queue check runs after a change the action made, as before. |
| The fill's queued check runs after a change | Off | `unresolved` (queue reason), `unresolved` O3 | The fill's pending queue check runs after its own handler's change. The click comes after a change seen since pointer-down. |
| Nothing cached mid-press, then the mouseup renames the button | Off | `unresolved` for a queue reason (state drift, or the rename when the check runs after it), then `unresolved` O3 | The page stays watched until the press ends (11.3). |
| Actions no press produced: keyboard click, Enter in a field, a script's click | Ahead | as before O3 | D: the rule before applies. |

**Replace, move or remove.** In all 12 presses (3 changes × 4 press lengths), the page saw the press, and no `click` was dispatched anywhere: a window listener counted 0. The test asserts that each press reached the page, and checks every click that does occur. It found none.

### `press.rs` (A30's existing cases)

- The 11 cases are unchanged, with the same assertions (6 verified at the press).
- They now run twice: as before, and with every press held 50 ms.

### Existing tests

- `mutation.rs` is unchanged.
- `style_only_changes` (a change before the press that only pointer-down's `flush()` sees) is now deterministic (section 5).

## 5. Synthetic results, with the locators checked at the replay point

### The same tests, before and after the change

- **HEAD's recorder.** The final test files, run once against `recorder.js` as it is at `30f6772`. The file was swapped in for the run and restored afterwards, and its hash was checked.
- **O3's recorder.** The final run before the full suite (sections 5 and 8 give the repeat counts).
- **Notation.** B `before_action`, P `at_press_start`, A `after_action`, U `unresolved`. "×4" means the same under all four presses; otherwise the four results are given in the order fast / 50 ms / 150 ms / until checked.

| Case | Action | HEAD | O3 |
|---|---|---|---|
| V2 self-renaming button, checked before | click | B `getByRole('button', { name: 'Saving…' })` ×4 — **wrong** | U O3 ×4 |
| V2 self-renaming button, not checked before | click | A / B / B / B `getByRole('button', { name: 'Saving…' })` — **wrong** | U O3 ×4 |
| V3 a press that changes nothing | click | B `getByRole('button', { name: 'Pay' })` ×4 | B, the same ×4 |
| V3 a typed field, then a press that changes nothing | fill | B `getByRole('textbox', { name: 'Note' })` ×4 | B, the same ×4 |
| | click | B `getByRole('button', { name: 'Save' })` ×4 | B, the same ×4 |
| V4 the press reveals a look-alike | click | B `locator('[id="t"]')` ×4 | P `getByRole('button', { name: 'Pay' })` ×4 |
| V4 the press hides a look-alike | click | B `getByRole('button', { name: 'Pay' })` ×4 — **wrong** (2 matches) | P `locator('[id="t"]')` ×4 |
| V4 the press reveals a look-alike, not checked before | click | B `locator('[id="t"]')` ×4 | U O3 ×4 |
| V5 a ripple only | click | P `getByRole('button', { name: 'Pay' })` ×4 | P, the same ×4 |
| V5 the press changes its target's text | click | A `getByRole('button', { name: 'Paying' })` ×4 — **wrong** | U O3 ×4 |
| V5 the press changes its target's attribute | click | A `getByTestId('paying')` ×4 — **wrong** | U O3 ×4 |
| V5 the press moves its target among its siblings | click | B `getByRole('button', { name: 'Pay' })` ×4 | U O3 ×4 |
| V5 state drift on the press-start entry | click | A `getByRole('checkbox', { name: 'Remember me' })` ×4 | U O3 ×4 |
| V5 state drift on a check made before pointer-down | click | A `getByRole('checkbox', { name: 'Remember me' })` ×4 | A, the same ×4 |
| V6 a typed field, a press that changes the page, both held | fill | P `getByRole('textbox', { name: 'Note' })` ×4 | P, the same ×4 |
| | click | P `getByRole('button', { name: 'Save' })` ×4 | P, the same ×4 |
| V6 a typed field, no check held, a press that changes the page | fill | A `getByRole('textbox', { name: 'Note' })` ×4 | U O3 ×4 |
| | click | A `getByRole('button', { name: 'Save' })` ×4 | U O3 ×4 |
| V6 a typed field, no check held, a press that changes nothing | fill | A `getByRole('textbox', { name: 'Note' })` ×4 | A, the same ×4 |
| | click | A `getByRole('button', { name: 'Save' })` ×4 | A, the same ×4 |
| A check voided by a change before the press | click | A / B / B / B `locator('[id="t"]')` | A `locator('[id="t"]')` ×4 |
| A press that changes nothing, not checked before | click | A / B / B / B `getByRole('button', { name: 'Pay' })` | A, the same ×4 |
| The click's handler changes the page | click | U (queue: page changed) / B / B / B `getByRole('button', { name: 'Pay' })` | U (queue: page changed) ×4 |
| The fill's queued check runs after a change | fill | U (queue: page changed) ×4 | U (queue: page changed) ×4 |
| | click | A `getByRole('button', { name: 'Save' })` ×4 | U O3 ×4 |
| Nothing cached mid-press, then the mouseup renames the button | fill | U (queue: state drift) ×4 | U (queue: state drift) ×4 |
| | click | A `getByRole('button', { name: 'Saving…' })` ×4 — **wrong** | U O3 ×4 |
| Keyboard click; Enter in a field (fill, key press); a script's click | | A; B, A; B | the same |

**HEAD's results vary between runs where they depend on timing.** In an earlier run with HEAD's recorder:
- the V6 fill above was `unresolved` under the fast press;
- "V4 reveals, not checked before" was `after_action` under the fast press.

O3's results were the same in every run.

### The locators, resolved by Playwright on the page before the press

| | HEAD's recorder | O3's recorder |
|---|---|---|
| Verified locators that find exactly the recorded element | 138 | 80 |
| Verified locators that do **not** (wrong at the replay point) | **24** | **0** |
| `wrong` locators (what a check after pointer-down records) that find the target alone | 0 of 28 | 0 of 28 |

**The 24 wrong locators on HEAD,** 4 per case (one per press length), all reported as verified:

| Case | Locator HEAD reported | On the page before the press |
|---|---|---|
| V2, checked before | `getByRole('button', { name: 'Saving…' })` | 0 elements |
| V2, not checked before | `getByRole('button', { name: 'Saving…' })` | 0 elements |
| V4, the press hides a look-alike | `getByRole('button', { name: 'Pay' })` | 2 elements |
| V5, the press changes its target's text | `getByRole('button', { name: 'Paying' })` | 0 elements |
| V5, the press changes its target's attribute | `getByTestId('paying')` | 0 elements |
| Nothing cached mid-press, then the mouseup renames the button | `getByRole('button', { name: 'Saving…' })` | 0 elements |

**With O3, every verified locator finds exactly the recorded element on the page before the press, by its code and by its selector.**

### What O3 costs here

These HEAD results were verified, and Playwright found them true of the page before the press. They are now `unresolved`: the press changed the page, and no evidence from before the press existed. This is the rule as worded. No relevance was judged.

| Case | Results lost |
|---|---|
| V6, no check held, a press that changes the page (fill and click) | 8 |
| The fill's queued check runs after a change (the click) | 4 |
| V5, the press moves its target among its siblings | 4 |
| V5, state drift on the press-start entry | 4 |
| V4, the press reveals a look-alike, not checked before | 4 |
| The click's handler changes the page | 3 |
| **Total** | **27** |

**The reason they were right on HEAD.** In each case, what the press changed happened not to affect the locator: a ripple, another element's text, a sibling inserted before the target, a checked state. Nothing HEAD's recorder recorded told these apart from the 24 wrong results, which came from exactly the same situation.

**Changed but still verified:**
- V4 reveals a look-alike: from B with a locator made during the press, to P with the locator from before it.
- A press that changes nothing, not checked before: from a mix of A and B, to A every time.
- A check voided before the press: also from a mix of A and B, to A every time.

### Press lengths as the page measured them

From the recorder-independent log in the page, in the final run:

| Press | Length |
|---|---|
| Fast | 1.3–4.7 ms |
| Held 50 ms | 49.8–50.3 ms |
| Held 150 ms | 149.8–150.3 ms |
| Until checked | from 3.9 ms; up to 5.0 s in the recording with no checks ahead, where nothing is ever cached and the poll runs to its limit |

### What happens without each addition

The recorder was changed for one run each, then restored, and its hash was checked.

| Taken out | What failed | What it shows |
|---|---|---|
| `watch()` at pointer-down | 2 of 5 tests. The first press of the recording with checks only after pointer-down (V2, not checked before, fast) was `after_action` `getByRole('button', { name: 'Saving…' })`: 0 elements on the page before the press, and Playwright failed it. The first press of the recording with no checks ahead (V6, the press that changes the page) gave its fill `after_action`. | The counterexample in 11.2. The first press of each of these recordings is pressed on a page nothing was watching. |
| No disconnect during a press | 1 test. "Nothing cached mid-press, then the mouseup renames the button": the click was `after_action` `getByRole('button', { name: 'Saving…' })` under all four presses, and Playwright failed all 4. | 11.3. |

### Repeatability

- **`boundary.rs`, with the final code:** 7 runs in a row, all 5 tests passed and Playwright found nothing wrong. That is 5 runs on their own and 1 in each full suite.
- **Before the final code:**
  - **The first 4 runs after the recorder change** failed: 3 on the first setup problem below, and 2 on the handler budget (section 9). One run had both.
  - **Runs 5 to 17** passed, except run 14, which hit the second problem below.
- **Two kinds of failure while the tests were being written,** both investigated and both in the test setup, not the recorder:
  - **A check made before the press in the setting meant to have none.**
    - First, the 30 ms re-check that follows a change (here, installing the page) found the pointer already resting on `#t`.
    - Second, after the pointer stopped resting first, Chrome's own hover update after the install still pointed the recorder at `#t`, because the previous press had left the pointer exactly there.
    - Both are fixed in the setup: the pointer is moved away before the install, and reaches `#t` only with the press. Each failing result was a correct `before_action` from a valid check made before the press.
  - **The fill's reason in a fast press,** in the "nothing cached" case. The queue check ran after the mouseup's rename and failed for that reason instead of the state drift. Both are the unchanged queue's reasons. The case now accepts exactly those two for the fill, and still requires O3's reason for the click.
- **`press.rs`, both variants:** passed, each with 6 verified at the press (the test's own count, unchanged). Slowest handlers 0.30 and 1.00 ms capturing, 0.60 ms intent.
  - On HEAD's recorder, both variants also passed.
- **`mutation.rs`:** 10 runs, all 6 tests passed every time. `style_only_changes` was `after_action` with `locator('#save')` in all 10. The proposal's section 6 describes this case today as "`before_action` or `after_action`, depending on timing".

## 6. The reference workflows, against Phase A

**Run as Phase A was:**
- 40 recordings, one test process at a time;
- 10 rounds, each of four recordings: workflow 1 with fast presses, then with 50 ms presses, then workflow 2 with each;
- each the repository's own test, run as `cargo test -p tf-cli --test replay <test> -- --ignored --nocapture --exact`, with `TF_PRESS_HOLD_MS=50` for the 50 ms condition.

**Every run passed and ended normally.** Wall times: workflow 1, 48.0–51.7 s; workflow 2, 56.0–58.0 s.

| | Phase A (40 recordings) | Phase B, O3 implemented (40 recordings) |
|---|---|---|
| Actions | 460 | 460 |
| `before_action` | 100 | 100 |
| `at_press_start` | 320 | 320 |
| `after_action` | 0 | 0 |
| `unresolved` | 40 (workflow 2, steps 5 and 6) | 40 (the same steps) |
| Verified per run | workflow 1: 13 of 13; workflow 2: 8 of 10 | the same in every run |
| Verified at the press, per run (the recorder's own count) | 10 and 6 | 10 and 6 in every run |

**Per action:**
- **All 460 actions have the step-for-step result Phase A recorded,** in every run of both conditions. 0 differences.
- **None of the 420 verified actions was lost or changed.**

**Workflow 2, the two unresolved steps:**
- **Step 5,** the search box's fill: `unresolved` for the queue's own reasons, as in Phase A. "The target was removed before it could be verified" in 9 runs, and "the page changed before the target could be verified" in 11. That is the same split as Phase A's.
- **Step 6,** the click on the contact row: `unresolved` in all 20 runs, now with O3's reason, "the press changed the page, and no check from before it verifies this action". In Phase A it was "the target was removed". This is the one change Phase A predicted.

**Generation and replay,** as in Phase A in every run:
- **Workflow 1:** generated `complete`, and the replay `passed`. 13 of 13 actions ran, and every target was proven to be the recorded element.
- **Workflow 2:** generated `incomplete`, and the replay `incomplete`, because steps 5 and 6 are not generated.

## 7. Isolation

- **Port 3001:** 0 connections during every replay, with the API stopped, in all 40 recordings and the 20 recordings of section 9.
- **The file server:** 0 requests that were not files or pages.
- **No leftovers.** Before and after every run, nothing test-owned was running: no test Chrome, no Node process of the tests or the API, and no listener on ports 3000 or 3001. The check looked at command lines and listeners, as in Phase A.
- **The check works.** As a positive control, it was sampled 32 s into a recording. It found 13 test-owned processes (the API's `ts-node`, and the test Chrome's processes) and the listeners on both ports.

## 8. Full suite, rustfmt and Clippy

**`cargo test --workspace --no-fail-fast`, run twice:**

| Run | Result | Time |
|---|---|---|
| 1 | 230 passed, **1 failed**, 13 ignored | 9 min 37 s |
| 2 | **231 passed, 0 failed**, 13 ignored | 9 min 16 s |

- **The 231** include `boundary.rs` (5) and the new 50 ms variant in `press.rs` (1).
- **The failure in run 1** was `deadlines.rs::the_snapshot_is_bounded_and_says_what_it_could_not_collect`, a Phase 0 test of the test helpers' own deadlines.
  - **Where it failed:** in its second part, which closes the browser and expects every command to fail at once with "connection closed". The command waited for its reply until the 1 s deadline instead, so the connection had not yet been seen as closed.
  - **What O3 has to do with it:** the test presses nothing, so the O3 code in the pointer-down listener and in `begin()` never runs in it.
  - **Since then:** it passed 5 times on its own (that part took 2.0 s, against its 3 s limit), 3 times with its whole file, and in run 2. The Phase 0 report had 10 runs of the file, all passed.
  - **Cause:** not established.
- **`cargo fmt --all -- --check`:** the repository is not rustfmt-clean. HEAD, extracted with `git archive`, has 969 differences; the working tree has 1,000. The 31 more:
  - 21 in the new `boundary.rs`, which is written in the existing style;
  - 9 because rustfmt reports the unchanged `tests/common/mod.rs` once more for each test file that includes it;
  - 1 for the new `match` in `replay.rs`.

  `press_held` adds none. `cargo fmt` was not run, because it would rewrite the whole repository.
- **`cargo clippy --workspace --all-targets`:** 16 warnings, the same as the Day 8 ledger:
  - `tf-verify` 3, `tf-codegen` tests 8, `tf-cli` tests `perf` 2 and `record` 1, `tf-redact` 1, `tf-capture` `network.rs:428` 1;
  - none in a file this change touches.

## 9. A29

A29: every recorder handler must finish within 2 ms, measured per action and reported as a maximum.

| Where | Runs | Slowest capturing handler per run | Slowest intent handler per run |
|---|---|---|---|
| Reference workflows (section 6) | 40 | 0.30–2.30 ms; **2 runs over 2 ms** | 0.60–1.10 ms |
| The same workflow, HEAD's recorder alternated with O3's | 10 + 10 | HEAD 0.40–0.70 ms; O3 0.40–0.80 ms | HEAD 0.70–1.00 ms; O3 0.70–0.90 ms |
| `boundary.rs` with O3, every run | 22 | up to 2.10 ms; **2 runs at 2.00 and 2.10 ms** | up to 1.70 ms |
| `boundary.rs` with O3, the last 18 runs | 18 | up to 1.10 ms | up to 1.10 ms |
| `press.rs` with O3 | 1 | 0.30 and 1.00 ms | 0.60 ms |
| Phase A, for comparison | 72 | 0.30–1.60 ms | 0.70–1.40 ms |

**The two reference runs over 2 ms** were each one action. The sessions record every action's time:
- workflow 1, 50 ms presses, round 3: the routing-number fill took 2.30 ms. It was `before_action`; in its other 19 runs it took 0.2–0.5 ms.
- workflow 1, fast presses, round 6: step 5's click took 2.10 ms. It was `at_press_start`; in its other 19 runs it took 0.2–0.4 ms.

**Over all 460 actions** of the 40 recordings: median 0.3 ms, 99th percentile 0.6 ms. Only these two were above 1 ms.

**The two synthetic runs over the budget** were the first two runs after the change: one action at 2.00 ms on the before-the-action path (V3, fast), and one at 2.10 ms on the O3 path (V5, state drift on the press-start entry, 50 ms). They were not seen again in the 18 runs after. Earlier in this phase, before the change, an intent handler took 2.60 ms in a run of these tests with HEAD's recorder.

**Not attributed.**
- **What O3 adds on these paths:** two comparisons per action. The pointer-down listener's `watch()` calls count as intent time, not capturing time.
- **The alternated runs:** 10 recordings with HEAD's recorder and 10 with O3's, on the same workflow, one after the other. They give the same distribution: median 0.3 ms per action in both, mean 0.305 and 0.312 ms, 90th percentile 0.4 ms in both. Neither came near 2 ms.
- **The clock** reports 0.1 ms steps.
- **Verdict:** the cause was not established. A29's threshold was not changed.

## 10. Limitations, and what was not tested

- **What O3 costs on synthetic pages** is listed in section 5: 27 results that were verified, and true of the page before the press, are now `unresolved`. They were decided by the rule as worded, not by judging relevance (the proposal's open question 2).
- **A29 was exceeded in 4 measurements** (section 9), with the cause not established.
- **Changes the recorder cannot see are still not seen.** O3's counter counts only what the observer and the style-sheet signature report (the proposal's risk 4). An edit inside an existing CSS rule is still not detected: `mutation.rs` keeps that gap test passing, unchanged.
  - **Shadow roots:** a change inside a shadow root not yet watched is not counted by O3 either. The queue check then fails anyway, with "a shadow root on the page was not being watched", as before. No test was written for it.
- **The `ahead` text was not changed.** When a check made during the press is refused and the queue then verifies the action, `ahead` reads "checked ahead, but the page changed since (…)", naming the last change seen. When nothing changed during the press, that change was made before it. One example is the "press that changes nothing, not checked before" case with held presses, where it names the page install. The resolution and the reason are exact; only this explanatory text is imprecise. `mutation.rs::style_only_changes` asserts on this text, so changing it was left for a decision.
- **A press that never ends** (no `pointerup` or `pointercancel`) keeps the page watched until the next press. It costs a mutation observer and changes no result. It was not tested.
- **Not tested here:**
  - the proposal's V8: a double click, a drag released elsewhere, `pointercancel`, touch and pen;
  - a click dispatched in a later task.

  In all of these, the definition of press-produced is A30's, unchanged, and anything outside it keeps the rule before (D).
- **Press lengths in the reference runs were not measured in the page.** Phase A measured the same method (the release sent 50 ms after the press was sent, by a spin): 238 of 240 presses lasted 49 to 51 ms. Phase B has no instrumentation. The synthetic tests measure every press in the page (section 5).
- **One machine, debug builds, not a prepared machine.** A13 was not run.

## 11. Deviations from the proposal

1. **Counters instead of a timestamp.** The sketch stamps each check with a time and compares it with pointer-down's time. Here each check records how many presses had begun (`pressed`), and the press its own number (`n`). "Made after pointer-down" is then `pressed >= n`. This is exact, needs no clock, and follows the brief's "no timestamps standing in for the ordering". The behaviour is the one the sketch describes.
2. **The page is watched from pointer-down.** The sketch reads `changes` at pointer-down and again at the action. But when nothing was cached, the recorder was not observing the page at all: `run()` disconnects the observer when the cache is empty. A change made by the press would then not be counted.
   - **The counterexample.** The recorder is idle; the user presses "Save", whose `mousedown` renames it "Saving…". The speculative check that pointer-down schedules starts observing only after the rename. The counter is unchanged at the click, so the action is queued, and the queue verifies `getByRole(… 'Saving…')`. That locator matches nothing on the page the replay acts on.
   - **The fix.** `watch()` is called on the pressed element and the blurred field at pointer-down, after the `flush()` and before the snapshot. It does nothing if the page is already watched.
   - **The test.** Without it, the first press of two recordings in `boundary.rs` was verified on the page after the press (section 5).
3. **No disconnect during a press.** For the same reason, `run()` does not disconnect the observer while a press is in progress. Without that, a queue check that fails during the press (and so leaves the cache empty) stops the watch, and a change that follows is not seen.
   - **The test.** "Nothing cached mid-press, then the mouseup renames the button". Without it, all 4 presses were verified as "Saving…".
   - **HEAD has the same defect** in this case: it is one of HEAD's 24 wrong results.
4. **The DESIGN.md wording and ledger row were not written.** The proposal's phase B lists "the A30 wording in DESIGN.md, and a ledger row". A30's text there was supplied by the project owner, and the brief asked for this report, not a change to DESIGN.md. Both are left for the owner. The wording to add would be the approved text quoted in section 3.
5. **Tests.**
   - **Where they live.** The sketch put the new cases in `press.rs`. They are in the new `boundary.rs`, to keep `press.rs` as A30's own suite. `press.rs` gains only the 50 ms variant.
   - **The reference workflows' 50 ms condition** is a test-only environment variable (`TF_PRESS_HOLD_MS`), so it can be rerun from this tree. It follows the existing test knobs `TF_SOAK_SECS` and `TF_DRIVE_BUDGET_MS`.
   - **Not run as written:** the proposal's V1 (25 runs each at four press lengths) and V8. V1's case was run 10 times with fast presses only (section 5).

## 12. Verdict

**O3 is implemented as worded,** in `recorder.js` only, with no session-format change and no change to A30's conditions or to the definition of press-produced.

**Against the brief's completion criteria:**

| Criterion | Result |
|---|---|
| O3 implemented according to the approved wording | **Met** (sections 2 and 3). Two additions that the wording requires were found during implementation, each with a counterexample and a test (11.2, 11.3). |
| The self-renaming-button regression proves the defect is prevented | **Met.** V2: HEAD verified "Saving…" (0 elements before the press) under every press length; O3 gives `unresolved` with the reason. |
| Valid evidence from before the press, and valid press-start evidence, remain usable | **Met.** V3, V4, V5 ripple, V6 held, `press.rs`, and all 420 verified reference actions. |
| Verification after pointer-down is rejected | **Met.** 24 wrong results on HEAD, 0 with O3, checked with Playwright on the page before the press. |
| V2–V6 and the boundary tests pass deterministically | **Met.** 7 runs in a row with the final code, without sleeps, longer limits or weakened assertions. One expected result was widened to two named queue reasons for a fill whose timing in a fast press is not fixed (section 5); the click it guards stays exact. |
| Both reference workflows match Phase A | **Met.** 460 of 460 actions, 0 differences, step 6's reason as predicted. |
| Offline isolation is preserved | **Met.** 0 connections to port 3001 in 60 replays. |
| The full suite and static checks were run | **Run.** 231 passed, 0 failed in run 2. Run 1 had one failure in `deadlines.rs`, which presses nothing, and which passed 9 times since. Clippy: no new warnings. rustfmt: 31 more differences, all in test code. |
| A29 | **Not met in 4 action measurements**, of about 3,000 taken in this phase (section 9): 2 of 460 in the reference workflows and 2 in the synthetic tests. No cause was found, and no difference between HEAD and O3 was seen in alternated runs. The owner should decide whether this blocks. |

**Left open:**
- the DESIGN.md wording and ledger row (11.4);
- the `ahead` text for refused checks (section 10);
- V8.
