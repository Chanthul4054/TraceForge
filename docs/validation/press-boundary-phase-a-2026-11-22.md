# Phase A: the cost of the press boundary (O3), 2026-11-22

Phase A of [the press-time locator checks proposal](../proposals/press-time-locator-checks.md): a measurement of how its recommended rule, O3, would change locator verification in the two reference workflows. Measurement only. Nothing in the recorder, the locator rules, A30, the session format, the generated code, the replay, the reference application, A13, A29 or any test-helper budget was changed. Nothing was committed or pushed.

**Result: O3 would change no verification result in either reference workflow, with either press.**

- **Data:** 40 recordings, 10 per workflow per press condition. All ended normally.
- **Actions:** 460 recorded. Every one was produced by a trusted press under A30's definition. None was ambiguous.
- **Today:** 420 actions are verified (91.3%): 100 `before_action`, 320 `at_press_start`, 0 `after_action`. 40 are unresolved (8.7%): workflow 2, steps 5 and 6, in every run.
- **The evidence behind every verified action** is a check made before pointer-down. No check made after pointer-down verifies any of them.
- **Under O3:**
  - The same counts in every category, in every group.
  - 0 verified actions become `unresolved`.
  - 0 actions are indeterminate.
  - Coverage changes by **0.0 percentage points**.
  - The only difference: workflow 2's step 6 (20 actions) is still `unresolved`, but it is decided at the action, with a different reason.
- **Why nothing changes:**
  - Checks are made while a press is held: 233 in all, 208 of them during the 50 ms presses.
  - **None of them served any action.** A fill is reported in its press's own pointer-down task, before any check can run. For a click, the button's ripple (Material UI's `TouchRipple`) changes a class at pointer-up, which voids any mid-press check just before the click; A30's press-start entry then serves. That change came before 240 of the 260 clicks, including all 129 that had a mid-press check of their own element.
- **What this means:**
  - O3 costs nothing on these workflows.
  - These workflows also never exercise the defect that O3 corrects. They can show neither O3's benefit nor its cost on an application without such a change at pointer-up. Section 13 says what that leaves open.
- **Limitations of the measurement** (sections 4, 8, 9 and 11):
  - 2 of the 240 held presses were not 50 ms by the events' own timestamps (8.3 and 65.8 ms, in one run).
  - The diagnostics took up to 1.1 ms in one handler.
  - The project owner's Chrome exited during the 51st of 52 runs, for a reason not established.

## 1. Starting and final state

| | Expected by the task | Found at the start | At the end |
|---|---|---|---|
| Branch | `development` | `development` | `development` |
| HEAD | not assumed | `30f6772` (also `origin/development`; `origin/main` is the merge `65487de`) | `30f6772` |
| Staged or unstaged changes | none | none | none |
| Untracked | the proposal and the Phase 0 report | `docs/proposals/press-time-locator-checks.md` (SHA-256 `c947f0f39dd519c89b78…`); `docs/validation/phase0-deadline-validation-2026-11-22.md` (`8a998f726b440a690ae0…`) | the same two files, with the same hashes, plus this report |
| Reference workflows | as at `db3aab5` | `replay.rs`, `recorder.js` and `testkit.rs` last changed at `db3aab5`; `reference/rwa` at `0729f68`, built | unchanged |

- **No difference from what the task expected.**
- **Neither the proposal nor the Phase 0 report was modified.**
- **Nothing was committed or pushed.**
- **`reference/rwa`:** `data/database.json` differs from its committed version. Every run of these tests does that: each run copies the seed over the file, and the API writes to it. The application's source and build were not touched.

## 2. Environment

- **Machine:** the one used for the Phase 0 validation earlier the same day. AMD Ryzen AI 9 HX 370 (12 cores, 24 logical), 31.1 GB RAM. Windows 11 Pro 10.0.26300.
- **Tools:**
  - Chrome 158.0.8127.36, headless, as the tests launch it;
  - Node v24.20.0;
  - rustc and cargo 1.99.1;
  - Playwright 1.65.1, the recorder's locator engine and the replay's;
  - the reference application `cypress-io/cypress-realworld-app` at `0729f68`, built (the test checks the commit).
- **Not a prepared machine.** The project owner's own Chrome was open for the pilot and the first 50 runs, with 16 to 24 processes, all in one process tree started before the measurement. It exited during the 51st run (section 11). No machine preparation of the kind A13 requires was done. A13 was not run.
- **Debug builds** (`dev` profile), as the existing runs use, built once before the runs.

## 3. Method

### What was run

- **The code under test** is `30f6772` (HEAD), exported with `git archive` into a scratch directory outside the repository.
  - `reference/rwa` (the reference application at `0729f68`, built) and `spikes/replay/node_modules` (Playwright) are git-ignored installs. They were linked into the copy, not copied, so every run used the same application build and the same Playwright as the repository's own runs.
  - The copy was built into a scratch target directory. The repository's `target` was not used.
- **Two copies:**
  - **Instrumented:** three files changed, listed in section 4 and in full in appendix B. All 40 measured recordings come from it.
  - **Control:** the same, except that `recorder.js` is byte-identical to `30f6772`. 12 recordings, to check that the instrumentation does not change what the recorder reports (section 9).
- **Each recording** is the existing test, unchanged in content, run as `cargo test -p tf-cli --test replay <test> -- --ignored --nocapture --exact`:
  - workflow 1 is `independent_reference_application` (sign-in, bank account, lists, notification);
  - workflow 2 is `independent_reference_payment_flow` (sign-in, contact search, payment).
  - The test records, generates, then replays with the API stopped, exactly as in the repository. Its assertions are unchanged; none was added.
- **Conditions:**
  - **Fast press:** the testkit's `press_at` as it is: two awaited `Input.dispatchMouseEvent` calls, `mousePressed` then `mouseReleased`.
  - **50 ms press:** the same two calls, with the release sent 50 ms after the press was sent (`TF_PRESS_HOLD_MS=50`, read only by the copy's testkit).
  - Both conditions measure the duration in the page, at the recorder's own `pointerdown` and `pointerup` listeners.
- **Order:** 10 rounds of workflow 1 fast, workflow 1 50 ms, workflow 2 fast, workflow 2 50 ms, run sequentially, one test process at a time. A control round of the same four came after rounds 3, 6 and 9.
- **Pilot:** 5 recordings before the series, to check the pipeline. They are not among the 40 (section 11).

### What the driver did

A driver script outside the repository ran each recording and recorded the following.

- **Exit code and wall time**, with an outer limit of 900 s.
- **Leftover check, before and after each run.** It counted test-owned processes and listeners:
  - Chrome or `chrome-headless-shell` whose command line holds `remote-debugging-pipe`, `tf-tests` or `ms-playwright`;
  - any Chrome whose process tree does not lead back to a Chrome started without those flags (a test browser's child processes);
  - Node whose command line names this repository, the scratch copy, `spikes` or `ts-node`;
  - listeners on ports 3000 and 3001.
- **A repeat of the check 10 s later** if anything was left right after a run.
- **A count of the project owner's own Chrome processes**, before and after each run.
- **Stop conditions:** anything test-owned running before a run, anything left 10 s after one, or three recordings in a row that did not end normally.

**A positive control of the leftover check.** It was sampled 30 s into the pilot's workflow 2 run, while the test was running. It found:
- the test's browser: 11 Chrome processes, by command line and, the same 11, by process tree;
- the static file server;
- both listeners.

The API's Node process (`ts-node`, started with a relative path) was not matched by the command-line pattern; it was covered by its listener on port 3001. `ts-node` was then added to the pattern, and that pattern was used for all 52 runs.

## 4. Instrumentation

### In the copy's `recorder.js`: passive records

All records go into an array in the recorder's own isolated world (`globalThis.__tfDiag`), with `performance.now()` times. The page cannot reach that world. The array was read once per run, at the end of the drive, after the last action and the test's own 1.5 s wait.

| Record | Where | What it holds |
|---|---|---|
| `down` | first statement of the `pointerdown` capture listener, before the recorder's own `flush()` | time and event timestamp; the pressed element and the focused field; whether the recorder noted a check for each (A30's `press`); whether it was watching the page; `gen`, the count of changes the recorder had seen after its `flush()` (the proposal's sketch, step 3) |
| `up` | `pointerup` listener | time and event timestamp |
| `keep` | `keep()` | every cached check: the time it was made (the sketch's step 2 stamp), the element, whether it was a check ahead, the style-sheet signature, the change count |
| `chg` | `changed()` | every change the recorder saw, counted (the sketch's step 1 counter), with what changed |
| `run`, `jobchk` | `run()` | each resolver task; each queue check, with what it found (connected, `job.changed`, state drift, change count) |
| `begin` | `begin()`, after its `flush()` and before A30's decision | the action and its event (type, trusted, `detail`); the press it belongs to; the cached check `cache.get(el)` returned, and when it was made; A30's conditions, evaluated read-only without consuming the press-start entry; the change count; after the decision, what served the action |
| `end`, `tick`, `uptick` | `end()`; the recorder's existing `setTimeout(0)` callbacks | when the action's dispatch had finished; the first timer task after the action and after pointer-up |
| `mut` | an **independent** `MutationObserver` on the document, from document start, with the recorder's options, never disconnected | DOM mutations, as ground truth apart from the recorder's own observer. Its pending records are taken at every instrumented point, so each mutation is placed before the point that follows it. |

- **No recorder decision reads any of these.** The added statements push to the array, stamp a property on an entry and read variables. `JSON.stringify(o.target)` is computed once more, only when A30's own condition would compute it.
- **Order, not timestamps,** decides whether a check came before pointer-down. `performance.now()` has 0.1 ms resolution here. Positions in the array are strictly ordered. The recorder's own `held` flag was used as a cross-check.

### In the copy's testkit and reference tests

- **`press_at`:** with `TF_PRESS_HOLD_MS` unset or 0, the two calls are exactly as in the repository. With 50, it spins (`yield_now`) until 50 ms after the press was sent, then sends the release.
- **The two reference workflows:** at the end of the drive, they read `__tfDiag`. After the recording, they copy the session file and write the generation and replay reports, all to a scratch output directory.

The complete diff of the three files against `30f6772` is in appendix B.

### Limitations of the instrumentation

- **Scope of the setup.** One machine; headless Chrome 158; debug builds; two workflows on one application (`cypress-realworld-app`, Material UI). Nothing here is evidence about other applications.
- **The 50 ms press is exact.** People's presses vary, and are often longer; no hold other than 50 ms was measured.
- **What counts as a change.**
  - The recorder's witness is DOM mutation records plus the style-sheet signature (the number of sheets and rules). The independent observer sees DOM mutations only.
  - Neither sees an edit inside an existing style rule, or a property-only change other than the target's `disabled`, `checked` and `value` (the known gaps, DAY2.md).
  - "Established" in section 7 is therefore relative to these witnesses.
- **Per document.** `__tfDiag` lives in one document. Each run's session recorded exactly one document (section 6), so nothing was lost to a navigation.
- **Cost in the handlers.** The added statements run inside the recorder's handlers. Their longest time in any one handler is in section 6's tables, at the 0.1 ms resolution of the clock. Part of it falls inside the recorder's own A29 figures. Section 9 compares with the control copy, which has no added statements.
- **The hypothetical queue check.** For an action that a check after pointer-down verifies today, O3 would queue it instead. When that queue check would have run is derived from the event order with the rules in section 5, and a case they cannot place is marked indeterminate.
- **Not measured here:**
  - the cost of O3 itself, which is not implemented;
  - the broader definitions of a press-produced action in the proposal's open question 1 (drags, double clicks, other pointers), which the workflows do not contain.

## 5. How each action was classified

The classification is done by a script outside the repository, from each run's records. No step depends on judging whether a change is relevant to a locator.

**Press-produced.** A30's own definition, the proposal's minimum (open question 1), from the evidence only:
- **a click:** trusted, `detail > 0`, reported while the recorder's pointer-up flag for that press was set (before the next task after pointer-up), on the element pressed at pointer-down;
- **a fill:** a trusted `change` of a text field that was no longer focused, reported between that press's pointer-down and pointer-up, the field being the one focused at pointer-down.
- An action that matches part of either is **ambiguous** and kept apart. Anything else is not press-produced, and O3 does not apply to it.

**Today's result** is the action's resolution in the session file. The `begin` record's "what served it" was checked against it for every action (section 10).

**When today's evidence was made.**
- `before_action`: the cached check `cache.get(el)` returned. Its `keep` record comes before or after the press's `down` record.
- `at_press_start`: the press-start entry. It was made before pointer-down by construction, and its position confirms this.
- `after_action`: the queue check, always after pointer-down.

**O3, hypothetically.** Section 6 of the proposal and its sketch, applied in order:
1. A cached check made before pointer-down that still holds at the action: `before_action`.
2. A cached check made before pointer-down that was ready and was then voided by state drift: as today, A30 is not consulted. Steps 4 and 5 apply. (This did not occur.)
3. A30's press-start entry, if A30's existing conditions hold (an entry was held; same element; target evidence unchanged; no state drift): `at_press_start`.
4. Otherwise, if the recorder had seen any change after its pointer-down `flush()` and up to the action (its change count at the action, after `begin`'s `flush()`, above `gen`): `unresolved`.
5. Otherwise, if the action is queued today, its queue check is the one O3 would make, with no change since pointer-down: today's queue result.
6. Otherwise (a check made after pointer-down verifies it today, and O3 refuses that check), it would be queued:
   - a change seen during its own dispatch: `unresolved`;
   - no change until the next resolver task: `after_action`;
   - a resolver task already pending, and a change before it: `unresolved`;
   - any other ordering: indeterminate.

**Valid at the replay point** (the page as it was at pointer-down, where the replay resolves the target): established only when both of these hold.
- The verifying check was made before pointer-down, and neither the recorder's witness nor the independent observer saw a change between the check and pointer-down (style-sheet signatures equal).
- Or, for a check made after pointer-down, neither saw a change between pointer-down and the check.

Nothing else was inferred.

## 6. Results: all 40 recordings

- **No run is missing or repeated.**
- **Every recording:**
  - exited 0;
  - ended `stopped` (normally);
  - recorded exactly one document;
  - passed the test's own assertions.
- **Isolation:** port 3001 received 0 connections during every replay, with the API stopped. The generation and replay verdicts are those of the repository's runs (workflow 1 `complete` / `passed`; workflow 2 `incomplete` / `incomplete`).
- **Nothing was left running after any run.**

#### Workflow 1, fast press

| Run | Wall s | Exit | Ended | Records | Actions | Press-produced | Today B / P / A / U | O3 B / P / A / U / I | Press ms (min / median / max) | Mid-press checks | A29 capture / intent ms | Diag cost max ms | Port 3001 | Generate / replay | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 48.7 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.4 / 4.8 / 30.3 | 2 | 0.60 / 1.40 | 0.2 | 0 | complete / passed | none |
| 2 | 49.2 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 3.1 / 4.7 / 19.3 | 0 | 0.60 / 0.70 | 0.2 | 0 | complete / passed | none |
| 3 | 48.0 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 3.2 / 9.7 / 24.9 | 2 | 1.60 / 1.10 | 1.1 | 0 | complete / passed | none |
| 4 | 47.5 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.7 / 4.9 / 27.6 | 2 | 0.60 / 0.80 | 0.1 | 0 | complete / passed | none |
| 5 | 47.6 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 3.6 / 6.2 / 20.5 | 2 | 0.50 / 0.80 | 0.1 | 0 | complete / passed | none |
| 6 | 47.4 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.8 / 5.1 / 21.5 | 0 | 0.40 / 1.00 | 0.2 | 0 | complete / passed | none |
| 7 | 53.3 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.9 / 5.7 / 20.8 | 0 | 1.30 / 1.00 | 0.1 | 0 | complete / passed | none |
| 8 | 48.0 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.8 / 5.4 / 34.5 | 1 | 0.50 / 0.80 | 0.1 | 0 | complete / passed | none |
| 9 | 52.3 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 2.3 / 6.0 / 36.3 | 2 | 0.70 / 0.90 | 0.2 | 0 | complete / passed | none |
| 10 | 47.5 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 3.0 / 5.2 / 31.5 | 3 | 0.40 / 0.70 | 0.1 | 0 | complete / passed | none |

#### Workflow 1, 50 ms press

| Run | Wall s | Exit | Ended | Records | Actions | Press-produced | Today B / P / A / U | O3 B / P / A / U / I | Press ms (min / median / max) | Mid-press checks | A29 capture / intent ms | Diag cost max ms | Port 3001 | Generate / replay | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 48.9 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.3 / 50.1 / 50.5 | 13 | 0.30 / 0.90 | 0.1 | 0 | complete / passed | none |
| 2 | 49.5 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.4 / 50.0 / 50.5 | 13 | 0.60 / 1.00 | 0.1 | 0 | complete / passed | none |
| 3 | 47.8 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.6 / 49.9 / 50.5 | 13 | 0.40 / 0.90 | 0.9 | 0 | complete / passed | none |
| 4 | 48.5 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.4 / 50.0 / 50.5 | 13 | 0.50 / 0.80 | 0.2 | 0 | complete / passed | none |
| 5 | 47.9 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.6 / 50.2 / 50.7 | 13 | 0.70 / 0.90 | 0.1 | 0 | complete / passed | none |
| 6 | 49.7 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.3 / 49.9 / 50.3 | 13 | 0.40 / 0.80 | 0.2 | 0 | complete / passed | none |
| 7 | 53.7 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.4 / 49.9 / 50.5 | 12 | 0.90 / 0.80 | 0.2 | 0 | complete / passed | none |
| 8 | 49.3 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.7 / 49.9 / 55.6 | 13 | 0.90 / 0.90 | 0.6 | 0 | complete / passed | none |
| 9 | 52.8 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 49.5 / 49.9 / 50.8 | 12 | 0.70 / 0.80 | 0.2 | 0 | complete / passed | none |
| 10 | 49.1 | 0 | stopped | 45 | 13 | 13 | 3 / 10 / 0 / 0 | 3 / 10 / 0 / 0 / 0 | 9.3 / 50.0 / 65.6 | 13 | 0.60 / 1.00 | 0.2 | 0 | complete / passed | none |

#### Workflow 2, fast press

| Run | Wall s | Exit | Ended | Records | Actions | Press-produced | Today B / P / A / U | O3 B / P / A / U / I | Press ms (min / median / max) | Mid-press checks | A29 capture / intent ms | Diag cost max ms | Port 3001 | Generate / replay | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 58.1 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.5 / 5.4 / 27.0 | 0 | 1.00 / 0.80 | 0.1 | 0 | incomplete / incomplete | none |
| 2 | 57.8 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.7 / 5.3 / 36.9 | 2 | 0.40 / 0.70 | 0.2 | 0 | incomplete / incomplete | none |
| 3 | 55.3 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.4 / 5 / 20.6 | 0 | 0.50 / 0.80 | 0.1 | 0 | incomplete / incomplete | none |
| 4 | 55.5 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.2 / 6.7 / 29.4 | 2 | 0.60 / 0.90 | 0.2 | 0 | incomplete / incomplete | none |
| 5 | 57.7 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.3 / 5.2 / 25.4 | 0 | 1.00 / 0.80 | 0.2 | 0 | incomplete / incomplete | none |
| 6 | 60.4 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 2.7 / 7.2 / 22.7 | 1 | 0.70 / 1.10 | 0.1 | 0 | incomplete / incomplete | none |
| 7 | 60.4 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.6 / 7.1 / 21.8 | 1 | 0.60 / 0.70 | 0.2 | 0 | incomplete / incomplete | none |
| 8 | 55.5 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.5 / 11.9 / 31.3 | 3 | 1.60 / 0.90 | 0.1 | 0 | incomplete / incomplete | none |
| 9 | 59.3 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.6 / 6.0 / 25.0 | 1 | 0.60 / 0.90 | 0.2 | 0 | incomplete / incomplete | none |
| 10 | 55.5 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 1.2 / 5.3 / 22.9 | 1 | 0.70 / 0.90 | 0.2 | 0 | incomplete / incomplete | none |

#### Workflow 2, 50 ms press

| Run | Wall s | Exit | Ended | Records | Actions | Press-produced | Today B / P / A / U | O3 B / P / A / U / I | Press ms (min / median / max) | Mid-press checks | A29 capture / intent ms | Diag cost max ms | Port 3001 | Generate / replay | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 57.7 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 48.6 / 49.9 / 54.1 | 8 | 0.40 / 0.90 | 0.1 | 0 | incomplete / incomplete | none |
| 2 | 57.4 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.5 / 49.9 / 51.6 | 8 | 0.40 / 0.80 | 0.1 | 0 | incomplete / incomplete | none |
| 3 | 55.6 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.3 / 50.0 / 50.8 | 8 | 0.70 / 0.70 | 0.1 | 0 | incomplete / incomplete | none |
| 4 | 55.9 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.4 / 49.9 / 51.0 | 8 | 0.50 / 1.00 | 0.2 | 0 | incomplete / incomplete | none |
| 5 | 59.7 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.7 / 49.9 / 50.4 | 8 | 0.50 / 0.80 | 0.1 | 0 | incomplete / incomplete | none |
| 6 | 60.3 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.5 / 50.0 / 50.6 | 8 | 0.70 / 0.80 | 0.3 | 0 | incomplete / incomplete | none |
| 7 | 60.5 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.6 / 50.0 / 50.6 | 8 | 0.50 / 0.90 | 0.1 | 0 | incomplete / incomplete | none |
| 8 | 60.4 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.6 / 50.1 / 50.5 | 8 | 0.40 / 0.90 | 0.2 | 0 | incomplete / incomplete | none |
| 9 | 56.3 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.3 / 49.9 / 50.8 | 8 | 0.50 / 0.90 | 0.2 | 0 | incomplete / incomplete | none |
| 10 | 56.0 | 0 | stopped | 43 | 10 | 10 | 2 / 6 / 0 / 2 | 2 / 6 / 0 / 2 / 0 | 49.5 / 49.8 / 51.1 | 8 | 0.40 / 1.00 | 0.1 | 0 | incomplete / incomplete | none |

Columns:
- **Today, O3:** B = `before_action`, P = `at_press_start`, A = `after_action`, U = `unresolved`, I = indeterminate. Counts are of all recorded actions.
- **Press ms:** pointer-down to pointer-up, at the recorder's listeners, over every press in the run, including presses that report no action.
- **Diag cost max:** the longest the added statements took in one handler.

## 7. Per action

#### Workflow 1

| Step | Action | Target | Fast: today → O3 (10 runs) | 50 ms: today → O3 (10 runs) | Evidence made before pointer-down (fast / 50 ms) | A30 entry valid (fast / 50 ms) | Replay (supplementary, fast / 50 ms) |
|---|---|---|---|---|---|---|---|
| 1 | fill | `input` #username | B→B 10 | B→B 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 2 | fill | `input` #password | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 3 | click | `button` Sign In | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 4 | click | `a` Bank Accounts | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 5 | click | `a` Create | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 6 | fill | `input` #bankaccount-bankName-input | B→B 10 | B→B 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 7 | fill | `input` #bankaccount-routingNumber-input | B→B 10 | B→B 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 8 | fill | `input` #bankaccount-accountNumber-input | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 9 | click | `button` Save | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 10 | click | `a` Home | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 11 | click | `a` Mine | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 12 | click | `svg` svg | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 13 | click | `button` Dismiss | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |

#### Workflow 2

| Step | Action | Target | Fast: today → O3 (10 runs) | 50 ms: today → O3 (10 runs) | Evidence made before pointer-down (fast / 50 ms) | A30 entry valid (fast / 50 ms) | Replay (supplementary, fast / 50 ms) |
|---|---|---|---|---|---|---|---|
| 1 | fill | `input` #username | B→B 10 | B→B 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 2 | fill | `input` #password | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 3 | click | `button` Sign In | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 4 | click | `a` New | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | executed, target proven 10 / executed, target proven 10 |
| 5 | fill | `input` #user-list-search-input | U→U 10 | U→U 10 | 0/10 / 0/10 | 0/10 / 0/10 | not generated 10 / not generated 10 |
| 6 | click | `span` P: 887-309-1593 | U→U 10 | U→U 10 | 0/10 / 0/10 | 0/10 / 0/10 | not generated 10 / not generated 10 |
| 7 | fill | `input` #amount | B→B 10 | B→B 10 | 10/10 / 10/10 | 10/10 / 10/10 | not reached 10 / not reached 10 |
| 8 | fill | `input` #transaction-create-description-input | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | not reached 10 / not reached 10 |
| 9 | click | `button` Pay | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | not reached 10 / not reached 10 |
| 10 | click | `a` Return To Transactions | P→P 10 | P→P 10 | 10/10 / 10/10 | 10/10 / 10/10 | not reached 10 / not reached 10 |

Cells:
- "B→B 10" means 10 runs reported `before_action` today and would under O3.
- "Evidence made before pointer-down": runs in which the check that verifies the action was made before the press began, out of all runs (an unresolved action has none).
- "Replay" is supplementary only: whether the generated step ran in the replay with the API stopped, and whether its target was proven to be the recorded element. It is not a coverage measure.

**Every step has the same result in all 10 runs of each condition, and the same in both conditions.**

The 40 unresolved actions:

- **Workflow 2, step 5, the search box's fill** (20 actions).
  - **Today:** no check held at pointer-down, so it is queued, and the queue check fails. The reason is "the target was removed" in 9 runs and "the page changed" in 11; the search list was re-rendering at the time.
  - **O3:** the recorder saw no change between pointer-down and the fill, which is reported in the pointer-down's own task. So O3 queues it as today, with today's result.
- **Workflow 2, step 6, the click on the contact row** (20 actions).
  - **Today:** no check of the row held at pointer-down. It is queued, and fails with "the target was removed": the payment form replaces the list.
  - **O3:** the recorder saw 1 change between pointer-down and the click (the search box's `value` attribute, updated after the press blurred the box), so O3 makes it `unresolved` at the action. The category is unchanged; the reason would be O3's ("the press changed the page, and no check from before it verifies this action", in the proposal's wording).

**Valid at the replay point** is established for all 420 verified actions:
- each verifying check was made before pointer-down;
- the recorder's witness saw no change between that check and pointer-down;
- the independent observer saw no DOM mutation in that interval;
- the style-sheet signatures were equal.

The replay agrees, as a supplementary check only. Every step it reached ran, and its target was proven to be the recorded element. In workflow 2 it stops at step 5 because steps 5 and 6 are not generated, so steps 7 to 10 were not reached in any run.

## 8. Aggregates, and O3's coverage cost

| Measure | Workflow 1, fast press | Workflow 1, 50 ms press | Workflow 2, fast press | Workflow 2, 50 ms press | Workflow 1, both | Workflow 2, both | Both workflows, fast press | Both workflows, 50 ms press | **All 40 recordings** |
|---|---|---|---|---|---|---|---|---|---|
| Recordings | 10 | 10 | 10 | 10 | 20 | 20 | 20 | 20 | 40 |
| Actions recorded | 130 | 130 | 100 | 100 | 260 | 200 | 230 | 230 | 460 |
| Press-produced (denominator) | 130 | 130 | 100 | 100 | 260 | 200 | 230 | 230 | 460 |
| Not press-produced / ambiguous | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| Verified today | 130 (100.0%) | 130 (100.0%) | 80 (80.0%) | 80 (80.0%) | 260 (100.0%) | 160 (80.0%) | 210 (91.3%) | 210 (91.3%) | 420 (91.3%) |
| Unresolved today | 0 (0.0%) | 0 (0.0%) | 20 (20.0%) | 20 (20.0%) | 0 (0.0%) | 40 (20.0%) | 20 (8.7%) | 20 (8.7%) | 40 (8.7%) |
| Verified by evidence from before pointer-down | 130 | 130 | 80 | 80 | 260 | 160 | 210 | 210 | 420 |
| Verified by evidence from after pointer-down | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Today: before_action / at_press_start / after_action / unresolved | 30 / 100 / 0 / 0 | 30 / 100 / 0 / 0 | 20 / 60 / 0 / 20 | 20 / 60 / 0 / 20 | 60 / 200 / 0 / 0 | 40 / 120 / 0 / 40 | 50 / 160 / 0 / 20 | 50 / 160 / 0 / 20 | 100 / 320 / 0 / 40 |
| O3: before_action / at_press_start / after_action / unresolved | 30 / 100 / 0 / 0 | 30 / 100 / 0 / 0 | 20 / 60 / 0 / 20 | 20 / 60 / 0 / 20 | 60 / 200 / 0 / 0 | 40 / 120 / 0 / 40 | 50 / 160 / 0 / 20 | 50 / 160 / 0 / 20 | 100 / 320 / 0 / 40 |
| O3 indeterminate | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Verified today, unresolved under O3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Verified today, still verified under O3 | 130 | 130 | 80 | 80 | 260 | 160 | 210 | 210 | 420 |
| Verified today, valid at the replay point established | 130 | 130 | 80 | 80 | 260 | 160 | 210 | 210 | 420 |
| Coverage today → O3 | 100.0% → 100.0% | 100.0% → 100.0% | 80.0% → 80.0% | 80.0% → 80.0% | 100.0% → 100.0% | 80.0% → 80.0% | 91.3% → 91.3% | 91.3% → 91.3% | 91.3% → 91.3% |
| Difference | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp | +0.0 pp |
| Verified per run, today (min–max) | 13–13 | 13–13 | 8–8 | 8–8 | 13–13 | 8–8 | 8–13 | 8–13 | 8–13 |
| Verified per run, O3 (min–max) | 13–13 | 13–13 | 8–8 | 8–8 | 13–13 | 8–8 | 8–13 | 8–13 | 8–13 |

- **The denominator** is every press-produced action, which is every recorded action: no action was excluded, and none was ambiguous.
- **Run-to-run variation:** none in any count.
  - Workflow 1: 13 of 13 verified in every run (3 `before_action`, 10 `at_press_start`).
  - Workflow 2: 8 of 10 verified in every run (2 `before_action`, 6 `at_press_start`).
  - The only thing that varied between runs is the queue's failure reason at workflow 2's step 5.

### Press durations

| Condition | Presses | Handler pointer-down → pointer-up, ms: min / median / p90 / max | Event timestamps, ms: min / median / p90 / max |
|---|---|---|---|
| Workflow 1, fast press | 130 | 2.3 / 5.5 / 20.0 / 36.3 | 2.8 / 5.4 / 20.8 / 34.3 |
| Workflow 1, 50 ms press | 130 | 9.3 / 50.0 / 50.5 / 65.6 | 8.3 / 50.1 / 50.2 / 65.8 |
| Workflow 2, fast press | 110 | 1.2 / 6.2 / 20.6 / 36.9 | 1.7 / 6.0 / 20.3 / 35.7 |
| Workflow 2, 50 ms press | 110 | 48.6 / 49.9 / 50.5 / 54.1 | 49.7 / 50.1 / 50.2 / 50.4 |

**Fast press.** From 1.2 to 36.9 ms (median 5.5–6.2 ms).
- This is the time the browser took to handle the press before the testkit could send the release.
- It is longest for presses that move focus out of a text field: the blur, the field's `change` and the page's re-render all come first.

**50 ms press.**
- **By the events' own timestamps,** 238 of 240 presses lasted 49–51 ms. The 2 exceptions are presses 5 and 6 of run 10 of workflow 1, at 8.3 and 65.8 ms.
  - In both, the page ran the pointer-down listener within 0.7 ms of the event's timestamp, so the page was not busy.
  - The deviation therefore lies between the testkit's commands and Chrome creating the events, which the testkit's timing cannot see: it times the release from the moment it sent the press. For press 5, the press event was created late, so the release came 8.3 ms after it; for press 6, the release event was created late.
  - The 8.3 ms press is that run's step 5 click. Its result (`at_press_start`, and the same under O3) is that of the other 9 runs.
- **By the listeners' clock,** 232 of 240 lasted 49–51 ms. Of the 6 other outliers, 48.6–55.6 ms, every one has event timestamps 50.1–50.5 ms apart: one of the listeners ran late, not the press.
- **In the pilot, a plain 50 ms sleep after the press call returned gave 58.8–90.9 ms.** The sleep started only after the browser had handled the press. It was replaced before the series (section 11).

### Fast against 50 ms presses

- **Results:** no difference. Every step has the same result today, and under O3, with both presses.
- **Mechanism: the difference is in the checks made while the press is held.**
  - Fast presses: 25 in 20 runs (0–3 per run).
  - 50 ms presses: 208 (8–13 per run).
  - With a 50 ms press, there is time for a check to run after the press's first change (the ripple's, at `mousedown`) and before the release. With a fast press, there is time only when the browser takes long enough to handle the press. Which of the recorder's schedules started each check was not recorded.
  - **In both conditions, none of these checks served an action.**

### Checks made while a press was held

| Condition | Mid-press checks (total) | Per run min–max | On the pressed element | Duration ms: min / median / max | Served an action |
|---|---|---|---|---|---|
| Workflow 1, fast press | 14 | 0–3 | 14 | 1.2 / 2.0 / 4.5 | 0 |
| Workflow 1, 50 ms press | 128 | 12–13 | 118 | 0.9 / 1.6 / 8.9 | 0 |
| Workflow 2, fast press | 11 | 0–3 | 10 | 1.0 / 2.0 / 3.1 | 0 |
| Workflow 2, 50 ms press | 80 | 8–8 | 70 | 0.8 / 1.4 / 7.5 | 0 |

A mid-press check here is a cached check made between a press's pointer-down and its pointer-up. The duration column is that check's task, from its start to its result.

**Who they were for.** Of 233, 212 were of the pressed element and 21 of another element (the one hovered or focused).

**Why none served:**
- **Clicks.** 129 clicks had a mid-press check of their own element. In all 129, the recorder saw a change between pointer-up and the click (`attributes on <span> [class]`, the ripple's class at pointer-up). That change cleared the check, and A30's press-start entry verified the click.
- **Fills.** For all 200 fills, no resolver task ran between the press's pointer-down and the fill. The blur and the `change` happen in the pointer-down's own task.

**What this means for O4.** These checks cost 0.8–8.9 ms each, in the resolver's own task, not in a handler. On this evidence, none of them was ever used, by the press's own actions or by any later action.

## 9. Is the instrumentation passive?

| Run | Wall s | Exit | Ended | Actions | Today, per step | A29 capture / intent ms | Port 3001 | Generate / replay | Left |
|---|---|---|---|---|---|---|---|---|---|
| Control: Workflow 1, fast press, 1 | 49.0 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.40 / 0.80 | 0 | complete / passed | none |
| Control: Workflow 1, fast press, 2 | 51.6 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.50 / 1.10 | 0 | complete / passed | none |
| Control: Workflow 1, fast press, 3 | 47.6 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.70 / 0.90 | 0 | complete / passed | none |
| Control: Workflow 1, 50 ms press, 1 | 47.7 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.50 / 1.00 | 0 | complete / passed | none |
| Control: Workflow 1, 50 ms press, 2 | 53.3 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.40 / 0.80 | 0 | complete / passed | none |
| Control: Workflow 1, 50 ms press, 3 | 48.7 | 0 | stopped | 13 | B P P P P B B P P P P P P | 0.50 / 0.80 | 0 | complete / passed | none |
| Control: Workflow 2, fast press, 1 | 55.4 | 0 | stopped | 10 | B P P P U U B P P P | 0.50 / 0.80 | 0 | incomplete / incomplete | none |
| Control: Workflow 2, fast press, 2 | 59.1 | 0 | stopped | 10 | B P P P U U B P P P | 1.30 / 0.90 | 0 | incomplete / incomplete | none |
| Control: Workflow 2, fast press, 3 | 55.5 | 0 | stopped | 10 | B P P P U U B P P P | 0.40 / 0.80 | 0 | incomplete / incomplete | none |
| Control: Workflow 2, 50 ms press, 1 | 55.6 | 0 | stopped | 10 | B P P P U U B P P P | 0.50 / 1.10 | 0 | incomplete / incomplete | none |
| Control: Workflow 2, 50 ms press, 2 | 60.7 | 0 | stopped | 10 | B P P P U U B P P P | 0.40 / 0.70 | 0 | incomplete / incomplete | none |
| Control: Workflow 2, 50 ms press, 3 | 55.9 | 0 | stopped | 10 | B P P P U U B P P P | 0.60 / 0.90 | 0 | incomplete / incomplete | none |

**The control copy has no diagnostics.** Its `recorder.js` is byte-identical to `30f6772`'s.
- In all 12 control recordings, every step gave the same result as in the 40 measured ones, under both presses.
- Both match the Phase 0 baseline taken at `30f6772` earlier the same day: workflow 1, 13 verified (10 at the press); workflow 2, 8 verified (6 at the press), with steps 5 and 6 unresolved.

**A29 maxima** (the recorder's own figures, per run):

| | Runs | Capturing, ms (median of runs) | Intent, ms |
|---|---|---|---|
| Measured (instrumented) | 40 | 0.30–1.60 (0.5–0.7) | 0.70–1.40 |
| Control | 12 | 0.40–1.30 (0.5) | 0.70–1.10 |
| Phase 0 baseline, same day | 20 | 0.40–0.80 | 0.70–1.10 |

**The diagnostics' own time in the handlers:**
- In `begin`, over 460 actions: median 0.0 ms, 99th percentile 0.2 ms, maximum 1.1 ms. Above 0.25 ms: 3 actions, at 1.1, 0.6 and 0.3 ms.
- In `pointerdown`, over 480 presses: median 0.0 ms, 99th percentile 0.2 ms, maximum 0.9 ms (1 press).

The 1.1 ms in workflow 1's fast run 3 explains most of that run's 1.60 ms capturing maximum. The other high maxima had at most 0.1 ms of diagnostic time:
- workflow 2's fast run 8, 1.60 ms;
- workflow 1's fast run 7, 1.30 ms;
- a control run, 1.30 ms.

No handler reached A29's 2 ms.

**The instrumentation agrees with itself:**
- For all 460 actions, what the diagnostics saw serve the action matches the resolution in the session file.
- The recorder's `held` flag agrees with the order of the records in every case.
- The recorder was watching the page at all 480 pointer-downs, so its change count, which the O3 rule needs, is complete.
- No inconsistency was found.

**Conclusion:**
- The results are the recorder's own, not an artifact of the instrumentation.
- The instrumentation's timing effect is measured: up to 1.1 ms in one handler, at most 0.2 ms in 99% of them. It had no effect on any result that could be observed.

## 10. Ambiguous and indeterminate classifications

- **Ambiguous press-produced actions:** 0.
- **Actions not produced by a press:** 0. The workflows have no keyboard, scripted or retargeted clicks.
- **Indeterminate O3 results:** 0. Rule 6 of section 5, the only place an indeterminate result can arise, never applied, because no action is verified by a check made after pointer-down.
- **The drift edge case** (rule 2): 0.
- **Presses that report no action** are not classified, because there is nothing to classify. They are counted in the press durations: 2 per run in workflow 1 and 4 per run in workflow 2 (presses into a field when no text field had focus, and a second press into the focused search box).

## 11. Anomalies, failed runs and the pilot

**No failed runs.** All 52 runs exited 0 and passed their own assertions. None was repeated or left out.

**Two held presses were not 50 ms** (8.3 and 65.8 ms, by event timestamps), in run 10 of workflow 1, 50 ms condition (section 8). They are kept in every figure.

**The diagnostics took 1.1 ms in one handler** (section 9).

**The project owner's Chrome exited during run 10 of workflow 2, fast press,** between about 16:03:30 and 16:04:26.
- It had 16 processes before that run and none after.
- The Windows Application log has no crash event for it.
- Nothing in the driver ends a process. The tests end only processes they started (their kill-on-close job, and their own child handles).
- That Chrome was started at 14:32, before any of this work, from outside the tests. During the series its process count moved between 16 and 24 as tabs opened and closed.
- **The cause is not established.** The project owner closing it is the plausible explanation, but it is not proven.
- The run itself ended normally, and its results equal those of the other runs.

**Pilot:** 5 recordings before the series, not counted among the 40: one of each condition, and workflow 1 at 50 ms twice.
- In the first 50 ms pilot, the testkit slept 50 ms after the press call returned. In the page, that gave 58.8–90.9 ms, because the sleep began only after the browser had handled the press.
- The hold was changed to time the release from the moment the press was sent, with a spin instead of a timer. The second pilot gave 49.6–50.6 ms.
- All 5 pilots gave the same per-step results as the series.

**A tooling slip, of no consequence:** the driver's first watcher failed on a shell option. The series itself was unaffected; its log was checked in full afterwards.

## 12. Cleanup and process containment

- **Before and after every one of the 57 runs** (pilot and series), the leftover check found nothing test-owned: no test Chrome, no Chrome outside the owner's process tree, no test Node, and no listener on ports 3000 or 3001. The 10 s repeat was never needed.
- **The check sees test processes.** The positive control in section 3 confirms it.
- **Isolation:** port 3001 received 0 connections in all 40 replays.
- **The project owner's processes:**
  - Chrome was never matched or stopped by the driver. Its exit during the 51st run is reported in section 11.
  - Their 2 Node processes were never matched.
- **After the series and the report:**
  - The scratch copies, their build directories and the per-run data were deleted. The two links into the repository's git-ignored installs were removed first, as links, so `reference/rwa` and `spikes/replay/node_modules` were not touched.
  - The test runs' own temporary directories from these runs (`%TEMP%\tf-tests\replay-rwa*` from 15:00 onwards) were deleted.
  - A final check found nothing test-owned running.
- **What the cleanup found and did, at 16:15:**
  - The scratch area held exactly the 4 links created for the copies, and no other link. All 4 were removed as links, after checking that each was a junction.
  - Afterwards, `reference/rwa` was still at `0729f68` with its build and its 960 `node_modules` entries, and `spikes/replay/node_modules` was intact.
  - 1.6 GB of scratch data was then deleted: the copies, their builds, and the per-run data.
  - 114 test directories were deleted (57 runs, 2 each). The 5,829 older ones were left as they were.
  - The final check counted:
    - 0 test-owned processes;
    - 0 listeners on ports 3000 and 3001;
    - 15 Chrome processes, none matching the test pattern: the owner's Chrome was running again;
    - the owner's 2 Node processes.
- **The figures in this report can no longer be re-derived from the raw data,** which was deleted with the scratch area. The per-action data is in appendices A and C, and the exact instrumentation is in appendix B, so the measurement can be repeated.

## 13. What the results mean for O3

**The results support O3 on cost.**
- Across 460 press-produced actions, under fast and 50 ms presses, O3 downgrades none. It costs 0.0 percentage points of coverage on both reference workflows.
- **This settles the proposal's open hypothesis under risk 1 for these workflows.** The re-checks after a change before pointer-down do finish before pointer-down: every verifying check was made before it, and both witnesses saw no change between the check and pointer-down.

**They leave O3's benefit, and its cost elsewhere, undecided.**
- **These workflows never exercise the defect.** No action is verified today by a check made after pointer-down, so O3 has nothing to correct here, and nothing to cost.
- **Two properties of this application protect it:**
  - fills are reported in the pointer-down's own task;
  - the buttons' ripple changes the page at pointer-up, just before the click. It did so for 240 of the 260 clicks; the other 20 are workflow 2's step 6, unresolved for other reasons.
- **The proposal's hypothesis that the mid-press path is likely the usual case in recordings by people** is weakened for applications like this one: mid-press checks happen in most 50 ms presses (208 in 240), but none serves. It is untested for applications whose presses change the page without a further change at pointer-up. That is where O3 changes results, and so far only the synthetic probes (the proposal's E5–E7) show such cases.

**Nothing here weakens O3.** No measured case would have been verified today on correct evidence and lost under O3.

## 14. Recommendation for the next decision

1. **The next decision is the project owner's:** whether to approve O3's wording (proposal section 6) and Phase B.
   - Phase A was to decide whether O3's cost is acceptable. Its measured cost on the reference workflows is zero.
   - That is necessary for approval, not sufficient: these workflows cannot show O3's effect.
2. **If Phase B is approved:**
   - Its evidence of O3's effect has to come from the synthetic cases V2–V6 of section 8 of the proposal.
   - V9, the reference workflows, can only show no change. This report sets V9's expectation: the same per-step results as today, with step 6 of workflow 2 `unresolved` for O3's reason instead of the queue's.
3. **Optional, before approval.** If the owner wants O3's cost measured where it would bite, that needs an application or workflow whose presses change the page without changing it again at pointer-up. Neither reference workflow has one. This is a gap in the evidence, not a reason to change the rule.
4. **O4, which is decided after Phase A, now has a measured figure.**
   - 233 mid-press checks in 40 recordings, 0.8–8.9 ms each, in the resolver's task. None was ever used.
   - O4 would lose nothing on this evidence and save that work. It remains the owner's decision, together with O3.
5. **Open question 1** (which clicks count as press-produced) is not informed by this measurement. The workflows contain only A30's minimal case: no drags, no double clicks, no other pointers.

None of this was implemented.

## 15. Summary

**Established:**
- In both reference workflows, under fast and 50 ms presses, every verified action (420 of 460) is verified by a check made before pointer-down.
  - The press-start entry (A30) covers 320 of them, and a still-valid check ahead the other 100.
  - None depends on a check made after pointer-down.
- O3, applied as written, would leave all 460 results in the same category:
  - 0 downgrades;
  - 0 indeterminate;
  - 0.0 percentage points of coverage lost;
  - one step's reason changed (workflow 2, step 6, 20 actions, still `unresolved`).
- Mid-press checks run, 233 in all, but never serve: the ripple's change at pointer-up voids them before every click that had one, and fills are reported before any can run.
- The instrumentation's results match a control copy without it. Its timing effect is bounded (up to 1.1 ms in one handler), and had no effect on any result.

**Uncertain:**
- O3's cost on applications whose presses change the page without a further change at pointer-up. These workflows have none.
- Presses longer than 50 ms, and presses that are not A30's minimal case.
- Why the project owner's Chrome exited during the 51st run.
- 2 of 240 held presses were not person-length.
- One machine, debug builds.

**Recommended next decision:** the project owner decides whether to approve O3's wording and Phase B, on the basis that its measured cost here is zero but its benefit is shown only by the synthetic cases. Optionally, the owner can first ask for a workflow that exercises the mid-press path, if O3's cost where it would bite should be measured before deciding.

## Appendix A. Every action of every recording

Each cell is `step:today→O3[evidence made before pointer-down: y, n, or - for none](press duration in ms)`. The press duration is that of the press that produced the action.

| Run | Per step: today→O3 [evidence before pointer-down: y/n/-] (press ms) |
|---|---|
| Workflow 1, fast press, 1 | 1:B→B[y](30.3) 2:P→P[y](19.9) 3:P→P[y](19.9) 4:P→P[y](4.8) 5:P→P[y](4.1) 6:B→B[y](10.3) 7:B→B[y](14.3) 8:P→P[y](13.3) 9:P→P[y](13.3) 10:P→P[y](4.4) 11:P→P[y](11.4) 12:P→P[y](4.6) 13:P→P[y](4.8) |
| Workflow 1, fast press, 2 | 1:B→B[y](19.3) 2:P→P[y](16.3) 3:P→P[y](16.3) 4:P→P[y](4.3) 5:P→P[y](4.7) 6:B→B[y](12.8) 7:B→B[y](12.9) 8:P→P[y](11.5) 9:P→P[y](11.5) 10:P→P[y](3.3) 11:P→P[y](3.8) 12:P→P[y](4.4) 13:P→P[y](3.3) |
| Workflow 1, fast press, 3 | 1:B→B[y](24.9) 2:P→P[y](23.9) 3:P→P[y](23.9) 4:P→P[y](5.3) 5:P→P[y](9.7) 6:B→B[y](12.8) 7:B→B[y](12.7) 8:P→P[y](11.9) 9:P→P[y](11.9) 10:P→P[y](12.1) 11:P→P[y](4.8) 12:P→P[y](5.0) 13:P→P[y](3.2) |
| Workflow 1, fast press, 4 | 1:B→B[y](27.6) 2:P→P[y](18.3) 3:P→P[y](18.3) 4:P→P[y](11.3) 5:P→P[y](4.4) 6:B→B[y](14.4) 7:B→B[y](11.0) 8:P→P[y](11.0) 9:P→P[y](11.0) 10:P→P[y](3.2) 11:P→P[y](4.8) 12:P→P[y](4.3) 13:P→P[y](3.8) |
| Workflow 1, fast press, 5 | 1:B→B[y](20.5) 2:P→P[y](15.3) 3:P→P[y](15.3) 4:P→P[y](6.2) 5:P→P[y](5.7) 6:B→B[y](15.4) 7:B→B[y](12.4) 8:P→P[y](12.6) 9:P→P[y](12.6) 10:P→P[y](7.7) 11:P→P[y](4.9) 12:P→P[y](3.8) 13:P→P[y](3.6) |
| Workflow 1, fast press, 6 | 1:B→B[y](21.5) 2:P→P[y](16.9) 3:P→P[y](16.9) 4:P→P[y](5.1) 5:P→P[y](4.5) 6:B→B[y](12.2) 7:B→B[y](11.8) 8:P→P[y](15.1) 9:P→P[y](15.1) 10:P→P[y](4.4) 11:P→P[y](4.3) 12:P→P[y](3.8) 13:P→P[y](3.6) |
| Workflow 1, fast press, 7 | 1:B→B[y](20.8) 2:P→P[y](20.0) 3:P→P[y](20.0) 4:P→P[y](3.9) 5:P→P[y](5.8) 6:B→B[y](8.5) 7:B→B[y](8.7) 8:P→P[y](14.7) 9:P→P[y](14.7) 10:P→P[y](4.2) 11:P→P[y](5.3) 12:P→P[y](5.7) 13:P→P[y](5.6) |
| Workflow 1, fast press, 8 | 1:B→B[y](34.5) 2:P→P[y](19.7) 3:P→P[y](19.7) 4:P→P[y](5.4) 5:P→P[y](4.2) 6:B→B[y](13.4) 7:B→B[y](12.4) 8:P→P[y](13.9) 9:P→P[y](13.9) 10:P→P[y](4.2) 11:P→P[y](4.4) 12:P→P[y](4.3) 13:P→P[y](4.3) |
| Workflow 1, fast press, 9 | 1:B→B[y](36.3) 2:P→P[y](25.6) 3:P→P[y](25.6) 4:P→P[y](6.0) 5:P→P[y](5.4) 6:B→B[y](28.7) 7:B→B[y](13.8) 8:P→P[y](16.3) 9:P→P[y](16.3) 10:P→P[y](4.0) 11:P→P[y](5.1) 12:P→P[y](4.5) 13:P→P[y](4.7) |
| Workflow 1, fast press, 10 | 1:B→B[y](31.5) 2:P→P[y](18.6) 3:P→P[y](18.6) 4:P→P[y](4.9) 5:P→P[y](4.8) 6:B→B[y](24.2) 7:B→B[y](11.6) 8:P→P[y](13.0) 9:P→P[y](13.0) 10:P→P[y](3.6) 11:P→P[y](12.1) 12:P→P[y](5.1) 13:P→P[y](3.4) |
| Workflow 1, 50 ms press, 1 | 1:B→B[y](50.1) 2:P→P[y](50.1) 3:P→P[y](50.1) 4:P→P[y](50.3) 5:P→P[y](49.3) 6:B→B[y](49.7) 7:B→B[y](50.1) 8:P→P[y](50.2) 9:P→P[y](50.2) 10:P→P[y](49.9) 11:P→P[y](49.6) 12:P→P[y](50.1) 13:P→P[y](50.5) |
| Workflow 1, 50 ms press, 2 | 1:B→B[y](50.3) 2:P→P[y](50.0) 3:P→P[y](50.0) 4:P→P[y](50.5) 5:P→P[y](49.4) 6:B→B[y](49.8) 7:B→B[y](49.8) 8:P→P[y](49.6) 9:P→P[y](49.6) 10:P→P[y](50.1) 11:P→P[y](50.3) 12:P→P[y](50.4) 13:P→P[y](50.0) |
| Workflow 1, 50 ms press, 3 | 1:B→B[y](49.8) 2:P→P[y](50.5) 3:P→P[y](50.5) 4:P→P[y](50.3) 5:P→P[y](49.8) 6:B→B[y](49.8) 7:B→B[y](49.8) 8:P→P[y](49.9) 9:P→P[y](49.9) 10:P→P[y](50.2) 11:P→P[y](50.3) 12:P→P[y](50.2) 13:P→P[y](49.6) |
| Workflow 1, 50 ms press, 4 | 1:B→B[y](50.5) 2:P→P[y](50.0) 3:P→P[y](50.0) 4:P→P[y](50.2) 5:P→P[y](50.0) 6:B→B[y](49.4) 7:B→B[y](49.4) 8:P→P[y](50.2) 9:P→P[y](50.2) 10:P→P[y](50.2) 11:P→P[y](50.3) 12:P→P[y](50.0) 13:P→P[y](50.4) |
| Workflow 1, 50 ms press, 5 | 1:B→B[y](50.2) 2:P→P[y](50.3) 3:P→P[y](50.3) 4:P→P[y](50.7) 5:P→P[y](49.7) 6:B→B[y](49.8) 7:B→B[y](49.6) 8:P→P[y](50.1) 9:P→P[y](50.1) 10:P→P[y](50.6) 11:P→P[y](50.2) 12:P→P[y](50.3) 13:P→P[y](50.2) |
| Workflow 1, 50 ms press, 6 | 1:B→B[y](49.9) 2:P→P[y](49.3) 3:P→P[y](49.3) 4:P→P[y](50.2) 5:P→P[y](49.7) 6:B→B[y](49.4) 7:B→B[y](49.9) 8:P→P[y](49.7) 9:P→P[y](49.7) 10:P→P[y](50.3) 11:P→P[y](50.2) 12:P→P[y](49.9) 13:P→P[y](50.2) |
| Workflow 1, 50 ms press, 7 | 1:B→B[y](50.5) 2:P→P[y](50.0) 3:P→P[y](50.0) 4:P→P[y](50.5) 5:P→P[y](49.8) 6:B→B[y](49.5) 7:B→B[y](49.6) 8:P→P[y](49.8) 9:P→P[y](49.8) 10:P→P[y](50.4) 11:P→P[y](50.0) 12:P→P[y](49.4) 13:P→P[y](50.0) |
| Workflow 1, 50 ms press, 8 | 1:B→B[y](55.6) 2:P→P[y](49.8) 3:P→P[y](49.8) 4:P→P[y](50.5) 5:P→P[y](50.4) 6:B→B[y](49.8) 7:B→B[y](49.7) 8:P→P[y](50.1) 9:P→P[y](50.1) 10:P→P[y](50.3) 11:P→P[y](50.0) 12:P→P[y](49.7) 13:P→P[y](49.9) |
| Workflow 1, 50 ms press, 9 | 1:B→B[y](50.8) 2:P→P[y](50.3) 3:P→P[y](50.3) 4:P→P[y](50.5) 5:P→P[y](49.9) 6:B→B[y](49.9) 7:B→B[y](49.6) 8:P→P[y](49.9) 9:P→P[y](49.9) 10:P→P[y](50.5) 11:P→P[y](49.5) 12:P→P[y](50.2) 13:P→P[y](50.1) |
| Workflow 1, 50 ms press, 10 | 1:B→B[y](49.9) 2:P→P[y](50.1) 3:P→P[y](50.1) 4:P→P[y](50.0) 5:P→P[y](9.3) 6:B→B[y](49.9) 7:B→B[y](49.4) 8:P→P[y](50.3) 9:P→P[y](50.3) 10:P→P[y](50.2) 11:P→P[y](50.0) 12:P→P[y](49.9) 13:P→P[y](50.2) |
| Workflow 2, fast press, 1 | 1:B→B[y](27.0) 2:P→P[y](14.7) 3:P→P[y](14.7) 4:P→P[y](4.6) 5:U→U[-](5.8) 6:U→U[-](5.8) 7:B→B[y](15.0) 8:P→P[y](13.9) 9:P→P[y](13.9) 10:P→P[y](3.7) |
| Workflow 2, fast press, 2 | 1:B→B[y](36.9) 2:P→P[y](17.5) 3:P→P[y](17.5) 4:P→P[y](4.3) 5:U→U[-](5.3) 6:U→U[-](5.3) 7:B→B[y](15.9) 8:P→P[y](9.4) 9:P→P[y](9.4) 10:P→P[y](5.6) |
| Workflow 2, fast press, 3 | 1:B→B[y](20.6) 2:P→P[y](18.5) 3:P→P[y](18.5) 4:P→P[y](4.3) 5:U→U[-](5.0) 6:U→U[-](5.0) 7:B→B[y](14.4) 8:P→P[y](18.9) 9:P→P[y](18.9) 10:P→P[y](4.3) |
| Workflow 2, fast press, 4 | 1:B→B[y](29.4) 2:P→P[y](19.8) 3:P→P[y](19.8) 4:P→P[y](12.2) 5:U→U[-](4.1) 6:U→U[-](4.1) 7:B→B[y](13.2) 8:P→P[y](11.5) 9:P→P[y](11.5) 10:P→P[y](4.7) |
| Workflow 2, fast press, 5 | 1:B→B[y](25.4) 2:P→P[y](21.0) 3:P→P[y](21.0) 4:P→P[y](4.5) 5:U→U[-](6.0) 6:U→U[-](6.0) 7:B→B[y](14.0) 8:P→P[y](10.1) 9:P→P[y](10.1) 10:P→P[y](4.3) |
| Workflow 2, fast press, 6 | 1:B→B[y](22.7) 2:P→P[y](22.1) 3:P→P[y](22.1) 4:P→P[y](4.5) 5:U→U[-](7.2) 6:U→U[-](7.2) 7:B→B[y](16.6) 8:P→P[y](17.4) 9:P→P[y](17.4) 10:P→P[y](4.8) |
| Workflow 2, fast press, 7 | 1:B→B[y](21.8) 2:P→P[y](20.5) 3:P→P[y](20.5) 4:P→P[y](7.3) 5:U→U[-](7.1) 6:U→U[-](7.1) 7:B→B[y](17.3) 8:P→P[y](15.7) 9:P→P[y](15.7) 10:P→P[y](6.9) |
| Workflow 2, fast press, 8 | 1:B→B[y](31.3) 2:P→P[y](16.2) 3:P→P[y](16.2) 4:P→P[y](12.1) 5:U→U[-](12.5) 6:U→U[-](12.5) 7:B→B[y](14.5) 8:P→P[y](11.9) 9:P→P[y](11.9) 10:P→P[y](4.6) |
| Workflow 2, fast press, 9 | 1:B→B[y](25.0) 2:P→P[y](20.0) 3:P→P[y](20.0) 4:P→P[y](4.0) 5:U→U[-](4.6) 6:U→U[-](4.6) 7:B→B[y](13.4) 8:P→P[y](11.8) 9:P→P[y](11.8) 10:P→P[y](8.2) |
| Workflow 2, fast press, 10 | 1:B→B[y](22.9) 2:P→P[y](15.5) 3:P→P[y](15.5) 4:P→P[y](4.9) 5:U→U[-](5.2) 6:U→U[-](5.2) 7:B→B[y](15.3) 8:P→P[y](14.4) 9:P→P[y](14.4) 10:P→P[y](7.2) |
| Workflow 2, 50 ms press, 1 | 1:B→B[y](54.1) 2:P→P[y](49.4) 3:P→P[y](49.4) 4:P→P[y](48.6) 5:U→U[-](49.7) 6:U→U[-](49.7) 7:B→B[y](49.9) 8:P→P[y](51.0) 9:P→P[y](51.0) 10:P→P[y](52.0) |
| Workflow 2, 50 ms press, 2 | 1:B→B[y](49.8) 2:P→P[y](51.6) 3:P→P[y](51.6) 4:P→P[y](49.9) 5:U→U[-](49.7) 6:U→U[-](49.7) 7:B→B[y](49.9) 8:P→P[y](49.5) 9:P→P[y](49.5) 10:P→P[y](49.9) |
| Workflow 2, 50 ms press, 3 | 1:B→B[y](50.8) 2:P→P[y](50.1) 3:P→P[y](50.1) 4:P→P[y](50.1) 5:U→U[-](49.3) 6:U→U[-](49.3) 7:B→B[y](49.8) 8:P→P[y](50.4) 9:P→P[y](50.4) 10:P→P[y](50.0) |
| Workflow 2, 50 ms press, 4 | 1:B→B[y](51.0) 2:P→P[y](50.3) 3:P→P[y](50.3) 4:P→P[y](50.2) 5:U→U[-](49.4) 6:U→U[-](49.4) 7:B→B[y](50.0) 8:P→P[y](49.9) 9:P→P[y](49.9) 10:P→P[y](49.6) |
| Workflow 2, 50 ms press, 5 | 1:B→B[y](49.7) 2:P→P[y](50.4) 3:P→P[y](50.4) 4:P→P[y](49.9) 5:U→U[-](50.0) 6:U→U[-](50.0) 7:B→B[y](49.9) 8:P→P[y](49.9) 9:P→P[y](49.9) 10:P→P[y](50.0) |
| Workflow 2, 50 ms press, 6 | 1:B→B[y](50.0) 2:P→P[y](50.6) 3:P→P[y](50.6) 4:P→P[y](50.2) 5:U→U[-](49.5) 6:U→U[-](49.5) 7:B→B[y](50.0) 8:P→P[y](50.3) 9:P→P[y](50.3) 10:P→P[y](50.4) |
| Workflow 2, 50 ms press, 7 | 1:B→B[y](50.6) 2:P→P[y](50.0) 3:P→P[y](50.0) 4:P→P[y](50.3) 5:U→U[-](49.6) 6:U→U[-](49.6) 7:B→B[y](50.0) 8:P→P[y](50.0) 9:P→P[y](50.0) 10:P→P[y](50.0) |
| Workflow 2, 50 ms press, 8 | 1:B→B[y](50.2) 2:P→P[y](50.5) 3:P→P[y](50.5) 4:P→P[y](50.4) 5:U→U[-](49.6) 6:U→U[-](49.6) 7:B→B[y](50.1) 8:P→P[y](50.2) 9:P→P[y](50.2) 10:P→P[y](50.1) |
| Workflow 2, 50 ms press, 9 | 1:B→B[y](50.8) 2:P→P[y](49.8) 3:P→P[y](49.8) 4:P→P[y](50.0) 5:U→U[-](49.7) 6:U→U[-](49.7) 7:B→B[y](49.8) 8:P→P[y](49.4) 9:P→P[y](49.4) 10:P→P[y](49.9) |
| Workflow 2, 50 ms press, 10 | 1:B→B[y](50.0) 2:P→P[y](50.4) 3:P→P[y](50.4) 4:P→P[y](50.7) 5:U→U[-](49.6) 6:U→U[-](49.6) 7:B→B[y](49.7) 8:P→P[y](49.7) 9:P→P[y](49.7) 10:P→P[y](51.1) |

## Appendix C. Every press, in order

Pointer-down to pointer-up at the recorder's listeners, in ms; in brackets, the events' own timestamps where they differ by more than 1 ms. Presses that report no action are included.

| Run | Every press in order, pointer-down to pointer-up at the listeners, ms (event timestamps where they differ by more than 1 ms) |
|---|---|
| Workflow 1, fast press, 1 | 2.4 · 30.3 (26.0) · 19.9 · 4.8 · 4.1 · 4.0 · 10.3 · 14.3 · 13.3 · 4.4 · 11.4 · 4.6 · 4.8 |
| Workflow 1, fast press, 2 | 3.1 · 19.3 · 16.3 · 4.3 · 4.7 · 6.0 · 12.8 · 12.9 · 11.5 · 3.3 · 3.8 · 4.4 · 3.3 |
| Workflow 1, fast press, 3 | 4.4 · 24.9 · 23.9 · 5.3 · 9.7 · 4.3 · 12.8 · 12.7 · 11.9 · 12.1 · 4.8 · 5.0 · 3.2 |
| Workflow 1, fast press, 4 | 2.7 · 27.6 (25.3) · 18.3 · 11.3 · 4.4 · 4.9 · 14.4 · 11.0 · 11.0 · 3.2 · 4.8 · 4.3 · 3.8 |
| Workflow 1, fast press, 5 | 5.0 · 20.5 · 15.3 · 6.2 · 5.7 · 5.3 · 15.4 (13.8) · 12.4 · 12.6 · 7.7 · 4.9 · 3.8 · 3.6 |
| Workflow 1, fast press, 6 | 2.8 · 21.5 · 16.9 · 5.1 · 4.5 · 5.1 · 12.2 · 11.8 · 15.1 · 4.4 · 4.3 · 3.8 · 3.6 |
| Workflow 1, fast press, 7 | 2.9 · 20.8 · 20.0 (25.2) · 3.9 · 5.8 · 4.2 · 8.5 · 8.7 · 14.7 · 4.2 · 5.3 · 5.7 (4.6) · 5.6 |
| Workflow 1, fast press, 8 | 2.8 · 34.5 (33.2) · 19.7 · 5.4 · 4.2 · 5.5 · 13.4 · 12.4 · 13.9 · 4.2 · 4.4 · 4.3 · 4.3 |
| Workflow 1, fast press, 9 | 2.3 · 36.3 (34.3) · 25.6 · 6.0 · 5.4 · 7.7 · 28.7 · 13.8 · 16.3 · 4.0 · 5.1 · 4.5 · 4.7 |
| Workflow 1, fast press, 10 | 3.0 · 31.5 · 18.6 · 4.9 · 4.8 · 5.2 · 24.2 · 11.6 · 13.0 · 3.6 · 12.1 · 5.1 · 3.4 |
| Workflow 1, 50 ms press, 1 | 49.6 · 50.1 · 50.1 · 50.3 · 49.3 · 50.0 · 49.7 · 50.1 · 50.2 · 49.9 · 49.6 · 50.1 · 50.5 |
| Workflow 1, 50 ms press, 2 | 49.9 · 50.3 · 50.0 · 50.5 · 49.4 · 49.9 · 49.8 · 49.8 · 49.6 · 50.1 · 50.3 · 50.4 · 50.0 |
| Workflow 1, 50 ms press, 3 | 49.7 · 49.8 · 50.5 · 50.3 · 49.8 · 50.0 · 49.8 · 49.8 · 49.9 · 50.2 · 50.3 · 50.2 · 49.6 |
| Workflow 1, 50 ms press, 4 | 49.6 · 50.5 · 50.0 · 50.2 · 50.0 · 49.9 · 49.4 · 49.4 · 50.2 · 50.2 · 50.3 · 50.0 · 50.4 |
| Workflow 1, 50 ms press, 5 | 49.6 · 50.2 · 50.3 · 50.7 · 49.7 · 49.8 · 49.8 · 49.6 · 50.1 · 50.6 · 50.2 · 50.3 · 50.2 |
| Workflow 1, 50 ms press, 6 | 49.9 · 49.9 · 49.3 · 50.2 · 49.7 · 49.7 · 49.4 · 49.9 · 49.7 · 50.3 · 50.2 · 49.9 · 50.2 |
| Workflow 1, 50 ms press, 7 | 49.8 · 50.5 · 50.0 · 50.5 · 49.8 · 49.9 · 49.5 · 49.6 · 49.8 · 50.4 · 50.0 · 49.4 · 50.0 |
| Workflow 1, 50 ms press, 8 | 49.7 · 55.6 (50.5) · 49.8 · 50.5 · 50.4 · 49.8 · 49.8 · 49.7 · 50.1 · 50.3 · 50.0 · 49.7 · 49.9 |
| Workflow 1, 50 ms press, 9 | 49.7 · 50.8 · 50.3 · 50.5 · 49.9 · 49.9 · 49.9 · 49.6 · 49.9 · 50.5 · 49.5 · 50.2 · 50.1 |
| Workflow 1, 50 ms press, 10 | 49.6 · 49.9 · 50.1 · 50.0 · 9.3 · 65.6 · 49.9 · 49.4 · 50.3 · 50.2 · 50.0 · 49.9 · 50.2 |
| Workflow 2, fast press, 1 | 2.7 · 27.0 · 14.7 · 4.6 · 5.4 · 1.5 · 5.8 · 1.9 · 15.0 · 13.9 (12.3) · 3.7 |
| Workflow 2, fast press, 2 | 2.9 · 36.9 (35.7) · 17.5 · 4.3 · 4.8 · 1.7 · 5.3 · 1.7 · 15.9 · 9.4 · 5.6 |
| Workflow 2, fast press, 3 | 2.8 · 20.6 · 18.5 · 4.3 · 7.6 · 1.4 · 5.0 · 4.7 · 14.4 · 18.9 · 4.3 |
| Workflow 2, fast press, 4 | 3.2 · 29.4 (27.5) · 19.8 · 12.2 · 6.7 · 1.7 · 4.1 · 1.2 · 13.2 · 11.5 · 4.7 |
| Workflow 2, fast press, 5 | 3.3 · 25.4 · 21.0 · 4.5 · 5.2 · 1.9 · 6.0 · 1.3 · 14.0 · 10.1 · 4.3 |
| Workflow 2, fast press, 6 | 2.9 · 22.7 (20.9) · 22.1 · 4.5 · 6.0 · 13.8 · 7.2 · 2.7 · 16.6 · 17.4 · 4.8 |
| Workflow 2, fast press, 7 | 2.8 · 21.8 · 20.5 · 7.3 · 6.3 · 3.0 · 7.1 · 1.6 (2.8) · 17.3 · 15.7 · 6.9 (5.8) |
| Workflow 2, fast press, 8 | 11.6 · 31.3 · 16.2 · 12.1 · 6.3 · 1.8 · 12.5 · 1.5 · 14.5 · 11.9 · 4.6 |
| Workflow 2, fast press, 9 | 3.0 · 25.0 · 20.0 · 4.0 · 6.0 · 2.6 · 4.6 · 1.6 · 13.4 · 11.8 · 8.2 |
| Workflow 2, fast press, 10 | 3.2 · 22.9 (20.3) · 15.5 · 4.9 · 5.3 · 1.4 · 5.2 · 1.2 · 15.3 · 14.4 · 7.2 |
| Workflow 2, 50 ms press, 1 | 50.0 · 54.1 (50.1) · 49.4 · 48.6 (50.1) · 49.7 · 49.7 · 49.7 · 50.0 · 49.9 · 51.0 · 52.0 (50.1) |
| Workflow 2, 50 ms press, 2 | 49.6 · 49.8 · 51.6 (50.3) · 49.9 · 50.0 · 49.8 · 49.7 · 49.9 · 49.9 · 49.5 · 49.9 |
| Workflow 2, 50 ms press, 3 | 49.6 · 50.8 · 50.1 · 50.1 · 49.7 · 50.3 · 49.3 · 50.0 · 49.8 · 50.4 · 50.0 |
| Workflow 2, 50 ms press, 4 | 49.4 · 51.0 · 50.3 · 50.2 · 49.8 · 49.4 · 49.4 · 50.0 · 50.0 · 49.9 · 49.6 |
| Workflow 2, 50 ms press, 5 | 49.8 · 49.7 · 50.4 · 49.9 · 49.8 · 49.8 · 50.0 · 49.8 · 49.9 · 49.9 · 50.0 |
| Workflow 2, 50 ms press, 6 | 50.0 · 50.0 · 50.6 · 50.2 · 49.5 · 49.6 · 49.5 · 49.9 · 50.0 · 50.3 · 50.4 |
| Workflow 2, 50 ms press, 7 | 50.3 · 50.6 · 50.0 · 50.3 · 49.8 · 50.0 · 49.6 · 50.2 · 50.0 · 50.0 · 50.0 |
| Workflow 2, 50 ms press, 8 | 49.6 · 50.2 · 50.5 · 50.4 · 49.6 · 50.1 · 49.6 · 49.9 · 50.1 · 50.2 · 50.1 |
| Workflow 2, 50 ms press, 9 | 49.3 · 50.8 · 49.8 · 50.0 · 49.9 · 50.0 · 49.7 · 50.0 · 49.8 · 49.4 · 49.9 |
| Workflow 2, 50 ms press, 10 | 49.9 · 50.0 · 50.4 · 50.7 · 49.8 · 49.7 · 49.6 · 49.5 · 49.7 · 49.7 · 51.1 (50.1) |

## Appendix B. The instrumentation, as a diff against `30f6772`

These changes were made only in the scratch copy, never in the repository.

```diff
diff --git a/crates/tf-capture/src/recorder.js b/crates/tf-capture/src/recorder.js
index c12ecaa..9d96533 100644
--- a/crates/tf-capture/src/recorder.js
+++ b/crates/tf-capture/src/recorder.js
@@ -8,0 +9,8 @@
+  // PHASE-A DIAG (measurement copy only)
+  const D = globalThis.__tfDiag = { origin: performance.timeOrigin, href: location.href, ev: [], changes: 0 };
+  const dn = () => performance.now();
+  const dids = new WeakMap(); let dnid = 0;
+  const did = el => { if (!el) return 0; let i = dids.get(el); if (!i) { i = ++dnid; dids.set(el, i); } return i; };
+  const dobs = new MutationObserver(r => D.ev.push(['mut', dn(), r.length]));
+  const dflush = () => { const r = dobs.takeRecords(); if (r.length) D.ev.push(['mut', dn(), r.length]); };
+  dobs.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
@@ -68,0 +77 @@
+    dflush(); entry.t = dn(); D.ev.push(['keep', entry.t, did(el), entry.ahead ? 1 : 0, watching ? sig : sheets(), D.changes]);
@@ -105,0 +115 @@
+    D.changes++; D.ev.push(['chg', dn(), D.changes, lastChange, recs ? recs.length : 0]);
@@ -132,0 +143 @@
+    D.ev.push(['run', dn(), jobs.length]);
@@ -140,0 +152 @@
+      dflush(); D.ev.push(['jobchk', dn(), job.id, job.el.isConnected, job.changed, d || null, watched, D.changes, watching ? sig : sheets()]);
@@ -236,0 +249,10 @@
+    const dt0 = dn(); dflush();
+    const dpr = e && e.isTrusted ? (e.type === 'click' ? released : e.type === 'change' ? press : null) : null, dpd = dpr && dpr.diag;
+    const dp = e && e.isTrusted ? (o.type === 'fill' && e.type === 'change' && document.activeElement !== el ? press && press.field : e.type === 'click' && e.detail > 0 ? released && released.target : null) : null;
+    const dev = dp && dp.entry && dp.el === el ? dp.ev === JSON.stringify(o.target) : null;
+    const drec = { id: o.id, type: o.type, et: e ? e.type : '', tr: !!(e && e.isTrusted), det: e ? e.detail : null, el: did(el), act: document.activeElement === el,
+      press: dpd ? { t: dpd.t, up: dpd.up === undefined ? null : dpd.up, el: dpd.el, field: dpd.field, gen: dpd.gen } : null, rel: !!released, prs: !!press,
+      entry: ready ? { t: ready.t, ahead: !!ready.ahead, held: !!ready.held } : null,
+      a30: { p: !!dp, entry: !!(dp && dp.entry), entryT: dp && dp.entry ? dp.entry.t : null, el: dp ? dp.el === el : null, ev: dev, drift: dev === true ? (differs(dp.entry.state, before, own) || null) : null },
+      chg: D.changes, sig: watching ? sig : sheets(), w: watching, jobs: jobs.length, sch: scheduled, roots: roots.size };
+    D.ev.push(['begin', dt0, drec]); drec.dcost = dn() - dt0;
@@ -252,0 +275 @@
+    drec.served = atPress ? 'press' : ready ? 'cache' : 'none'; drec.drift = drift || null;
@@ -255,0 +279 @@
+    drec.status = o.status || 'queued';
@@ -264 +288 @@
-    setTimeout(() => { if (last === mine) last = null; }, 0);
+    setTimeout(() => { D.ev.push(['tick', dn(), o.id]); if (last === mine) last = null; }, 0);
@@ -271 +295 @@
-    const close = () => { send({ type: 'end', id, capture_ms: cost[id] }); delete cost[id]; };
+    const close = () => { D.ev.push(['end', dn(), id]); send({ type: 'end', id, capture_ms: cost[id] }); delete cost[id]; };
@@ -290,0 +315 @@
+    dflush(); const dt = dn(), dw = watching;
@@ -298 +323,4 @@
-    }
+      const d1 = dn();
+      press.diag = { t: dt, ts: e.timeStamp, gen: D.changes, el: did(el), field: f && f !== el && f.tagName && isText(f) ? did(f) : 0, tn: !!press.target, fn: !!press.field, w: dw, w2: watching };
+      D.ev.push(['down', dt, press.diag, watching ? sig : sheets(), cache.size]); press.diag.dcost = dn() - d1;
+    } else D.ev.push(['down-other', dt, e.isTrusted, e.button, e.isPrimary]);
@@ -302,2 +330,2 @@
-  window.addEventListener('pointerup', () => { const p = released = press; press = null; setTimeout(() => { if (released === p) released = null; }, 0); }, true);
-  window.addEventListener('pointercancel', () => { press = released = null; }, true);
+  window.addEventListener('pointerup', e => { const p = released = press; press = null; const du = dn(); if (p && p.diag) { p.diag.up = du; p.diag.upts = e.timeStamp; } D.ev.push(['up', du, e.timeStamp, p && p.diag ? p.diag.t : -1, e.isTrusted]); setTimeout(() => { D.ev.push(['uptick', dn()]); if (released === p) released = null; }, 0); }, true);
+  window.addEventListener('pointercancel', () => { D.ev.push(['cancel', dn()]); press = released = null; }, true);
diff --git a/crates/tf-capture/src/testkit.rs b/crates/tf-capture/src/testkit.rs
index c69bea2..9246799 100644
--- a/crates/tf-capture/src/testkit.rs
+++ b/crates/tf-capture/src/testkit.rs
@@ -480,0 +481,2 @@ impl Page {
+            let hold = std::env::var("TF_PRESS_HOLD_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0); // PHASE-A
+            let sent = Instant::now(); // PHASE-A: the release goes 50 ms after the press was sent, timed by a spin (no timer granularity)
@@ -482,0 +485 @@ impl Page {
+                if t == "mousePressed" && hold > 0 { let until = sent + Duration::from_millis(hold); while Instant::now() < until { tokio::task::yield_now().await; } }
diff --git a/crates/tf-cli/tests/replay.rs b/crates/tf-cli/tests/replay.rs
index d39b60d..3e3041c 100644
--- a/crates/tf-cli/tests/replay.rs
+++ b/crates/tf-cli/tests/replay.rs
@@ -901,0 +902,4 @@ async fn independent_reference_application() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { // PHASE-A
+            let d = p.eval_recorder("JSON.stringify(globalThis.__tfDiag || null)").await;
+            std::fs::write(Path::new(&out).join("diag.json"), d.as_ref().and_then(|v| v.as_str()).unwrap_or("null")).unwrap();
+        }
@@ -907,0 +912,4 @@ async fn independent_reference_application() {
+    if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { // PHASE-A
+        std::fs::write(Path::new(&out).join("end.txt"), format!("{:?} {}", o.reason, o.records)).unwrap();
+        for e in std::fs::read_dir(&o.session_dir).unwrap().flatten() { if e.path().is_file() { std::fs::copy(e.path(), Path::new(&out).join(e.file_name())).unwrap(); } }
+    }
@@ -930,0 +939 @@ async fn independent_reference_application() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { std::fs::write(Path::new(&out).join("gen.json"), serde_json::to_string_pretty(&gen).unwrap()).unwrap(); } // PHASE-A
@@ -933,0 +943 @@ async fn independent_reference_application() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { std::fs::write(Path::new(&out).join("r.json"), serde_json::to_string_pretty(&r).unwrap()).unwrap(); } // PHASE-A
@@ -1112,0 +1123,4 @@ async fn independent_reference_payment_flow() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { // PHASE-A
+            let d = p.eval_recorder("JSON.stringify(globalThis.__tfDiag || null)").await;
+            std::fs::write(Path::new(&out).join("diag.json"), d.as_ref().and_then(|v| v.as_str()).unwrap_or("null")).unwrap();
+        }
@@ -1117,0 +1132,4 @@ async fn independent_reference_payment_flow() {
+    if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { // PHASE-A
+        std::fs::write(Path::new(&out).join("end.txt"), format!("{:?} {}", o.reason, o.records)).unwrap();
+        for e in std::fs::read_dir(&o.session_dir).unwrap().flatten() { if e.path().is_file() { std::fs::copy(e.path(), Path::new(&out).join(e.file_name())).unwrap(); } }
+    }
@@ -1144,0 +1163 @@ async fn independent_reference_payment_flow() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { std::fs::write(Path::new(&out).join("gen.json"), serde_json::to_string_pretty(&gen).unwrap()).unwrap(); } // PHASE-A
@@ -1146,0 +1166 @@ async fn independent_reference_payment_flow() {
+        if let Some(out) = std::env::var_os("TF_PHASEA_OUT") { std::fs::write(Path::new(&out).join("r.json"), serde_json::to_string_pretty(&r).unwrap()).unwrap(); } // PHASE-A
```
