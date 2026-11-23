# Phase B follow-up: A29 outlier investigation (2026-11-23)

A29: every recorder handler must finish within 2 ms, measured per action and reported as a maximum.

Phase B (`press-boundary-phase-b-2026-11-22.md`, section 9) recorded four handler times over that limit: 2.30 and 2.10 ms in the reference workflows, and 2.00 and 2.10 ms in the synthetic tests. This investigation asked whether each is due to O3, to the recorder's existing behaviour, to the measurement, or to the machine. It is diagnostic only: nothing in the recorder, the tests, the instrumentation, A29's limit or A29's method was changed.

**Result in brief:**
- **The cause of the four overruns was not established.** The evidence does not support O3 as the cause, and it does not show another cause either.
- **The controlled comparison:** 120 runs, alternating HEAD's recorder with O3's. Neither recorder reached 2 ms.
  - **On the reference workflow,** no capturing handler went over 1 ms. An intent handler reached 1.2 ms once with HEAD and once with O3.
  - **On the reference workflow,** where both recorders take the same path at every step, no difference between them was found. No regression in mean capturing-handler time was detected: the 95% interval for O3 minus HEAD is −0.007 to +0.023 ms.
  - **In the synthetic tests,** where they take different paths by design, O3's capturing handlers were faster than HEAD's.
- **This does not show the overruns are gone.** O3's recorder had zero capturing-handler overruns in 390 reference actions across 30 runs.
  - **The bound:** the nominal one-sided 95% upper bound is 0.77% per action. It assumes the actions are independent, but they were grouped within 30 repeated runs. If outcomes within a run are correlated, the real bound is wider.
  - **Counted by run, a different quantity from the per-action rate:** no run of the 30 contained an overrun. That gives 9.5% as the one-sided 95% upper bound for the probability that a run contains an overrun, assuming independent runs. Phase B saw 2 of 40 runs, 5%.
  - **Either way,** the experiment cannot exclude the 0.43% per-action rate that Phase B observed.
- **Overruns of the same size happened without O3** three times before this phase.
- **Owner decision, 2026-11-23:** Phase B O3 accepted with an A29 exception. A29 stays open (section 12).

## 1. Repository state, verified

| | |
|---|---|
| Branch | `development` |
| HEAD | `30f677280ba19a0f5a64dd275fefcd50474de283` |
| Staged | nothing |
| O3 | uncommitted in the working tree |

**Modified:** 5 files, 90 insertions and 24 deletions. `recorder.js` accounts for 25 insertions and 10 deletions.

| File | SHA-256, first 20 hex |
|---|---|
| `crates/tf-capture/src/recorder.js` | `8ccc5bc6b3849ccc585f` |
| `crates/tf-capture/src/testkit.rs` | `63239791a1e6c5ec82b6` |
| `crates/tf-capture/tests/check-locators.mjs` | `3e8dc0b2330dc4b36006` |
| `crates/tf-capture/tests/press.rs` | `a7c1ee16b8bc7d45815d` |
| `crates/tf-cli/tests/replay.rs` | `10e3950f315ea8787779` |

**Untracked:**

| File | SHA-256, first 20 hex |
|---|---|
| `crates/tf-capture/tests/boundary.rs` | `8f6fa112ca4c8a7cb34d` |
| `docs/proposals/press-time-locator-checks.md` | `c947f0f39dd519c89b78` |
| `docs/validation/phase0-deadline-validation-2026-11-22.md` | `8a998f726b440a690ae0` |
| `docs/validation/press-boundary-phase-a-2026-11-22.md` | `2122c543f0867737c9d6` |
| `docs/validation/press-boundary-phase-b-2026-11-22.md` | `fb542f2d0fec7bfff987` |

`recorder.js` and the three existing reports have the same hashes as when this investigation began. During the investigation, nothing in the repository was changed, staged or committed, apart from adding this report. The closeout in section 12 later edited this report and `docs/DESIGN.md`, and nothing else.

**Builds and runs happened outside the repository,** in a copy of the working tree. The copy was built twice, differing only in `recorder.js`:
- O3's version, as in the working tree;
- HEAD's version, `git show 30f6772:crates/tf-capture/src/recorder.js`.

## 2. The four outliers and their evidence

Each fact below is labelled by source:
- **[retained]:** read for this report from a file that still exists;
- **[transcript]:** a test's printed output from Phase B, whose log files were deleted with the Phase B scratch, so it survives only in the working session's transcript;
- **[reconstructed]:** worked out from the code and the recorded resolution, and recorded nowhere.

| # | Where | Value | Action | Path | O3 code that ran |
|---|---|---|---|---|---|
| R1 | Reference, workflow 1, 50 ms presses, Phase B round 3, O3's recorder | 2.30 ms capturing | 7: the routing-number fill | `verified`, `before_action` | Computing `p`, plus one comparison (`ready.pressed >= p.n`, false) |
| R2 | Reference, workflow 1, fast presses, round 6, O3's recorder | 2.10 ms capturing | 5: the "Create" click | `verified`, `at_press_start` | Computing `p` only. The O3 comparison short-circuits, because nothing was cached. |
| S1 | `boundary.rs`, `checked_before_the_press`, the first run with O3 (2026-11-22, 11:38:29Z) | 2.00 ms capturing | 5 | `before_action` | Computing `p`, plus one comparison, as in R1 |
| S2 | The same test, the second run with O3 (11:42:28Z) | 2.10 ms capturing | 38 | `unresolved`, by O3's new branch | `p`, then the O3 branch, in place of the queue |

**R1: 2.30 ms**

[retained] In session `1795354977788-14512`, under `%TEMP%\tf-tests\replay-rwa-14512`:
- action 7 is a fill of `input#bankaccount-routingNumber-input`:
  - verified `before_action`, `resolve_ms` 1.6, `queued_ms` 0;
  - `capture_ms` 2.3, `input_delay_ms` 0.1;
  - at 2026-11-22T13:43:09.625Z.
- The other 12 actions in that run took 0.2 to 0.5 ms.
- No other session record lies within 1 s of it.
- Phase B reports that the same step took 0.2 to 0.5 ms in its other 19 runs.

[reconstructed] Its path through `begin()`:
- The fill's `change` event fired when the next press blurred the field, so `p` is that press.
- A check made before the press was cached. `ready.pressed >= p.n` was false, so the check was kept.
- Nothing had drifted, so the action was verified.
- O3's `unresolved` branch was not reached.
- **The work O3 adds on this path:** `p` is now computed for every trusted action, where HEAD computed it only when nothing was cached; plus one comparison. That is a few property reads.

**R2: 2.10 ms**

[retained] In session `1795355591493-46936`, under `replay-rwa-46936`:
- action 5 is a click on `<a>` "Create":
  - verified `at_press_start`, `resolve_ms` 1.2;
  - its `ahead` says the press changed the page after the check (attributes on a `<span>`, `class`);
  - `capture_ms` 2.1;
  - `input_delay_ms` 3.6, the highest in that run, where the others were 0 to 2.1.
- Within 1 s:
  - the previous action, at −818 ms;
  - a request at −793 ms;
  - a request at +31.5 ms.
- Phase B reports 0.2 to 0.4 ms for this step in its other 19 runs.

[reconstructed] Its path:
- Nothing was cached: the press's own change had cleared the cache.
- The A30 press-start entry matched its evidence: one `JSON.stringify(o.target)` comparison.
- The action was verified at the press, and the `ahead` string was built.
- This is HEAD's A30 path. O3 only computes `p` earlier.
- Before the action, `flush()` handled the press's pending mutation records inside the measured region. This happens on every `at_press_start` click in this workflow.

**S1: 2.00 ms**

[transcript] The test panicked at `common/mod.rs:119` with "action 5: the capturing handler took 2.00 ms".

[reconstructed] Action 5 was case "V3 a press that changes nothing [Fast]", resolved `before_action` with `getByRole('button', { name: 'Pay' })`:
- This comes from matching the order of the printed rows to the test's action numbers.
- The "2.0 ms" printed on that row is the length of the press, not a handler time.
- The path is the same as R1's.

**S2: 2.10 ms**

[transcript] The `boundary-ahead` line read "slowest capturing handler 2.10 ms; slowest intent handler … 1.10 ms; at the press 20". It was followed by "action 38: the capturing handler took 2.10 ms". The run ended 4 passed, 1 failed.

[reconstructed] Action 38 was case "V5 state drift on the press-start entry [Held(50)]":
- This comes from the test's case order at the time. That row was not retained.
- Its path:
  1. the press-start entry matched;
  2. drift was found;
  3. then O3's `seen > p.seen` branch made the action `unresolved`.
- On HEAD's recorder the same action would have taken the queue path instead (`watch`, `jobs.push`, `schedule`). The O3 branch does less work than that.

**Instrumentation and concurrency at the time:**
- **Instrumentation:** the recorder's own timing only, the same as in every run. No CPU sampling, tracing or profiling ran during Phase B.
- **R1 and R2:** one test process at a time (Phase B, section 6).
- **S1 and S2:** the five `boundary.rs` tests run concurrently, as `cargo test` runs them, each with its own Chrome, plus the Playwright checker processes.
- **Both synthetic overruns** came in the first two runs after O3 was built.
- [unavailable] What else was running on the machine at those times.

**Not available for any of the four:**
- per-phase timings inside the handler;
- garbage-collection or compilation events;
- CPU load;
- for S1 and S2, the per-action times, which these tests never store.

**A29 overruns recorded without O3:**

| Date | Recorder | What | Source |
|---|---|---|---|
| 2026-11-15 | An experiment with `checkVisibility` inside the handler | 10.60 and 2.00 ms. **Cause known:** a forced style recalculation. The read was removed. | `DESIGN.md:716`, `DAY2.md:211` |
| 2026-11-20 | `2f7a0fe` | `rapid_consecutive_clicks`: a capturing handler at 2.10 ms. The next 8 of 8 runs passed; cause not proven. | `DAY8.md:349`, `DAY8.md:377` |
| 2026-11-22 | HEAD `30f6772` | `mutation.rs` run 10: "an intent handler took 3.10 ms", 1 of 40 runs; cause not established | Phase 0 report, 6.3 |
| 2026-11-22 | HEAD's recorder in `boundary.rs`, before O3 | An intent handler at 2.60 ms | Phase B report, line 436 |

## 3. Methodology audit

The audit read the code; nothing was changed. Line numbers refer to the working tree.

**Where the capturing time is taken** (`recorder.js`):
- **Start:** `t0 = performance.now()` on entry to `begin()` (line 231).
- **First reading:** `o.capture_ms` is taken before the action is sent (line 271).
- **Final figure:** `cost[o.id]` is taken after `send(o)` (line 273). It is sent with the action's `end` message, from a microtask after dispatch (line 282).
- **The host** overwrites the action's `capture_ms` with the final figure (`capture.rs:395`). It keeps the larger of the two readings as the run maximum (lines 349 and 396).
- **The tests** assert `ms < 2.0` per settled action (`common/mod.rs:119`), and `stats.intent_ms_max < 2.0` (line 121).

**What is inside the measured region:**
- `want()`;
- `evidence(el)`: up to eight attributes; a text walk of at most 80 characters; the element's sibling position up to 64 levels;
- `flush()`: `takeRecords()`, then `changed()` when records are pending, which empties the cache and marks the jobs; then `sheets()`, which visits every style sheet and reads `cssRules.length` inside a `try`;
- `stateOf`, `p`, the A30 comparison, `differs`, and the `ahead` string;
- the queue path (`watch`, `jobs.push`, `schedule`);
- `send(o)`: `JSON.stringify` of the whole action message, plus the CDP binding call.

**Reporting work is inside the figure by design.** The code says the complete figure includes "this report".

**Work outside the region:**
- the listener's own work before `begin()`: `origin(e)`, `closest`, and for fills, `dirty.delete` and `secretField`;
- the `end` message's send;
- all host-side processing.

**Unrelated synchronous work inside the region.** `sheets()` and `evidence()` cost more on a larger page, whatever the action. `changed()` costs more with more cached checks and queued jobs. This is the recorder's own work, and it is counted as intended.

By reading the code, nothing in the region forces style or layout. It contains no geometry reads, and `checkVisibility` was removed on 2026-11-15. Page code cannot run inside it: the recorder runs in an isolated world, before any page handler, so there is no nested page work. The page and the recorder share one heap and one thread, so a garbage collection or a compilation triggered at that moment would be counted.

**Resolution and rounding near 2 ms:**
- **Clock step:** every handler time is an exact multiple of 0.1 ms. That holds for the 1,662 values retained from Phase B and for all 780 values in this experiment. `performance.now()` ticks in 100 µs steps in this context.
- **Uncertainty:** a reading of D means a true duration between D − 0.1 and D + 0.1 ms:
  - **2.00 (S1):** about 1.9 to 2.1 ms. It may or may not truly exceed 2 ms.
  - **2.10 (R2, S2):** about 2.0 to 2.2 ms.
  - **2.30 (R1):** about 2.2 to 2.4 ms.
- **Storage:** values are stored as `f32` (`capture.rs:367` and `capture.rs:395`). A difference of two ticks that lands a hair below 2.0 as a double becomes exactly 2.0 as an `f32`. So in effect, a reading must be 1.9 ms or less to pass.
- **Smallest reading:** 0.1 ms; no handler ever read 0.0.

**Is the figure the handler's actual duration?**
- **It is elapsed time on the renderer's main thread**, from entry to `begin()` to just after its report. Time the thread was descheduled, and any garbage-collection pause or compilation in that window, are included.
- **It is not CPU time.** It also leaves out the listener's work before `begin()`.
- **So the figure can read high** (preemption), **or slightly low** (the work left out).

**How intent time is measured:**
- **Measured:** inside `intent()` (lines 180–192), and separately over the pointer-down press work (lines 306–312).
- **Combined as a maximum:** `intent_ms = Math.max(...)`. For the pointer-down listener the reported value is the larger of its two parts, not their sum. That listener's total is therefore under-reported, by up to the smaller part.
- **Reset at each action:** `o.intent_ms = intent_ms; intent_ms = 0` (line 268).
- **Kept only as a run maximum:** the host keeps the maximum (`capture.rs:350`), and the session format has no intent field. Per-handler intent times are not kept anywhere.

**Where A29 is enforced:**
- **Reference workflows:** `replay.rs` prints A29 (lines 911 and 1121) but does not assert it.
- **`boundary.rs`:** all five tests assert the budget (lines 235, 390 and 433).
  - **The three `run()` tests** check the budget only after their case-problem assertion (line 234). A run that fails on a case problem never reaches the budget check, and HEAD's recorder fails three tests that way by design. For those, the printed line (line 230) is the only A29 data.
  - **The other two tests** assert the budget but print no maxima.

**Known limitations, as they stand:**
- the 0.1 ms step;
- elapsed time, not CPU time;
- per-handler intent times are not kept;
- the synthetic tests keep no per-action times;
- the pointer-down listener is reported as the maximum of its parts.

None of these was changed.

## 4. Experiment methodology

**Declared before the first run** in a plan file:
- **R:** reference workflow 1 (`independent_reference_application`), 15 rounds of 4 runs, 60 runs in all.
  - **Per recorder:** 30 runs, 15 with fast presses and 15 with presses held 50 ms (`TF_PRESS_HOLD_MS=50`, as in Phase B).
  - **Order:** odd rounds start with HEAD, even rounds with O3. Within a round: first recorder fast, second fast, first at 50 ms, second at 50 ms.
  - **Workload:** workflow 1 only, because both reference overruns happened there.
- **S:** `boundary.rs`, all five tests, as `cargo test` runs them, 30 rounds of 2 runs, 60 runs in all. Odd rounds start with HEAD.
- **Data recorded:**
  - **R:** every action's `capture_ms`, path, `input_delay_ms` and time, from the session file; each run's A29 line.
  - **S:** each test's printed maxima, and any budget message.
- **Rules for every run:**
  - one test process at a time;
  - a check for leftover test processes and for ports 3000 and 3001 before and after each run, stopping on any leftover;
  - whole-machine CPU and processor queue length sampled every second (`typeperf`);
  - no run discarded;
  - nothing in the recorder, the tests, the limit, the clock or the workload changed.

**Same as Phase B:**
- the machine;
- Chrome 158.0.8127.36, the system installation the tests launch;
- the test build profile (`test`, unoptimised, with debug information);
- the tests themselves, unchanged.

**Different from Phase B, and recorded here:**
- **How the tests were started:** the built test executables were run directly from the copy, in place of `cargo test`. `cargo test` builds and then runs the same executable.
- **The owner's own Chrome was running throughout.** Its process count varied from 13 to 31 during the experiment, so it was in use. It was not closed: it is not this investigation's to close. The brief asked for no concurrent unrelated workload, and this condition was not met.
- **CPU during the experiment,** the tests' own Chrome, Node and test processes included:
  - median 16.6%, 95th percentile 53.9%, maximum 93.1%;
  - processor queue length: median 0, maximum 54.
  - The mean per run was 11–41% for R and 21–58% for S. S runs five tests at once.

**Completed:** 120 of 120 runs, from 2026-11-23 04:01:54Z to 05:28:06Z. There were no leftovers and no stops.

**Statistics:**
- percentiles: nearest-rank;
- comparisons: two-sided Mann–Whitney U with tie correction; Fisher's exact test for counts;
- intervals for the reference workflow: bootstrap over runs (4,000 resamples), because actions within one run are not independent.

## 5. Results

### R: reference workflow 1 (780 actions)

**Every run passed:** exit 0, "13 of 13 executed targets proven", 0 connections to the API port, test result ok. Runs took 45–80 s; the first run took 80 s.

**Every step took the same path in all 60 runs, with both recorders:**
- `before_action`: steps 1, 6 and 7;
- `at_press_start`: the other ten steps;
- no `after_action` and no `unresolved`.

**Capturing handler, per action:**

| | HEAD | O3 |
|---|---|---|
| Actions | 390 | 390 |
| Median | 0.3 | 0.3 |
| Mean | 0.26 | 0.27 |
| 95th percentile | 0.4 | 0.4 |
| 99th percentile | 0.6 | 0.7 |
| Maximum | 0.6 | 0.8 |
| Over 2 ms (≥ 2.0, failing the test rule) | 0 | 0 |
| Over 1 ms | 0 | 0 |

All values are in ms.

**The full distribution.** The values are 0.1 ms steps, so this histogram is the complete per-action data:

| ms | 0.1 | 0.2 | 0.3 | 0.4 | 0.5 | 0.6 | 0.7 | 0.8 |
|---|---|---|---|---|---|---|---|---|
| HEAD | 24 | 154 | 166 | 39 | 2 | 5 | 0 | 0 |
| O3 | 20 | 144 | 179 | 36 | 6 | 1 | 2 | 2 |

**By press length** (median, 99th percentile and maximum, in ms):

| | HEAD | O3 | Mann–Whitney p |
|---|---|---|---|
| Fast, 195 actions each | 0.2 / 0.6 / 0.6 | 0.3 / 0.8 / 0.8 | 0.18 |
| 50 ms, 195 actions each | 0.3 / 0.6 / 0.6 | 0.3 / 0.6 / 0.7 | 0.96 |
| All | | | 0.34 |

**By path** (median, 99th percentile and maximum, in ms):

| Path | Actions per recorder | HEAD | O3 |
|---|---|---|---|
| `at_press_start` click | 240 | 0.3 / 0.4 / 0.6 | 0.3 / 0.5 / 0.7 |
| `at_press_start` fill | 60 | 0.3 / 0.6 / 0.6 | 0.3 / 0.8 / 0.8 |
| `before_action` fill | 90 | 0.2 / 0.6 / 0.6 | 0.3 / 0.8 / 0.8 |

**By step** (median and maximum over 30 runs per recorder, in ms):

| Step | Action | Path | HEAD | O3 |
|---|---|---|---|---|
| 1 | fill, username | `before_action` | 0.3 / 0.6 | 0.3 / 0.5 |
| 2 | fill, password | `at_press_start` | 0.3 / 0.6 | 0.3 / 0.8 |
| 3 | click, "Sign In" | `at_press_start` | 0.3 / 0.4 | 0.3 / 0.7 |
| 4 | click, "Bank Accounts" | `at_press_start` | 0.3 / 0.4 | 0.3 / 0.5 |
| 5 | click, "Create" (R2's step) | `at_press_start` | 0.3 / 0.6 | 0.3 / 0.4 |
| 6 | fill, bank name | `before_action` | 0.2 / 0.5 | 0.2 / 0.6 |
| 7 | fill, routing number (R1's step) | `before_action` | 0.2 / 0.6 | 0.25 / 0.8 |
| 8 | fill, account number | `at_press_start` | 0.3 / 0.4 | 0.3 / 0.4 |
| 9 | click, "Save" | `at_press_start` | 0.3 / 0.5 | 0.3 / 0.4 |
| 10 | click, "Home" | `at_press_start` | 0.3 / 0.4 | 0.25 / 0.5 |
| 11 | click, "Mine" | `at_press_start` | 0.3 / 0.4 | 0.3 / 0.4 |
| 12 | click, `svg` | `at_press_start` | 0.2 / 0.4 | 0.2 / 0.4 |
| 13 | click, "Dismiss" | `at_press_start` | 0.2 / 0.4 | 0.2 / 0.4 |

**Per-run maxima, 30 runs per recorder:**

| | HEAD | O3 | Mann–Whitney p |
|---|---|---|---|
| Slowest capturing handler: median / maximum | 0.4 / 0.6 | 0.4 / 0.8 | 0.59 |
| Slowest intent handler: median / mean / maximum | 0.8 / 0.82 / 1.2 | 0.8 / 0.84 / 1.2 | 0.55 |
| Runs with intent over 1 ms | 1 (R11, HEAD, fast: 1.2) | 1 (R15, O3, fast: 1.2) | |
| Runs with any handler at 2 ms or more | 0 | 0 | |

**Slowest intent handler per run:**

| ms | 0.7 | 0.8 | 0.9 | 1.0 | 1.2 |
|---|---|---|---|---|---|
| HEAD | 8 | 14 | 4 | 3 | 1 |
| O3 | 8 | 10 | 7 | 4 | 1 |

**Run order showed no effect.** Going first or second in a round made no difference for either recorder:
- capturing medians were 0.3 or 0.2 ms, with maxima 0.6–0.8 ms;
- mean intent maxima were 0.82 or 0.85 ms.

The per-round values are in the appendix.

**Input delay** (`input_delay_ms`, how long each event waited for the page's thread):
- HEAD: median 1.4, 95th percentile 2.3, maximum 3.6 ms;
- O3: median 1.4, 95th percentile 2.3, maximum 3.3 ms.

Over all 780 actions, handler time is not related to input delay (Spearman ρ = 0.05). Nor is it related to the CPU load in the second it ran (ρ = 0.06).

### S: `boundary.rs` (60 runs)

**Outcomes were as expected for each recorder:**
- **O3:** every run exited 0, with 5 of 5 tests passed.
- **HEAD:** every run exited 101, with the same three tests failed and two passed. The failures are `checked_before_the_press`, `checked_only_after_pointer_down` and `nothing_checked_ahead`. They are the tests written to fail on HEAD's recorder.
- **No budget message** appeared in any of the 60 runs.
- **Within budget,** from the two sides of the evidence:
  - the two tests that print no maxima passed in every run, so their budget assertion held;
  - for the three `run()` tests, the printed maxima were all under 2 ms.

**Per-run maxima, per test, 30 runs per recorder** (median, 95th percentile and maximum, in ms; then the count over 1 ms):

| Test | | HEAD | O3 | Mann–Whitney p |
|---|---|---|---|---|
| `boundary-ahead` (`checked_before_the_press`) | capturing | 0.5 / 0.7 / 0.8; 0 | 0.4 / 0.7 / 0.8; 0 | 0.031 |
| | intent | 0.6 / 0.7 / 0.8; 0 | 0.65 / 0.9 / 0.9; 0 | 0.63 |
| `boundary-late` (`checked_only_after_pointer_down`) | capturing | 1.05 / 1.5 / 1.6; 15 | 0.5 / 1.2 / 1.3; 3 | 0.0002 |
| | intent | 0.5 / 0.8 / 1.1; 1 | 0.6 / 0.7 / 0.8; 0 | 0.042 |
| `boundary-off` (`nothing_checked_ahead`) | capturing | 0.95 / 1.2 / 1.6; 8 | 0.6 / 0.8 / 1.5; 1 | 7 × 10⁻¹⁰ |
| | intent | 0.55 / 0.8 / 0.8; 0 | 0.6 / 0.8 / 0.9; 0 | 0.022 |

**Taking the slowest of the three tests in each run:**
- **Capturing:** HEAD median 1.2 ms, maximum 1.6 ms, with 18 of 30 runs over 1 ms. O3 median 0.6 ms, maximum 1.5 ms, with 3 of 30 runs over 1 ms. p = 4 × 10⁻⁷.
- **Intent:** median 0.7 ms for both; maximum 1.1 ms for HEAD and 0.9 ms for O3. p = 0.28.

**The two recorders do different work on the same synthetic inputs.** These counts come from the printed rows of rounds 1 and 2:

| Recorder | `after_action` | `at_press_start` | `before_action` | `unresolved` |
|---|---|---|---|---|
| HEAD | 42–43 | 12 | 44–46 | 8–9 |
| O3 | 20 | 20 | 12 | 56 |

## 6. HEAD versus O3

**On the reference workflow** the workload is the same for both: the same steps, on the same paths, in every run. **No difference was found.**
- **Statistics:** for capturing handlers, the median, the 95th percentile and the count over 1 ms (none) are identical. Mann–Whitney p is 0.34 overall.
- **Bootstrap, O3 minus HEAD:**
  - mean: +0.007 ms (95% interval −0.007 to +0.023);
  - 99th percentile: +0.1 ms (−0.1 to +0.3);
  - maximum: +0.2 ms (−0.1 to +0.2).
- **The tail:** O3 had 4 actions at 0.7–0.8 ms, and HEAD had none above 0.6 ms. The interval for the difference in the 99th percentile includes zero, so this is not a detected difference. It is reported rather than dismissed.
- **Intent:** per-run maxima did not differ (p = 0.55).

**On the synthetic tests** the comparison is between two recorders, each on its own paths:
- **Capturing:** O3's capturing maxima were lower in all three tests, strongly so in `boundary-late` and `boundary-off`.
- **Intent:** O3's maxima were slightly higher in those two tests, by +0.05 and +0.07 ms in the mean (per-test p = 0.04 and 0.02). Over each run's slowest test, there was no difference (p = 0.28).
- **Possible mechanism (a hypothesis):** both shifts fit what O3's code moves. O3 watches the page at pointer-down, which counts as intent time. Its `unresolved` branch skips the queue path, where HEAD's `watch()` can reconnect the observer and walk the style sheets inside the capturing handler. This was not shown: the synthetic tests keep no per-action times.

**In both experiments, O3 did not make capturing handlers slower.**

## 7. Evidence for and against each cause

| Possible cause | For | Against | Verdict |
|---|---|---|---|
| **O3-specific operations** | R1, S1 and S2 ran O3 code. S2 ran O3's new branch. | <ul><li>O3 adds a few property reads and comparisons on these paths, and R2 ran HEAD's path.</li><li>The like-for-like comparison found no difference (section 6).</li><li>Overruns as large or larger occurred with HEAD's recorder, three times (section 2).</li><li>S2's O3 branch does less work than the queue path it replaces.</li></ul> | Not supported. A small per-action rate cannot be excluded (section 8). |
| **Existing recorder code** | The measured region contains work that grows with the page: `sheets()` per style sheet, `changed()` over the cache and jobs, `evidence()`, and `JSON.stringify` of the action. Overruns occur with HEAD's recorder. | No single operation is implicated. The outlier steps take 0.2–0.5 ms in every other run, on the same page. | Not established. |
| **Instrumentation and reporting** | `send(o)` is inside the figure. | It is the same in every run, and it is part of A29 by definition. | Not a cause of variation, as far as shown. |
| **Timing granularity** | The 0.1 ms step makes S1's 2.00 consistent with a true time just under 2 ms. | It can move a reading by at most 0.1 ms. It cannot turn a 0.3 ms handler into 2.1–2.3 ms. | Could explain S1's verdict, not its size. R1 (2.2–2.4 ms true) is over 2 ms by more than the step. R2 and S2 (about 2.0–2.2 ms) are at or over it. |
| **Garbage collection** | The heap is shared with the page, so a collection triggered there would be counted. | No collection was observed. No trace was taken. | Not established: no evidence either way. |
| **JIT compilation or deoptimisation** | Possible in any shared-thread JavaScript. | Not observed. The outlier actions were not the first of their kind in their runs: R1 was the 4th fill, R2 the 3rd click. Whether they were the first in their document was not checked. | Not established. |
| **Browser or CDP** | The binding call is inside the figure. Requests came near R2 (−793 ms, +31.5 ms). | Those requests were not at the same moment. The binding is the same in every run. | Not established. |
| **Observer and mutation processing** | R2's `flush()` handled the press's mutations inside the handler. | The same happens on every `at_press_start` click here, all of which took 0.2–0.6 ms. | Not established. |
| **CPU contention or scheduling** | <ul><li>R2's input delay was 3.6 ms, its run's highest: the thread was busy or descheduled just before.</li><li>Here, whole-machine load reached 93%, with queue lengths up to 54.</li><li>The owner's Chrome was in use, and earlier reports note this machine running slower than on Day 1 (`DAY5.md`).</li></ul> | <ul><li>R1's input delay was 0.1 ms.</li><li>In this experiment, handler time was unrelated to input delay (ρ = 0.05) and to CPU (ρ = 0.06); input delays up to 3.6 ms came with fast handlers.</li><li>No CPU data exists for Phase B.</li></ul> | Not established. |
| **Being the first runs after a build** | S1 and S2 were the first two runs after O3 was built. | The first run of each executable here had no overrun (maximum 1.0 ms). The original conditions, a fresh build and whatever ran just after it, were not reproduced exactly. | Not established. |

## 8. What could not be established

- **The cause of any of the four overruns.**
- **For S1 and S2:** their exact actions. Per-action times are not kept by these tests, and the printed rows were deleted after Phase B; only the transcript holds them.
- **The machine's state at the four moments:** Phase B did not sample CPU, and did not record whether the owner's Chrome was busy.
- **Garbage-collection, compilation or tracing data:** none was taken. Collecting it needs a change to the instrumentation or to the test harness, which the brief does not permit.
- **Per-handler intent times:** they are kept nowhere.
- **Whether overruns are now rarer:**
  - **Reference:** 0 of 390 O3 actions here, against 2 of 460 in Phase B (Fisher p = 0.50, treating actions as independent). Counted by run: 0 of 30 against 2 of 40 (p = 0.50).
  - **Synthetic:** 0 of 30 O3 runs, against 2 of 22 (p = 0.17).
  - **Detection limits:** the experiment cannot tell those rates apart.
    - If Phase B's 0.43% per action were the true rate, and actions were independent, seeing none in 390 would happen 18% of the time.
    - Grouping within runs makes seeing none more likely still.
- **Whether HEAD and O3 differ at the rate where overruns live,** about 0.4% of actions. Telling that apart needs thousands of actions per recorder.
  - **The nominal bound:** for each recorder, 0 of 390 gives a nominal one-sided 95% upper bound of 0.77% per action.
  - **Why it is only nominal:** it assumes independent actions, and the 390 were grouped within 30 repeated runs, so it is not a valid 95% bound as stated. If outcomes within a run are correlated, the real bound is wider.
  - **By run, a different quantity from the per-action rate:** 0 of 30 gives 9.5% as the one-sided 95% upper bound for the probability that a run contains an overrun, assuming independent runs.
  - **Either way,** it cannot exclude Phase B's 0.43%.

## 9. Is the 2 ms criterion still unmet?

**Yes, as recorded.** The four Phase B measurements stand, and no cause was found that would set them aside. With the 0.1 ms step allowed for:
- R1 (2.30) is over 2 ms by more than the step;
- R2 and S2 (2.10) are at least about 2.0 ms;
- S1 (2.00) may or may not have truly exceeded 2 ms, but it fails the test's rule.

This experiment observed no overrun:
- 780 reference actions, none of whose capturing handlers went over 1 ms;
- 60 per-run intent maxima, the slowest 1.2 ms (once with each recorder);
- 180 per-test maxima of each kind, plus the budget assertions in every passing synthetic test.

That shows overruns did not reproduce on demand. It cannot exclude the rate Phase B observed (section 8). **It does not show that they are gone.** Overruns of the same size occurred with HEAD's recorder before O3, so A29 has been met only intermittently since before this phase.

## 10. Recommendation: should A29 block Phase B?

**Recommendation: A29 should not block Phase B on account of O3. It should stay open as a criterion the recorder does not yet reliably meet, tracked apart from Phase B.**
- **The cause:** nothing attributes the overruns to O3.
- **The comparison:** the like-for-like comparison detected no difference, and no regression in mean capturing-handler time.
- **On the synthetic paths,** O3 is faster.
- **The history:** the same class of overrun occurred with HEAD's recorder three times.

Holding Phase B back on A29 would hold HEAD back for the same reason.

**The choice is the project owner's.** Either way, `boundary.rs` and the other suites that assert the budget can fail now and then on A29 with no code change: 2 of 22 runs did in Phase B, and the earlier reports record the same. Accepting Phase B means accepting that intermittent failure until a cause is found.

The owner decided on 2026-11-23: see section 12.

## 11. Optimisation and diagnosis ideas (proposals only, nothing implemented)

None of these was done. Each needs the owner's approval first, because each changes the instrumentation, the tests or the recorder.

1. **Time each part of `begin()`.** Take readings after `evidence`, `flush`, the path decision and `send`, and keep them with the action. This would attribute the next overrun to a part of the handler.
   - **Evidence it is needed:** the audit (section 3) shows only the total is kept.
   - **Validation:** run the reference workflow alternated with and without the readings, 30 and 30. Check that the per-action median and 99th percentile do not move.
2. **Keep intent times per handler,** not only as the run maximum. Report the pointer-down listener as the sum of its parts.
   - **Evidence:** section 3.
   - **Validation:** as in 1. Then confirm that the reported pointer-down figure is at least the old maximum.
3. **Record garbage collection and scheduling during a long soak.** Use Chrome tracing (V8 garbage-collection and scheduler categories) in a separate, opt-in soak run, so the normal tests' timing is unaffected.
   - **Evidence:** garbage collection and contention are plausible, but unobserved (section 7).
   - **Validation:** for each overrun seen, check whether a collection or a long task overlaps its window. A cause is claimed only if that happens repeatedly.
4. **Measure the rate rather than chase single runs.** For example, 300 or more reference runs per recorder, alternated, at about 50 s each.
   - **The bound it would give:** a nominal per-action bound near 0.08%, which assumes independent actions. Counted by run, 0 of 300 would give about 1% as the one-sided 95% upper bound for the probability that a run contains an overrun, assuming independent runs. That is a different quantity from the per-action rate.
   - **What it could show:** a difference between HEAD and O3 at Phase B's rate.
   - **Evidence:** section 8.
   - **Validation:** predeclare the counts and a stopping rule, as here.
5. **Only if 1 implicates it, make `flush()`'s style-sheet walk cheaper.** For example, skip `sheets()` when no style element was added or removed since the last walk. This changes what the recorder detects, so it needs its own design and tests first.
   - **Evidence:** none yet that it causes overruns.
   - **Validation:** `mutation.rs`, including the existing style-gap test, unchanged and passing; then the A29 comparison as in 4.

## 12. Owner decision, 2026-11-23

> Accept Phase B O3 with an A29 exception. A29 remains open. Its 2 ms threshold, measurement method, and enforcing tests stay in force.

**What the exception leaves standing:**
- **All four Phase B failures stand as recorded:**
  - R1 at 2.30 ms;
  - R2 at 2.10 ms;
  - S2 at 2.10 ms;
  - S1, displayed as 2.00 ms. That reading fails the existing test rule (`ms < 2.0`, `common/mod.rs:119`), whatever its true duration within the clock's 0.1 ms step.
- **Comparable overruns occurred before O3** (section 2).
- **No cause was established** (sections 7 and 8).
- **No regression was detected** in mean capturing-handler time on the reference workflow: O3 minus HEAD, +0.007 ms (95% interval −0.007 to +0.023). The experiment cannot exclude the overrun rate Phase B observed (section 8).
- **A limitation stays visible:** the owner's unrelated Chrome workload was active throughout the comparison (13 to 31 processes, section 4). The comparison does not meet the brief's condition of no concurrent unrelated workload.

**What it does not change:**
- A29's 2 ms threshold;
- its measurement method (section 3);
- the tests that enforce it (`assert_handlers_within_budget` in `crates/tf-capture/tests/common/mod.rs`). Those tests can still fail now and then on A29.

**Unchanged by this closeout:**
- **Earlier reports:** Phase 0, Phase A and Phase B, and their figures.
- **Code:** the recorder, the instrumentation, the tests and the O3 implementation, all as found.

**Where it is recorded:** `docs/DESIGN.md` rev 18:
- A30 gains O3's wording;
- A29's status is recorded as open, with this exception;
- section 10.1 gains a decision row;
- section 10.2 gains ledger rows for Phase B and for this investigation.

## Data and files

**Session files.** The 60 reference sessions this experiment wrote are under `%TEMP%\tf-tests\replay-rwa-<pid>\sessions\<session>`, as every run of that test writes them. They were left in place. The appendix maps each run to its session, so the per-action data can be read again with the recorder known.

**Deleted.** The investigation's own files, outside the repository, were deleted after this report was written:
- the copy of the tree and its builds;
- the run driver, the run log and the CPU samples.

Every per-run figure is reproduced below.

## Appendix: every run

**R, reference workflow 1.** A29 figures in ms. The session id is the directory under `replay-rwa-<pid>\sessions`.

| Run | Order | Recorder | Presses | Start (UTC) | Duration | Exit | 13/13 proven, API stopped | Slowest capturing | Slowest intent | Session |
|---|---|---|---|---|---|---|---|---|---|---|
| R01-head-fast | 1 | HEAD | fast | 04:01:54Z | 80 s | 0 | yes | 0.40 | 0.80 | `1795406558593-24024` |
| R01-o3-fast | 2 | O3 | fast | 04:03:20Z | 53 s | 0 | yes | 0.40 | 0.70 | `1795406623050-16172` |
| R01-head-50 | 3 | HEAD | 50 ms | 04:04:20Z | 51 s | 0 | yes | 0.40 | 0.90 | `1795406680853-3652` |
| R01-o3-50 | 4 | O3 | 50 ms | 04:05:18Z | 53 s | 0 | yes | 0.40 | 0.90 | `1795406739406-4812` |
| R02-o3-fast | 5 | O3 | fast | 04:06:16Z | 48 s | 0 | yes | 0.40 | 0.80 | `1795406795850-13104` |
| R02-head-fast | 6 | HEAD | fast | 04:07:10Z | 45 s | 0 | yes | 0.40 | 0.90 | `1795406846318-33492` |
| R02-o3-50 | 7 | O3 | 50 ms | 04:08:01Z | 45 s | 0 | yes | 0.40 | 0.80 | `1795406897289-34920` |
| R02-head-50 | 8 | HEAD | 50 ms | 04:08:52Z | 46 s | 0 | yes | 0.40 | 0.80 | `1795406948414-14760` |
| R03-head-fast | 9 | HEAD | fast | 04:09:43Z | 46 s | 0 | yes | 0.60 | 0.80 | `1795407000255-34912` |
| R03-o3-fast | 10 | O3 | fast | 04:10:35Z | 45 s | 0 | yes | 0.50 | 0.90 | `1795407051115-24768` |
| R03-head-50 | 11 | HEAD | 50 ms | 04:11:26Z | 46 s | 0 | yes | 0.40 | 0.80 | `1795407102240-24260` |
| R03-o3-50 | 12 | O3 | 50 ms | 04:12:17Z | 46 s | 0 | yes | 0.50 | 0.80 | `1795407153935-11044` |
| R04-o3-fast | 13 | O3 | fast | 04:13:09Z | 46 s | 0 | yes | 0.40 | 0.80 | `1795407205907-36224` |
| R04-head-fast | 14 | HEAD | fast | 04:14:01Z | 45 s | 0 | yes | 0.40 | 0.90 | `1795407256805-6580` |
| R04-o3-50 | 15 | O3 | 50 ms | 04:14:51Z | 46 s | 0 | yes | 0.30 | 0.80 | `1795407308037-37396` |
| R04-head-50 | 16 | HEAD | 50 ms | 04:15:43Z | 46 s | 0 | yes | 0.30 | 0.70 | `1795407360133-35672` |
| R05-head-fast | 17 | HEAD | fast | 04:16:35Z | 45 s | 0 | yes | 0.30 | 0.80 | `1795407412216-34476` |
| R05-o3-fast | 18 | O3 | fast | 04:17:27Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795407463553-7980` |
| R05-head-50 | 19 | HEAD | 50 ms | 04:18:18Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795407514812-25136` |
| R05-o3-50 | 20 | O3 | 50 ms | 04:19:10Z | 48 s | 0 | yes | 0.30 | 1.00 | `1795407566193-37832` |
| R06-o3-fast | 21 | O3 | fast | 04:20:04Z | 45 s | 0 | yes | 0.30 | 0.70 | `1795407619754-7768` |
| R06-head-fast | 22 | HEAD | fast | 04:20:56Z | 45 s | 0 | yes | 0.40 | 0.70 | `1795407672116-7020` |
| R06-o3-50 | 23 | O3 | 50 ms | 04:21:46Z | 46 s | 0 | yes | 0.30 | 0.80 | `1795407722661-36532` |
| R06-head-50 | 24 | HEAD | 50 ms | 04:22:38Z | 46 s | 0 | yes | 0.30 | 0.80 | `1795407774235-10668` |
| R07-head-fast | 25 | HEAD | fast | 04:23:29Z | 45 s | 0 | yes | 0.30 | 0.80 | `1795407825336-36636` |
| R07-o3-fast | 26 | O3 | fast | 04:24:20Z | 45 s | 0 | yes | 0.40 | 0.90 | `1795407876273-36164` |
| R07-head-50 | 27 | HEAD | 50 ms | 04:25:11Z | 46 s | 0 | yes | 0.30 | 0.70 | `1795407927723-584` |
| R07-o3-50 | 28 | O3 | 50 ms | 04:26:03Z | 46 s | 0 | yes | 0.30 | 0.70 | `1795407978984-26232` |
| R08-o3-fast | 29 | O3 | fast | 04:26:55Z | 46 s | 0 | yes | 0.50 | 0.90 | `1795408031250-12436` |
| R08-head-fast | 30 | HEAD | fast | 04:27:46Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408082666-6688` |
| R08-o3-50 | 31 | O3 | 50 ms | 04:28:37Z | 46 s | 0 | yes | 0.30 | 0.80 | `1795408134008-10992` |
| R08-head-50 | 32 | HEAD | 50 ms | 04:29:29Z | 46 s | 0 | yes | 0.50 | 0.90 | `1795408185561-9136` |
| R09-head-fast | 33 | HEAD | fast | 04:30:21Z | 46 s | 0 | yes | 0.40 | 0.80 | `1795408238059-19092` |
| R09-o3-fast | 34 | O3 | fast | 04:31:13Z | 46 s | 0 | yes | 0.40 | 0.80 | `1795408289681-36480` |
| R09-head-50 | 35 | HEAD | 50 ms | 04:32:04Z | 46 s | 0 | yes | 0.60 | 0.70 | `1795408340223-35424` |
| R09-o3-50 | 36 | O3 | 50 ms | 04:32:56Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408392530-34656` |
| R10-o3-fast | 37 | O3 | fast | 04:33:48Z | 46 s | 0 | yes | 0.70 | 1.00 | `1795408444512-34924` |
| R10-head-fast | 38 | HEAD | fast | 04:34:39Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408495836-32244` |
| R10-o3-50 | 39 | O3 | 50 ms | 04:35:31Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408546994-37544` |
| R10-head-50 | 40 | HEAD | 50 ms | 04:36:22Z | 47 s | 0 | yes | 0.40 | 0.80 | `1795408599260-36976` |
| R11-head-fast | 41 | HEAD | fast | 04:37:15Z | 46 s | 0 | yes | 0.50 | 1.20 | `1795408651323-37492` |
| R11-o3-fast | 42 | O3 | fast | 04:38:06Z | 46 s | 0 | yes | 0.40 | 0.90 | `1795408702703-35952` |
| R11-head-50 | 43 | HEAD | 50 ms | 04:38:58Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408754264-10424` |
| R11-o3-50 | 44 | O3 | 50 ms | 04:39:49Z | 46 s | 0 | yes | 0.40 | 0.70 | `1795408806203-27864` |
| R12-o3-fast | 45 | O3 | fast | 04:40:41Z | 46 s | 0 | yes | 0.30 | 0.80 | `1795408857935-35640` |
| R12-head-fast | 46 | HEAD | fast | 04:41:32Z | 45 s | 0 | yes | 0.60 | 0.80 | `1795408908538-25196` |
| R12-o3-50 | 47 | O3 | 50 ms | 04:42:23Z | 46 s | 0 | yes | 0.40 | 1.00 | `1795408959049-35092` |
| R12-head-50 | 48 | HEAD | 50 ms | 04:43:14Z | 46 s | 0 | yes | 0.40 | 1.00 | `1795409010966-20928` |
| R13-head-fast | 49 | HEAD | fast | 04:44:06Z | 45 s | 0 | yes | 0.60 | 0.80 | `1795409062308-29852` |
| R13-o3-fast | 50 | O3 | fast | 04:44:57Z | 45 s | 0 | yes | 0.40 | 0.90 | `1795409113162-30264` |
| R13-head-50 | 51 | HEAD | 50 ms | 04:45:48Z | 47 s | 0 | yes | 0.40 | 0.80 | `1795409164483-36700` |
| R13-o3-50 | 52 | O3 | 50 ms | 04:46:40Z | 49 s | 0 | yes | 0.70 | 1.00 | `1795409216950-37772` |
| R14-o3-fast | 53 | O3 | fast | 04:47:36Z | 53 s | 0 | yes | 0.80 | 0.90 | `1795409278394-37008` |
| R14-head-fast | 54 | HEAD | fast | 04:48:34Z | 45 s | 0 | yes | 0.40 | 0.80 | `1795409330279-12000` |
| R14-o3-50 | 55 | O3 | 50 ms | 04:49:26Z | 47 s | 0 | yes | 0.30 | 0.70 | `1795409382177-26360` |
| R14-head-50 | 56 | HEAD | 50 ms | 04:50:20Z | 51 s | 0 | yes | 0.40 | 1.00 | `1795409439602-34720` |
| R15-head-fast | 57 | HEAD | fast | 04:51:16Z | 60 s | 0 | yes | 0.40 | 1.00 | `1795409503867-34996` |
| R15-o3-fast | 58 | O3 | fast | 04:52:23Z | 52 s | 0 | yes | 0.40 | 1.20 | `1795409563821-18564` |
| R15-head-50 | 59 | HEAD | 50 ms | 04:53:21Z | 50 s | 0 | yes | 0.60 | 0.80 | `1795409620612-38004` |
| R15-o3-50 | 60 | O3 | 50 ms | 04:54:17Z | 51 s | 0 | yes | 0.50 | 0.80 | `1795409677839-4808` |

**S, `boundary.rs`.** Each test's slowest capturing and slowest intent handler, in ms. "Failed tests" on HEAD are the three written to fail on its recorder.

| Run | Order | Recorder | Start (UTC) | Duration | Exit | Failed tests | ahead: capturing / intent | late: capturing / intent | off: capturing / intent | Budget messages |
|---|---|---|---|---|---|---|---|---|---|---|
| S01-head | 61 | HEAD | 04:55:14Z | 30 s | 101 | 3 | 0.50 / 0.80 | 0.70 / 0.50 | 1.00 / 0.60 | 0 |
| S01-o3 | 62 | O3 | 04:55:50Z | 26 s | 0 | 0 | 0.40 / 0.60 | 0.40 / 0.50 | 0.40 / 0.70 | 0 |
| S02-o3 | 63 | O3 | 04:56:22Z | 34 s | 0 | 0 | 0.40 / 0.70 | 0.50 / 0.50 | 0.60 / 0.60 | 0 |
| S02-head | 64 | HEAD | 04:57:03Z | 25 s | 101 | 3 | 0.40 / 0.60 | 0.90 / 0.80 | 1.20 / 0.50 | 0 |
| S03-head | 65 | HEAD | 04:57:34Z | 25 s | 101 | 3 | 0.40 / 0.50 | 1.40 / 0.40 | 1.10 / 0.70 | 0 |
| S03-o3 | 66 | O3 | 04:58:06Z | 32 s | 0 | 0 | 0.40 / 0.60 | 0.40 / 0.50 | 0.50 / 0.80 | 0 |
| S04-o3 | 67 | O3 | 04:58:44Z | 25 s | 0 | 0 | 0.40 / 0.40 | 1.30 / 0.60 | 0.50 / 0.50 | 0 |
| S04-head | 68 | HEAD | 04:59:15Z | 26 s | 101 | 3 | 0.70 / 0.60 | 0.60 / 0.60 | 0.80 / 0.50 | 0 |
| S05-head | 69 | HEAD | 04:59:47Z | 30 s | 101 | 3 | 0.50 / 0.60 | 0.50 / 0.40 | 1.10 / 0.60 | 0 |
| S05-o3 | 70 | O3 | 05:00:24Z | 30 s | 0 | 0 | 0.40 / 0.60 | 0.30 / 0.40 | 0.50 / 0.60 | 0 |
| S06-o3 | 71 | O3 | 05:01:00Z | 25 s | 0 | 0 | 0.50 / 0.70 | 0.50 / 0.70 | 0.40 / 0.80 | 0 |
| S06-head | 72 | HEAD | 05:01:28Z | 22 s | 101 | 3 | 0.70 / 0.50 | 0.50 / 0.80 | 0.80 / 0.50 | 0 |
| S07-head | 73 | HEAD | 05:01:54Z | 26 s | 101 | 3 | 0.60 / 0.60 | 1.30 / 0.70 | 1.20 / 0.70 | 0 |
| S07-o3 | 74 | O3 | 05:02:25Z | 25 s | 0 | 0 | 0.40 / 0.90 | 0.50 / 0.70 | 0.60 / 0.60 | 0 |
| S08-o3 | 75 | O3 | 05:02:55Z | 36 s | 0 | 0 | 0.50 / 0.50 | 0.50 / 0.50 | 0.40 / 0.60 | 0 |
| S08-head | 76 | HEAD | 05:03:38Z | 23 s | 101 | 3 | 0.50 / 0.60 | 1.50 / 0.40 | 1.10 / 0.60 | 0 |
| S09-head | 77 | HEAD | 05:04:07Z | 22 s | 101 | 3 | 0.60 / 0.60 | 0.50 / 0.60 | 0.80 / 0.40 | 0 |
| S09-o3 | 78 | O3 | 05:04:35Z | 26 s | 0 | 0 | 0.40 / 0.50 | 1.10 / 0.80 | 0.60 / 0.70 | 0 |
| S10-o3 | 79 | O3 | 05:05:09Z | 30 s | 0 | 0 | 0.30 / 0.80 | 0.80 / 0.70 | 0.60 / 0.60 | 0 |
| S10-head | 80 | HEAD | 05:05:45Z | 30 s | 101 | 3 | 0.50 / 0.60 | 0.70 / 0.70 | 0.80 / 0.50 | 0 |
| S11-head | 81 | HEAD | 05:06:22Z | 29 s | 101 | 3 | 0.60 / 0.60 | 1.20 / 0.70 | 1.00 / 0.40 | 0 |
| S11-o3 | 82 | O3 | 05:06:56Z | 29 s | 0 | 0 | 0.50 / 0.60 | 1.00 / 0.50 | 0.80 / 0.50 | 0 |
| S12-o3 | 83 | O3 | 05:07:31Z | 25 s | 0 | 0 | 0.40 / 0.90 | 0.70 / 0.60 | 0.60 / 0.80 | 0 |
| S12-head | 84 | HEAD | 05:08:02Z | 28 s | 101 | 3 | 0.60 / 0.70 | 1.40 / 0.40 | 0.90 / 0.70 | 0 |
| S13-head | 85 | HEAD | 05:08:36Z | 23 s | 101 | 3 | 0.80 / 0.60 | 0.60 / 0.50 | 0.80 / 0.60 | 0 |
| S13-o3 | 86 | O3 | 05:09:06Z | 26 s | 0 | 0 | 0.70 / 0.70 | 0.60 / 0.50 | 0.60 / 0.60 | 0 |
| S14-o3 | 87 | O3 | 05:09:38Z | 26 s | 0 | 0 | 0.40 / 0.70 | 0.40 / 0.50 | 0.70 / 0.60 | 0 |
| S14-head | 88 | HEAD | 05:10:11Z | 27 s | 101 | 3 | 0.50 / 0.60 | 1.20 / 0.40 | 1.00 / 0.50 | 0 |
| S15-head | 89 | HEAD | 05:10:44Z | 29 s | 101 | 3 | 0.60 / 0.60 | 1.40 / 0.40 | 0.90 / 0.60 | 0 |
| S15-o3 | 90 | O3 | 05:11:19Z | 31 s | 0 | 0 | 0.80 / 0.70 | 0.50 / 0.60 | 0.60 / 0.60 | 0 |
| S16-o3 | 91 | O3 | 05:11:57Z | 33 s | 0 | 0 | 0.50 / 0.60 | 0.50 / 0.60 | 0.50 / 0.70 | 0 |
| S16-head | 92 | HEAD | 05:12:36Z | 24 s | 101 | 3 | 0.50 / 0.60 | 0.50 / 0.60 | 0.90 / 0.70 | 0 |
| S17-head | 93 | HEAD | 05:13:06Z | 22 s | 101 | 3 | 0.50 / 0.60 | 0.50 / 0.70 | 1.10 / 0.80 | 0 |
| S17-o3 | 94 | O3 | 05:13:35Z | 27 s | 0 | 0 | 0.50 / 0.50 | 0.40 / 0.70 | 0.70 / 0.60 | 0 |
| S18-o3 | 95 | O3 | 05:14:08Z | 33 s | 0 | 0 | 0.50 / 0.50 | 1.00 / 0.70 | 0.60 / 0.60 | 0 |
| S18-head | 96 | HEAD | 05:14:47Z | 22 s | 101 | 3 | 0.40 / 0.60 | 1.40 / 1.10 | 0.90 / 0.50 | 0 |
| S19-head | 97 | HEAD | 05:15:15Z | 28 s | 101 | 3 | 0.50 / 0.60 | 0.50 / 0.40 | 0.80 / 0.40 | 0 |
| S19-o3 | 98 | O3 | 05:15:49Z | 25 s | 0 | 0 | 0.40 / 0.40 | 0.50 / 0.50 | 0.60 / 0.60 | 0 |
| S20-o3 | 99 | O3 | 05:16:20Z | 25 s | 0 | 0 | 0.50 / 0.40 | 0.50 / 0.60 | 0.60 / 0.60 | 0 |
| S20-head | 100 | HEAD | 05:16:51Z | 28 s | 101 | 3 | 0.50 / 0.70 | 1.50 / 0.40 | 1.20 / 0.60 | 0 |
| S21-head | 101 | HEAD | 05:17:25Z | 30 s | 101 | 3 | 0.40 / 0.70 | 0.50 / 0.50 | 1.00 / 0.80 | 0 |
| S21-o3 | 102 | O3 | 05:18:00Z | 25 s | 0 | 0 | 0.50 / 0.80 | 0.50 / 0.70 | 0.50 / 0.80 | 0 |
| S22-o3 | 103 | O3 | 05:18:30Z | 26 s | 0 | 0 | 0.50 / 0.80 | 1.00 / 0.70 | 0.80 / 0.70 | 0 |
| S22-head | 104 | HEAD | 05:19:01Z | 30 s | 101 | 3 | 0.60 / 0.70 | 1.60 / 0.50 | 0.80 / 0.50 | 0 |
| S23-head | 105 | HEAD | 05:19:36Z | 26 s | 101 | 3 | 0.50 / 0.70 | 1.30 / 0.50 | 1.60 / 0.50 | 0 |
| S23-o3 | 106 | O3 | 05:20:08Z | 25 s | 0 | 0 | 0.40 / 0.70 | 0.90 / 0.60 | 0.70 / 0.70 | 0 |
| S24-o3 | 107 | O3 | 05:20:39Z | 24 s | 0 | 0 | 0.40 / 0.70 | 0.50 / 0.50 | 0.50 / 0.50 | 0 |
| S24-head | 108 | HEAD | 05:21:09Z | 24 s | 101 | 3 | 0.40 / 0.70 | 1.30 / 0.50 | 0.90 / 0.50 | 0 |
| S25-head | 109 | HEAD | 05:21:40Z | 23 s | 101 | 3 | 0.60 / 0.60 | 0.50 / 0.50 | 0.90 / 0.80 | 0 |
| S25-o3 | 110 | O3 | 05:22:09Z | 24 s | 0 | 0 | 0.70 / 0.70 | 0.40 / 0.70 | 0.50 / 0.50 | 0 |
| S26-o3 | 111 | O3 | 05:22:40Z | 26 s | 0 | 0 | 0.60 / 0.50 | 0.40 / 0.50 | 0.50 / 0.70 | 0 |
| S26-head | 112 | HEAD | 05:23:12Z | 27 s | 101 | 3 | 0.40 / 0.60 | 0.50 / 0.60 | 1.00 / 0.70 | 0 |
| S27-head | 113 | HEAD | 05:23:46Z | 28 s | 101 | 3 | 0.40 / 0.70 | 0.60 / 0.50 | 0.80 / 0.50 | 0 |
| S27-o3 | 114 | O3 | 05:24:20Z | 32 s | 0 | 0 | 0.40 / 0.70 | 0.50 / 0.60 | 0.60 / 0.50 | 0 |
| S28-o3 | 115 | O3 | 05:24:58Z | 25 s | 0 | 0 | 0.60 / 0.60 | 0.40 / 0.70 | 0.60 / 0.60 | 0 |
| S28-head | 116 | HEAD | 05:25:27Z | 26 s | 101 | 3 | 0.40 / 0.60 | 1.30 / 0.50 | 1.00 / 0.60 | 0 |
| S29-head | 117 | HEAD | 05:25:59Z | 25 s | 101 | 3 | 0.70 / 0.60 | 1.20 / 0.40 | 1.00 / 0.40 | 0 |
| S29-o3 | 118 | O3 | 05:26:29Z | 32 s | 0 | 0 | 0.40 / 0.70 | 1.20 / 0.70 | 1.50 / 0.90 | 0 |
| S30-o3 | 119 | O3 | 05:27:07Z | 28 s | 0 | 0 | 0.40 / 0.50 | 0.50 / 0.50 | 0.60 / 0.60 | 0 |
| S30-head | 120 | HEAD | 05:27:41Z | 25 s | 101 | 3 | 0.50 / 0.60 | 1.20 / 0.50 | 0.90 / 0.40 | 0 |
