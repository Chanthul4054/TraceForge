# Proposal: locator checks made during a press

**Status:** proposal for architecture review and owner decision. Nothing here is implemented.

**Date:** 2026-11-22.

**Basis:** the follow-up investigation in [the Phase 0 validation report](../validation/phase0-deadline-validation-2026-11-22.md), section 6.4.

**Area:** locator resolution and the verification model, which is under the architecture gate. A30's current wording was supplied by the project owner. This proposal only **tightens** verification; it loosens nothing. It still changes what `verified` means for some actions, so it needs the same approval as any change to A30.

**Labels:**
- **[F]** fact, observed or read in the code;
- **[H]** hypothesis, not demonstrated;
- **[R]** recommendation;
- **[X]** experimental value.

## 1. Summary

**[F] The defect.** The recorder can verify an action produced by a press using a locator check that ran **after the press began**. That check sees the page after the press's own pointer-down and `mousedown` handlers have run. A replay, however, resolves a click's target **before** it presses (DAY8.md 4.2).

On a button whose own `mousedown` renames it from "Save" to "Saving…", the recorder recorded `getByRole('button', { name: 'Saving…' })` as verified in every trial. That locator matches **0** elements on the page a replay resolves against.

**[F] The same mechanism makes `mutation.rs::style_only_changes` fail intermittently** since `204b54c`. It failed 11 of 40 probe trials, 5 of 20 suite-binary runs, and 0 of 20 before `204b54c`.

**[R] The rule.** For actions a trusted press produces, only evidence established **before the press began** may verify them. A check made after pointer-down never verifies them, whichever path it comes from. When no such evidence exists and the press changed the page, the action is `unresolved`, as Option A already prefers: "a missing locator is preferred to a wrong one".

This one rule:
- removes the wrong locators in every case observed (E5–E7) and in one case derived from the code (section 6);
- makes `style_only_changes` deterministic, with its assertions unchanged;
- keeps every result A30's press-start rule gives today.

**[R] What it should not need,** by the sketch in section 6: no session-format change, no new status, no handler cost beyond a few constant-time operations.

**[H] What it may cost:** some actions that are verified today could become `unresolved`. The size of that effect on the reference applications is unknown. Section 9's phase A measures it before any implementation.

## 2. How verification works today [F]

All references are to `crates/tf-capture/src/recorder.js` at `30f6772`.

**Checking ahead**
- On `pointerover`, `intent` notes the element and starts a 40 ms rest timer (`REST_MS`, line 63). On `focusin`, the check is scheduled at once.
- The check runs in its own task, `run`. Its result is cached until the page changes (`keep`, line 67).
- `changed` (line 103) clears the cache on any mutation record, or on a change in the style-sheet signature that `flush` computes (lines 113–119).
- If the pointer or focus is still on an element, `changed` also starts a 30 ms quiet timer (`QUIET_MS`, line 64; line 109) that checks again, up to 4 times (`RETRIES`).

**At pointer-down** (the A30 boundary, lines 287–300)
- The capture listener runs before any page handler. It calls `flush()` (line 294), then notes the cached checks of the pressed element and the focused field that still hold (`press`).
- It then calls `intent('pointer', e, true)` (line 299). If the pressed element is not cached, that **schedules a check immediately** (lines 184–185).

**When the action is reported** (`begin`, lines 224–265)
1. `flush()` (line 230).
2. `ready = cache.get(el)` (line 231): **any** cached check that still holds verifies the action, whenever it was made.
3. Only when nothing is cached does A30's press-start entry get a turn (`atPress`, lines 241–244). It serves only if the target's identity evidence, its attributes and text, is unchanged since pointer-down (line 243).
4. Otherwise the action is queued (line 255) with `changed: false`. It is verified from the queue unless the page changes **after** it was queued (line 142).

**A30's text (DESIGN.md).** "A locator is `verified` if the page did not change between the check and the action (`before_action`; `after_action` when checked from the queue after it)." Its press-start clause, by contrast, rests on the replay resolving the target "at the point the replay engine resolves the interaction target". That reasoning is applied today to `at_press_start` only.

### The two paths by which a check made after pointer-down verifies a press's action

1. **A mid-press check, which is then reported `before_action`.** The check scheduled at pointer-down, or the 30 ms quiet re-check after a change the press itself makes, runs before the click. Nothing changes after it, so step 2 above accepts it. It even wins over a press-start entry that A30 holds.
2. **The queue, which is then reported `after_action`.** `begin` flushes the press's own changes before it creates the job, so the job starts out "unchanged". The check from the queue then runs on the page after the press.

## 3. Evidence [F]

These are probes outside the repository, on one machine, with headless Chrome 158 and debug builds (method in the appendix). The "Save" button renames itself to "Saving…" in its own `mousedown` handler. A "person-length" press means 50 ms between press and release.

| # | Case | Trials | Recorded |
|---|---|---|---|
| E1 | `style_only_changes` first case, as the test presses (two awaited CDP calls, 1–6 ms) | 40 | `before_action` 11 (pointer-down to click 2.5–5.9 ms), `after_action` 29 (1.2–2.5 ms) |
| E2 | Same, person-length press | 40 | `before_action` 40 |
| E3 | Same, both press events sent at once | 40 | `after_action` 40 |
| E4 | Same case at `2784bbe` (before `204b54c`), as the test presses | 10, plus 20 binary runs | `after_action` every time |
| E5 | "Save" button, pressed at once, person-length press | 10 | `before_action getByRole('button', { name: 'Saving…' })` 10 |
| E6 | "Save" button, checked ahead first ("Save" verified and held at pointer-down), person-length press | 10 | `before_action … 'Saving…'` 10. The quiet re-check ran mid-press and won over the press-start entry. |
| E7 | "Save" button, instant press (both events at once) | 10 | `after_action … 'Saving…'` 10, from the queue |
| E8 | E5 and E6 at `2784bbe` | 10 + 10 | the same as today, 10 and 10 |
| E9 | `press.rs`'s ripple button, checked ahead, fast press and person-length press | 10 + 10 | `at_press_start getByRole('button', { name: 'Pay' })` 20 |
| E10 | Playwright 1.65.1: `getByRole('button', { name: 'Saving…' })` on the "Save" page | — | **0 matches** before the press, 1 after `mousedown` |

**What the evidence shows**
- The `style_only_changes` race came with `204b54c`'s pointer-down `flush()`. The wrong-locator behaviour (E5–E8) is older; it was not bisected further.
- The ripple case is unaffected because its `mouseup` handler changes the ripple's class just before the click. That change voids the mid-press check, so the press-start entry serves.

**[F] Coverage gap.** No existing test presses for a person's length of time with a press that changes the page:
- `press.rs` and the reference workflows press via `press_at`: two back-to-back calls, 1–6 ms.
- `resolver.rs` holds for 80 ms, but its page changes nothing until the click.

**[H]** Real pointers hold a press for tens of milliseconds or more, so in recordings by people the mid-press path (E2, E6) is likely the usual case, not the rare one.

## 4. Problem and scope

**The problem.** "Verified" must mean the replay can find the recorded element (A30's rationale; DAY8.md 4.2). For a press-produced action, that means unique on the page as it was **when the press began**. Today's `before_action` and `after_action` paths can verify against the page **after** the press's own effects. The result is a locator that is unique and true of the page at the click, but absent from, or ambiguous on, the page the replay acts on.

**In scope:**
- which checks may verify an action produced by a trusted press, that is:
  - the click that ends the press;
  - the `change` of a text field that the press blurs;
- the reason recorded when none may.

**Out of scope:**
- keyboard and scripted clicks, which keep the rule "page unchanged between the check and the action";
- the cost of locator checks;
- the known gaps that no observer sees: an edit inside an existing style rule, and a shadow root attached after the walk (DAY2.md);
- cross-origin frames;
- search-as-you-type;
- the Phase 1 page watchdog;
- A13 and A29 criteria.

**Not wrong today [F].** These are unchanged under any option here:
- a check made before pointer-down that still holds at the click (`before_action`);
- A30's press-start path when its entry is used (E9);
- `after_action` for actions that no press produced.

## 5. Options

| | Option | `style_only_changes` | "Saving…" (E5–E7) | Ripple (E9) | Cost and risk | Verdict |
|---|---|---|---|---|---|---|
| O0 | Change nothing; make the test press longer, or accept both outcomes | deterministic only if the test changes | **still wrong** | unchanged | none | rejected: leaves verified locators that the replay page lacks |
| O1 | Prefer A30's press-start entry over a newer cache entry | still flaky: no entry is held when the change is seen at pointer-down | **still wrong**: E6's entry fails A30's evidence condition (the press renamed the target), so the mid-press check still serves | unchanged | small | insufficient: helps only presses that leave the target's evidence unchanged |
| O2 | Schedule no check between pointer-down and the press's actions | deterministic `after_action` | E5 and E6 move to the queue path, **still wrong** (E7) | unchanged | small | insufficient alone |
| **O3** | **Press boundary: only evidence from before pointer-down verifies a press's actions; the queue may verify them only if nothing changed since pointer-down** | **deterministic `after_action`** | **E5–E7: `unresolved`** | **unchanged** | **constant-time operations; possibly fewer verified actions** | **recommended** |
| O4 | O3 plus O2 | as O3 | as O3 | as O3 | saves engine work during presses, but a mid-press check can still serve a later action | optional; decide after phase A measures the cost |
| O5 | Snapshot or resolve inside the pointer-down handler | — | — | — | engine work in a handler breaks A29 (2 ms) | rejected |

## 6. Recommended rule (O3) [R]

### Proposed A30 addition, for the owner to word

> For actions a trusted press produces (the click that ends the press, and the `change` of a text field that the press blurs), only evidence established before the press began may verify them:
> - a check made before pointer-down that still holds when the action is reported (`before_action`); or
> - a check that held at pointer-down, under the existing press-start conditions (`at_press_start`).
>
> A check made after pointer-down never verifies them. If neither exists, the action is checked from the queue after it (`after_action`) only if no change was seen between pointer-down and that check; otherwise it is `unresolved`, with the reason.

### Behaviour by case

Rows marked † are derived from the code and were not run. Every "With O3" entry is derived from the sketch below.

| Case | Today | With O3 |
|---|---|---|
| A change before the press that only pointer-down's `flush` sees (`style_only_changes`) | `before_action` or `after_action`, depending on timing (E1–E3) | `after_action`, always |
| The press changes its own target; no check held when it began (E5, E7) | verified with the post-press locator (wrong) | `unresolved`: "the press changed the page, and no check from before it verifies this action" |
| The press changes its own target; a check held when it began (E6) | `before_action` with the post-press locator (wrong) | `unresolved`, the same reason. A30's own evidence condition already refuses the held check, because the target's text changed. |
| † The press hides a look-alike elsewhere; a check held when it began (with the look-alike visible, it verified `locator('#save')`) | `before_action` with a locator made after the look-alike was hidden (`getByRole(… 'Save')`), which is **ambiguous** on the page before the press, when the press lasts ≥ 30 ms | `at_press_start` with the press-start locator (`locator('#save')`) |
| The press changes something else, which its `mouseup` handler changes again before the click (a ripple, E9) | `at_press_start` | `at_press_start` |
| † A press that changes nothing; checked before | `before_action` | `before_action` |
| † A press that changes nothing; not checked before | `before_action` (mid-press check) or `after_action` | `after_action` |
| Keyboard or scripted click | rule before | unchanged |

### Implementation sketch, for a later approved phase

The change would be in `recorder.js` only.

1. A counter `changes`, incremented in `changed()`.
2. `keep()` stamps each entry with the time it was made.
3. The pointer-down listener stores `{ t: t0, gen: changes }` after its `flush()`, for the press's lifetime, alongside the existing `press` and `released`.
4. In `begin()`, for a press-produced action:
   - a cached entry made after `t` is not `ready`;
   - A30's `atPress` applies as now;
   - otherwise, if `changes > gen`, the action is `unresolved` with the reason;
   - else it is queued as now.

**Which actions count as press-produced** is open question 1. A30's existing definition (the same target, the same task as pointer-up) is the minimum.

**Formats and reports:** no session-format change. The new `unresolved` reason is free text, like the existing ones. The generation and replay reports are unchanged (`locator_verified`).

**Handler cost:** a counter compare and a timestamp compare per action. A29 must be re-measured.

**Tests:**
- new cases in `press.rs` with person-length presses (section 8);
- a test-only `press_at` variant that holds the press;
- `mutation.rs` and its assertions unchanged.

## 7. Risks

1. **Fewer verified actions [H].** Some applications' pointer-down or `mousedown` handlers change the page, and some users click without resting first. Their press-produced actions become `unresolved` where today they are `verified`, sometimes wrongly. Option A accepts this trade. How large it is on the reference applications is unknown until phase A.
   - **[H] The reference workflows' effect is unknown.** DAY8.md's press-effect table notes a change between the check ahead and pointer-down for 3 of workflow 1's presses, which the recorder re-checks. Whether those re-checks complete before pointer-down was not measured. Phase A measures this for every action.
2. **Defining the press's lifetime.** The rule needs an exact definition, with a test for each case:
   - `pointercancel`;
   - drags ending on another element;
   - a click that the browser dispatches in a later task;
   - double clicks;
   - non-primary pointers, and touch and pen input.
3. **Wasted engine work.** Mid-press checks can no longer serve the press's own actions; they can still serve later ones. Their cost should be measured (`spec.unused`) before deciding on O4.
4. **Undetected change classes stay undetected.** The `changes` counter sees only what the observer and the style-sheet signature see.
5. **A30 regression.** Every A30 case must keep its result. The A30 test suite and the reference matrix must be rerun with fast and person-length presses.

## 8. Validation matrix, for the implementation phase

| # | Case | Press holds | Runs | Must | Must not |
|---|---|---|---|---|---|
| V1 | `style_only_changes`, unchanged | 0, 3, 50, 150 ms | 25 each | `after_action` every time | any failure |
| V2 | Self-renaming button, not checked before | 3, 50, 150 ms | 10 each | `unresolved` with the reason | `verified` |
| V3 | Self-renaming button, checked before | 3, 50, 150 ms | 10 each | `unresolved` with the reason | the post-press locator |
| V4 | A look-alike hidden, or revealed, by the press's `mousedown`; checked before, or not | 3, 50 ms | 10 each | `at_press_start` when checked before; `unresolved` when not; every verified step found in replay | a locator ambiguous on the press-start page |
| V5 | The existing `press.rs` cases | as written, and 50 ms | 10 each | today's results | any change |
| V6 | A text field blurred by a press whose `mousedown` changes the page | 3, 50 ms | 10 each | `at_press_start`, or `unresolved` without a held check | `after_action` on the post-press page |
| V7 | Keyboard and scripted clicks | — | 10 | unchanged | — |
| V8 | Double click; drag released elsewhere; `pointercancel` | — | 10 each | as specified in open question 1 | a check after pointer-down verifying |
| V9 | Reference workflows 1 and 2 | `press_at`, and 50 ms | 10 each | verified, at-press and unresolved counts reported against today; replay outcomes | any verified step not found in replay |
| V10 | A29 in all tests; the full suite | — | 1 | handlers ≤ 2 ms | — |

## 9. Phases

**A. Measure first.** No product change; probes outside the repository, as in the investigation.
- For every action in both reference workflows, with `press_at` presses and with 50 ms presses:
  - was the check that verified it made before pointer-down?
  - would O3 change its result?
- This decides whether O3's cost is acceptable.

**B. Implement O3,** after approval of the wording in section 6. This covers `recorder.js`, the tests in section 8, the A30 wording in DESIGN.md, and a ledger row.

**C. Validate** with section 8's matrix.

**O4** is decided after phase A, on its measured cost.

## 10. Open questions

1. **Which clicks are press-produced?** Only A30's case (same target, same task)? Or every trusted pointer click with `detail > 0` that follows a pointer-down in the document, including clicks on another element after a drag? [R] The broader set: it is stricter, and each case is testable.
2. **Should a press-produced action with no prior evidence be `unresolved`** whenever the press changed anything, even a change that cannot affect its locator, such as a ripple `<span>` without text? [R] Yes. Judging relevance would be inference, which A30 excludes.
3. **Should mid-press checks still run** (O4)? Decide on phase A's cost figures.
4. **Is the reason text** "the press changed the page, and no check from before it verifies this action" what the generation report should show for such steps?
5. **Should the reference tests press for a person's length of time** by default? That changes what their figures mean, so it needs a decision of its own. Phase A reports both.

## Appendix: method of the evidence

- **Probe:** a scratch crate outside the repository, depending on the repository's `tf-capture` (with `testkit`) and `tf-model`. It started a capture of the test app (port 4710), drained its events, and drove the page through the testkit's `Page`.
- **E1–E3 and E5–E9:** each trial reinstalled the page's content, moved the pointer away and back, and pressed as described. The action's recorded `resolution` and verified locator were read from the captured events.
- **Timings:** pointer-down-to-click gaps were measured by main-world listeners, which see the same events as the recorder's world.
- **E4 and E8** used the same probe built against a `git archive` export of `2784bbe`. The 20 binary runs used `cargo test -p tf-capture --test mutation` on that export.
- **E10** used Playwright 1.65.1 from `spikes/replay/node_modules`, `page.setContent` with the same button, and `locator.count()` before and after `mouse.down()`.
- **Clean-up:** all probes, exports and logs were deleted afterwards. No test process was left running, and nothing in the repository changed.
- **Limits:** one machine, headless only, synthetic pages for E5–E10. Not observed in the reference applications, whose tests press for only 1–6 ms.
