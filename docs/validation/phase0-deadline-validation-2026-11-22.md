# Phase 0 deadline validation, 2026-11-22

Validation of the test-helper deadlines added in Phase 0 of [the page-liveness proposal](../proposals/page-liveness-detection.md) (commit `db3aab5`), by repetition. Nothing in the implementation, the budgets or any acceptance threshold was changed for this validation.

**Verdict: PASS WITH LIMITATIONS.**

- Every deadline-specific check passed in every repetition.
- Both reference workflows behaved identically in all 10 runs each.
- Nothing was ever left running.
- The full workspace suite had **1 failure**, `mutation.rs::style_only_changes`. It reproduces at the commit before Phase 0 (3 of 20 runs) with the same signature, so it is not attributable to the deadlines. It still means the suite is not clean.
- The limitations are listed in section 8. The budgets are **provisionally acceptable** on this machine, not validated in general.

## 1. Starting and final state

| | Expected by the task | Found |
|---|---|---|
| Branch | `development` | `development` |
| HEAD | `db3aab5` | **`30f6772`**: one commit after `db3aab5`, adding only `.gitguardian.yaml` |
| Working tree | clean | clean |
| Pushed | neither commit pushed | **all three commits are on `origin/development` and merged into `main`** (merge `65487de`, pull request #2) |

The project owner was told of the difference and chose to proceed from `30f6772`. `30f6772` changes no code or test, so the code under test is that of `db3aab5`.

The final state is the same as the starting state, plus this report (untracked). Nothing was committed or pushed.

## 2. Environment

- **Machine:** AMD Ryzen AI 9 HX 370 (12 cores, 24 logical), 31.1 GB RAM (8.2 GB free at the start).
- **OS and power:** Windows 11 Pro 10.0.26300; power plan "Turbo".
- **Tools:** Chrome 158.0.8127.36 (headless, as the tests launch it); Node v24.20.0; rustc and cargo 1.99.1; Playwright 1.65.1; reference application `cypress-io/cypress-realworld-app` at `0729f68`, built.
- **Not a prepared machine.** The project owner's own Chrome stayed open throughout (24 processes at the start), with 2 unrelated Node processes. The CPU was at 2% load at the start. No machine preparation of the kind A13 requires was done, and A13 was not run.
- **Debug builds** (`dev` profile), as the existing baseline runs use. Everything was built once before the timed runs.

## 3. Method

### Commands

Each block was run sequentially, one test process at a time, from the repository root:

| Block | Command | Runs |
|---|---|---|
| A. Workflow 1 | `cargo test -p tf-cli --test replay independent_reference_application -- --ignored --nocapture --exact` | 10 |
| B. Workflow 2 | `cargo test -p tf-cli --test replay independent_reference_payment_flow -- --ignored --nocapture --exact` | 10 |
| C1. Deadline tests | `cargo test -p tf-capture --test deadlines -- --nocapture` (5 tests and 1 child-process helper) | 10 |
| C2. Reference drive deadline | `cargo test -p tf-cli --test replay reference_drive_deadline -- --ignored --nocapture` (both workflows as child processes, the drive budget shortened to 8 s with `TF_DRIVE_BUDGET_MS`) | 10 |
| D. Full suite | `cargo test --workspace --no-fail-fast -- --nocapture`, the configuration of the Phase 0 baseline | 1 |
| Investigation | `cargo test -p tf-capture --test mutation -- --nocapture`, at `30f6772` and at `cc31859` (before Phase 0) | 20 + 20 |

### What the driver did

A driver script outside the repository ran each command and recorded the following for every run.

**Exit code and wall time.** Each run also had an outer limit of 900 s; no run came near it.

**Leftover check, before and after the run.**
- The check counted test-owned processes only:
  - Chrome or `chrome-headless-shell` whose command line holds `remote-debugging-pipe`, `tf-tests` or `ms-playwright`;
  - Node whose command line names this repository, the test app (`spikes`), Playwright, or the bystander process.
- It also counted listeners on ports 3000, 3001, 4500–4510 and 4700–4706.
- If anything was left right after a run, the check was repeated 10 s later.

**Stop conditions.** The series would stop if:
- anything was still running before a run started;
- anything was still left 10 s after a run;
- three runs in a row failed.

None of these ever triggered. The project owner's own Chrome and Node processes were never matched, and nothing was ever stopped by the driver.

### Where the figures come from

- **Per-run facts:** read from each run's printed output.
- **How each recording ended, and its duration:** read from its finalized session file (`session.ndjson`), the first and last record's `wall_ms`.
- **Setup and post-recording phases:** wall time minus the recording, accurate to about ±1 s.

## 4. Results

### A. Workflow 1: bank account, 10 runs

| Run | Wall s | Setup / recording / after s | Ended | Records | Actions verified (at press) / unresolved | Generate | Replay | Fixtures served | Diagnostic replay | Port 3001 | Handlers max ms (capture / intent) | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 80.5 | 47 / 18.6 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.40 / 0.90 | none |
| 2 | 56.2 | 22 / 18.0 / 17 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.70 / 0.90 | none |
| 3 | 57.4 | 23 / 18.0 / 16 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.50 / 0.90 | none |
| 4 | 56.2 | 22 / 18.1 / 16 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.50 / 0.90 | none |
| 5 | 56.2 | 23 / 18.2 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.50 / 0.90 | none |
| 6 | 54.8 | 22 / 17.9 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.60 / 0.90 | none |
| 7 | 54.8 | 22 / 17.9 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.50 / 0.80 | none |
| 8 | 55.7 | 23 / 18.0 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.50 / 0.80 | none |
| 9 | 55.4 | 22 / 18.0 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.40 / 1.10 | none |
| 10 | 55.5 | 22 / 18.0 / 15 | stopped | 45 | 13 (10) / 0 | COMPLETE | passed | 12 of 12 | 12 of 12, no failures | 0 | 0.40 / 0.90 | none |

**All 10 runs:**
- **Replays:** 12 expected requests each, no failed or unmatched request, and no request to the file server that was not a file or a page.
- **API stopped:** a listener bound port 3001 after the API process was stopped, and counted 0 connections in every run.
- **Deadlines:** no helper took more than a fifth of its budget (6 s), and no drive more than 24 s. The testkit prints a line when that happens, and none was printed.
- **No anomalies in the deadlines:** no testkit deadline message, retry exhaustion or panic in any run.

**Run 1 took 24–25 s longer**, all of it in the setup phase. See section 6.

### B. Workflow 2: payment, 10 runs

| Run | Wall s | Setup / recording / after s | Ended | Records | Actions verified (at press) / unresolved | Unresolved steps | Generate | Generated replay | Diagnostic replay | Port 3001 | Handlers max ms | Left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 59.4 | 19 / 16.5 / 23 | stopped | 43 | 8 (6) / 2 | 5 fill: target removed; 6 click: target removed | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.40 / 0.80 | none |
| 2 | 58.4 | 18 / 16.5 / 24 | stopped | 43 | 8 (6) / 2 | same | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.50 / 0.70 | none |
| 3 | 58.6 | 19 / 16.7 / 23 | stopped | 43 | 8 (6) / 2 | same | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.40 / 0.80 | none |
| 4 | 60.3 | 19 / 16.7 / 25 | stopped | 43 | 8 (6) / 2 | 5 fill: **page changed**; 6 click: target removed | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.50 / 0.80 | none |
| 5 | 58.7 | 18 / 16.6 / 24 | stopped | 43 | 8 (6) / 2 | 5 fill: target removed; 6 click: target removed | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.50 / 0.70 | none |
| 6 | 59.9 | 19 / 16.6 / 24 | stopped | 43 | 8 (6) / 2 | same | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.50 / 1.00 | none |
| 7 | 59.0 | 19 / 16.5 / 24 | stopped | 43 | 8 (6) / 2 | 5 fill: **page changed**; 6 click: target removed | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.80 / 1.00 | none |
| 8 | 60.8 | 18 / 16.6 / 27 | stopped | 43 | 8 (6) / 2 | 5 fill: target removed; 6 click: target removed | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.40 / 0.80 | none |
| 9 | 80.6 | 41 / 16.6 / 23 | stopped | 43 | 8 (6) / 2 | same | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.40 / 0.80 | none |
| 10 | 59.0 | 19 / 16.9 / 23 | stopped | 43 | 8 (6) / 2 | same | INCOMPLETE, 8 of 10 | incomplete, served 5 | failed, served 9, missing 1, unexpected 0 | 0 | 0.50 / 0.70 | none |

**What these figures mean:**
- **The test passed in every run, but that is not a replay success.** This test asserts isolation, and that a replay with steps that were not generated does not pass.
- **Generated replay:** `incomplete` in all 10 runs, serving 5 of the 10 fixtures.
- **Diagnostic replay**, with the unresolved steps written by hand: `failed` in all 10 runs. It served 9 fixtures. The missing one is fixture 6, `GET /users/search?q=Da`, which "the page never made … in replay". This is the search-as-you-type behaviour reported on Day 7 and Day 8, unchanged.
- **Unresolved steps:** two in every run, never counted as verified. In 8 runs step 5's reason was "the target was removed before it could be verified", in runs 4 and 7 "the page changed before the target could be verified". Both reasons are the recorder's existing behaviour.
- **Isolation:** 0 connections to port 3001 and 0 unexpected file-server requests in every run.
- **Deadlines:** no slow-helper line, no testkit deadline message and no panic in any run.

**Run 9 took 21–22 s longer**, all of it in the setup phase. See section 6.

### C1. Deadline tests (`deadlines.rs`), 10 runs

The five tests:
1. `nested_helpers_share_their_parents_deadline_and_calls_use_what_is_left`
2. `the_snapshot_is_bounded_and_says_what_it_could_not_collect`
3. `a_deadline_message_holds_no_page_data_and_no_seeded_secret`
4. `a_failed_helper_unwinds_its_test_and_leaves_nothing_running`
5. `a_test_past_its_deadline_fails_and_its_processes_end_with_it`

| Run | Wall s | Result | In-process unwind: stuck page to failed test returned, s | Child failing on its own: exit, s after the page got stuck | Child killed outright: exit, s | Left |
|---|---|---|---|---|---|---|
| 1 | 49.6 | 5 passed, 1 ignored (the helper) | 6.35 | 101, 33.35 | 1, 5.94 | none |
| 2 | 48.7 | 5 passed, 1 ignored | 6.35 | 101, 33.35 | 1, 5.74 | none |
| 3 | 48.9 | 5 passed, 1 ignored | 6.32 | 101, 33.40 | 1, 5.75 | none |
| 4 | 48.8 | 5 passed, 1 ignored | 6.30 | 101, 33.37 | 1, 5.70 | none |
| 5 | 48.5 | 5 passed, 1 ignored | 6.30 | 101, 33.38 | 1, 5.62 | none |
| 6 | 48.4 | 5 passed, 1 ignored | 6.37 | 101, 33.34 | 1, 5.56 | none |
| 7 | 48.8 | 5 passed, 1 ignored | 6.33 | 101, 33.45 | 1, 5.72 | none |
| 8 | 48.6 | 5 passed, 1 ignored | 6.34 | 101, 33.36 | 1, 5.70 | none |
| 9 | 48.5 | 5 passed, 1 ignored | 6.33 | 101, 33.29 | 1, 5.75 | none |
| 10 | 48.8 | 5 passed, 1 ignored | 6.32 | 101, 33.38 | 1, 5.73 | none |

What each run established (all are assertions of the tests, and all held in all 10 runs):

**Deadlines**
- **A helper's own deadline:** the child-process test's `settle`, with the default budget, expired at **30.0 s**.
- **A parent's deadline passed down:** a `settle` inside a 3 s scope expired at **3.0 s**. The chain showed `settle` and `eval_recorder` with "deadline inherited".
- **No fresh budget for a nested helper:** a `hover_at` started 2.5 s into a 4 s scope expired at **4.0 s**, not 30 s later. It was shown as "deadline inherited, started 1.5 s before".
- **A CDP call cut to what is left:** one page call in a 1.5 s scope ended at **1.5 s**, not at the client's 10 s. Its last error was "still waiting for its reply when the deadline passed".
- **Failure reporting:** every expiry printed the expected time, budget and chain. In every expiry message the time matched the budget to the printed 0.1 s: 1.0, 1.5, 2.0, 3.0, 4.0 and 30.0 s.

**Snapshot bound** (the cap is 10 s)
- A healthy page or a closed connection took 1.0 s.
- A stuck page took 3.0 s.
- The browser process frozen took 7.0 s, with every command reported as "timed out".

**No page data in the messages**
- No seeded secret appeared in any of the 10 logs, raw, percent-encoded or in base64, and no page address (`token=`, `localhost:470x`).
- Expressions holding a secret were masked, and exceptions were reported by type only.

**Cleanup and containment**
- **After an in-process failure:**
  - the browser and the test server were gone when the failed test returned;
  - renderers ended within the check's 10 s;
  - the browser profile was deleted;
  - no CDP call was left waiting;
  - a process the test owned outside the failure survived.
- **Child process failing on its own:** the child failed as a test (exit 101, "test result: FAILED"). Its browser, renderers and server were checked by process id after it ended, and none survived the 10 s check.
- **Child process killed with TerminateProcess:** no destructor ran in the child. Its browser, renderers and server still ended, through the kill-on-close job, within the check. The parent's own bystander process survived.

### C2. Reference drive deadline, 10 runs (20 deliberately failed workflow runs)

| Run | Wall s | Workflow 1 child: exit, s, processes seen | Workflow 2 child: exit, s, processes seen | Where the 8 s deadline found the drive | Left |
|---|---|---|---|---|---|
| 1 | 74.5 | 101, 30.6, 16 | 101, 32.1, 17 | wf1 in `settle > eval_recorder` (deadline inherited); wf2 in a pacing sleep | none |
| 2 | 73.3 | 101, 31.3, 21 | 101, 30.5, 17 | both in pacing sleeps | none |
| 3 | 73.0 | 101, 35.0, 15 | 101, 27.3, 16 | both in pacing sleeps | none |
| 4 | 66.3 | 101, 29.9, 24 | 101, 25.8, 16 | both in pacing sleeps | none |
| 5 | 73.4 | 101, 29.4, 16 | 101, 32.9, 14 | both in pacing sleeps | none |
| 6 | 75.3 | 101, 32.1, 14 | 101, 31.7, 16 | both in pacing sleeps | none |
| 7 | 74.9 | 101, 31.7, 14 | 101, 31.9, 21 | both in pacing sleeps | none |
| 8 | 74.0 | 101, 30.8, 14 | 101, 31.8, 14 | both in pacing sleeps | none |
| 9 | 74.3 | 101, 31.8, 16 | 101, 31.1, 17 | both in pacing sleeps | none |
| 10 | 75.1 | 101, 32.0, 14 | 101, 31.7, 16 | wf1 in a pacing sleep; wf2 in `centre_of > eval` (deadline inherited) | none |

**In all 20 child runs:**
- the message was "the overall drive deadline expired after 8.0 s (budget 8.0 s)";
- the test failed;
- every process seen while it ran had ended afterwards: 14–24 per child, among them the browser and both reference servers;
- nothing served on port 3000 or 3001;
- the bystander process survived;
- the reference application's password did not appear in the output.

A child's time (25.8–35.0 s) includes the reference application's setup, which comes before the 8 s drive. The time from the deadline to the child's exit was not measured separately.

### D. Full workspace suite, 1 run

`cargo test --workspace --no-fail-fast -- --nocapture`: **224 passed, 1 failed, 13 ignored**, in 550.8 s, after all repetitions. No test process was left running.

- **Failed:** `tf-capture` `mutation.rs::style_only_changes`. See section 6; it is not attributable to Phase 0.
- **Ignored (13):**
  - helper processes: `recorder_child`, `stuck_child`;
  - `investigate.rs`, 4;
  - `perf.rs`: A13 and the A14 soak, not run as instructed;
  - `replay.rs`: both reference workflows and the drive-deadline test, which were run in A, B and C2, plus `replay_process_lifecycle_cost`;
  - `tf-store`'s storage-cost measurement.
- **Warnings:** no compiler warning. Two "warnings" lines in the log are TraceForge's own generation report, printed by a test.
- **Slow-helper lines:** one, `eval took 30.0 s of its 40.0 s budget: window.second`. That is the backpressure overflow test, which waits by design for the recorder's 30 s body-copy limit, with its explicit 40 s budget. There were two further lines from the deliberately stuck child page.

**Compared with Phase 0's own suite run (225 passed, 0 failed):** the difference is `style_only_changes`.

## 5. Timing and variance

| Block | n | Min s | Median s | Mean s | Max s | SD s |
|---|---|---|---|---|---|---|
| Workflow 1, wall | 10 | 54.8 | 55.9 | 58.3 | 80.5 | 7.8 |
| Workflow 1, recording | 10 | 17.9 | 18.0 | 18.1 | 18.6 | 0.2 |
| Workflow 2, wall | 10 | 58.4 | 59.2 | 61.5 | 80.6 | 6.8 |
| Workflow 2, recording | 10 | 16.5 | 16.6 | 16.6 | 16.9 | 0.1 |
| Deadline tests, wall | 10 | 48.4 | 48.7 | 48.8 | 49.6 | 0.3 |
| In-process unwind | 10 | 6.30 | 6.33 | 6.33 | 6.37 | 0.02 |
| Child failing at 30 s, until exit | 10 | 33.29 | 33.37 | 33.37 | 33.45 | 0.04 |
| Drive-deadline test, wall | 10 | 66.3 | 74.2 | 73.4 | 75.3 | 2.6 |
| Drive-deadline workflow 1 child | 10 | 29.4 | 31.5 | 31.5 | 35.0 | 1.5 |
| Drive-deadline workflow 2 child | 10 | 25.8 | 31.7 | 30.7 | 32.9 | 2.3 |

**What varies and what doesn't:**
- **Steady parts:** the deadline mechanics and the recordings vary by tenths of a second or less.
- **Where the spread comes from:** almost all of it is setup, outside the drive: starting the reference application, and the 8 s drive's position relative to it.
- **The drive's share of its budget:** a recording spans the whole drive plus the recorder's start and finalization, so the drive took less than the recording. Its maximum was under 18.6 s of 120 s (15.5%) in workflow 1, and under 16.9 s (14.1%) in workflow 2.

## 6. Anomalies

### 6.1 Two slow setups (2 of 20 workflow runs)

- **What:** workflow 1 run 1 (+24–25 s) and workflow 2 run 9 (+21–22 s) took longer.
- **Where:** in both, the whole difference is in the setup phase, before the recording. That covers starting the test binary, seeding the reference application, and waiting for its API (`ts-node`) and file server. The recording and post-recording phases were normal.
- **Cause:** not established. It is not in any deadline-bound phase: setup is outside the drive and is bounded only by `wait_up`'s retry loop, which Phase 0 left as it was. Environmental causes are plausible (the API's TypeScript start, disk or antivirus), but none was shown.
- **Outcome:** no failure, and no cleanup issue.

### 6.2 `mutation.rs::style_only_changes`: an intermittent failure that predates Phase 0

- **Failure:** in the full suite, the first case ("look-alike revealed by deleting a rule") recorded `Verified { when: BeforeAction }` with `locator('#save')` and no note of the stylesheet change. The test expects the check made ahead of the action to be voided by the change.
- **Reproduction**, rerunning the whole `mutation` binary 20 times:

  | Commit | `style_only_changes` failures | Other failures |
  |---|---|---|
  | `30f6772` (with Phase 0) | 5 of 20 | 1, see 6.3 |
  | `cc31859` (before Phase 0) | 3 of 20 | none |

  - The `cc31859` copy was exported with `git archive` and built outside the repository; it was deleted afterwards.
  - The failure signature was identical at both commits.
  - 5 of 20 against 3 of 20 is not a significant difference: Fisher's exact test, two-sided, gives p = 0.69.
  - The only file that differs between the two commits for this test is `testkit.rs`; the recorder, its script and the vendored engine are identical.
- **Attribution: not the Phase 0 deadlines.** The root cause is established in section 6.4.
- **Not fixed:** it involves locator verification and mutation tracking, which are under the architecture gate and outside this task.

### 6.3 One A29 handler-budget failure (1 of 40 `mutation` runs)

- **What:** at `30f6772`, run 10 failed `gap_style_edit_inside_a_rule_on_another_element_is_not_detected` on A29's 2 ms limit: "an intent handler took 3.10 ms". Its own assertion passed.
- **Context:** the same kind of one-off as Day 8's single A29 failure, on a machine that was not prepared.
- **Attribution:** the handler time is measured inside the page by the recorder's script, which Phase 0 does not change. Cause not established; environmental timing is plausible. A29 was not changed.
- **Elsewhere:** every A29 figure in the 20 reference runs was at most 0.80 ms capturing and 1.10 ms intent.

### 6.4 Root cause of the `style_only_changes` failure (follow-up investigation, same day)

The investigation used probes outside the repository, built against the repository's crates and, for comparison, against `git archive` exports. Probes, exports and logs were deleted afterwards; nothing in the repository was changed.

**Rejected hypothesis.** `settle` returning before the hover reached the page. In 40 trials of the test's exact sequence, `pointerover` had fired 55–87 ms before the test's change every time, and the failure still occurred in 8 of them.

**Mechanism, established.**

1. The test hovers `#save` and the recorder checks it ahead, while the look-alike is still hidden.
2. The test deletes the style rule. No mutation record reports this.
3. The test presses. At pointer-down, the recorder's capture listener calls `flush()` (added by A30's implementation, `204b54c`), which sees the changed rule count and clears the cache. The press-start entry is therefore null.
4. The same listener then calls `intent('pointer', e, true)`. The element is hovered and no longer cached, so it posts a re-check task at once.
5. That task races the click, which arrives with the test's next CDP call (`mouseReleased`):
   - **If the task runs first**, it checks `#save` on the changed page, gets `locator('#save')` (the look-alike is now visible), and caches it. The click finds a fresh check and no change since, so it records `Verified { when: BeforeAction }` with an empty `ahead`: **the failure**.
   - **If the click comes first**, nothing is cached and there is no press-start entry. The action is queued and verified after it, recorded `AfterAction` with "checked ahead, but the page changed since (style sheets …)": **the pass**.

**Evidence.**

| Probe of the test's first case, 40 trials each | Assertion fails | Pointer-down to click |
|---|---|---|
| As the test does it: two awaited CDP calls | 11 of 40 | failing trials 2.5–5.9 ms, median 3.4; passing trials 1.2–2.5 ms, median 1.6 |
| A 50 ms hold between press and release | 40 of 40 | 57.5–66.9 ms |
| Both press events sent without waiting | 0 of 40 | 0.5–2.2 ms |

| Mutation binary, 20 runs | `style_only_changes` failures |
|---|---|
| `2784bbe` (before A30's implementation) | **0 of 20**, every run `AfterAction` |
| `cc31859` | 3 of 20 |
| `30f6772` | 5 of 20 |

The race entered with `204b54c`'s pointer-down `flush()`.

**What the failure means.**
- **The recorder's result is true of the page.** The locator handed to the action was checked after the change, and nothing changed between that check and the click. The test's own principle, "a locator checked before such a change must not be handed to an action that happens after it", holds in every trial.
- **The assertion is stricter than that principle.** It requires the click to be processed before the recorder's own mid-press re-check, which depends on how long the test's press takes: 1–6 ms here.

**A related recorder finding (same mechanism; not caused by Phase 0).** Some checks run after pointer-down: the re-check posted at pointer-down, and the 30 ms quiet re-check after a change the press itself makes. Such a check describes the page after the press's own handlers have run, yet it is reported `before_action`. A replay resolves its target before pressing (DAY8.md 4.2).

A probe demonstrated this on a synthetic button whose own `mousedown` renames it "Save" to "Saving…", with a person-length 50 ms press:

| Variant, 10 trials each | Recorded |
|---|---|
| Pressed at once | `BeforeAction getByRole('button', { name: 'Saving…' })`, 10 of 10 |
| After the check ahead had verified "Save" | the same, 10 of 10. A30's press-start entry was held, but the quiet re-check ran mid-press and `begin()` prefers the cache over the press-start entry. |
| An instant press | `AfterAction getByRole('button', { name: 'Saving…' })`, 10 of 10. The queue path has the same outcome. |
| At `2784bbe` | the same `BeforeAction` result, 10 of 10. This predates A30's implementation; it was not bisected further. |

- **The replay page doesn't have this locator.** Checked with Playwright 1.65.1: `getByRole('button', { name: 'Saving…' })` matches **0** elements on the page before the press (and 1 after `mousedown`). A generated step would fail to find its target although the action was recorded as verified.
- **A Material-UI-style ripple is not affected.** With `press.rs`'s ripple script, `AtPressStart` was recorded with both a fast press and a 50 ms hold, 10 of 10 each. The ripple's `mouseup` class change voids the mid-press check before the click.
- **Not observed in the reference applications.** The tests press for only 1–6 ms; the A30 tests in `press.rs` and the reference workflows' `press_at` press with two back-to-back calls. None of them exercises a person-length press combined with a press that changes its own target.

This is a question of what `verified` means for actions a press produces. It belongs to the architecture review for locator verification and is reported here, not fixed.

## 7. Are the budgets reasonable?

**30 s helper budget.**
- **Healthy runs:** no helper in any healthy run reached 6 s, a fifth of the budget. The testkit prints a line above that, and none was printed in 20 reference runs or in the full suite. So the margin is more than 5 times. Exact per-helper maxima are not recorded; before Phase 0, the proposal's measurement E11 found a slowest `wait_for` of 652 ms and a slowest `settle` of 9 ms.
- **The one wait that is long by design** (the body-copy limit) has its own explicit 40 s budget and took 30.0 s.
- **On a stuck page,** the budget made the failure deterministic: 30.0 s to expiry, about 33.4 s to exit.

**120 s drive budget.**
- Each drive took under 18.6 s, a margin of more than 6.5 times.

**Snapshot bound (10 s).**
- The worst observed snapshot took 7.0 s, with the browser frozen.

**Conclusion: provisionally acceptable** for these workflows on this machine. Nothing here argues for changing them. Nothing here validates them for other machines, other applications or headed Chrome.

## 8. What remains unvalidated

**Coverage of this validation**
- **One machine, one OS, headless Chrome only,** and a machine that was not prepared. No other hardware, OS, browser channel or headed mode was tried.
- **Two reference workflows on one application.** Heavier applications, longer flows and slower networks are untested.
- **Helper maxima are known only as "under 6 s",** not measured. A distribution would need instrumentation that this task did not add.

**Parts of the test harness that Phase 0 does not cover**
- **Setup is not deadline-bound:** the reference application's start (`wait_up`) and the test server's start. Section 6.1's delays happened there.
- **The time from a drive deadline to a reference child's exit** was not measured separately.
- **Processes outside the job:** a process that a parallel test starts before its test binary's first job call is not in the kill-on-close job. `browser.rs`, `tf-verify`'s job tests and `tf-codegen`'s Node calls are not in it either (Phase 0 report).

**Behaviour this validation did not observe**
- **A real stall** was not observed in any run. Every expiry here was induced on purpose. The 2026-11-21 stall was not reproduced and is not used as evidence.

**Not run, as instructed**
- A13 and the A14 soak.

**Open failure**
- The full suite is not clean, because of the pre-existing failure in section 6.2.

## 9. Recommended next step

1. **Treat the Phase 0 budgets as provisionally accepted.** Do not change them.
2. **Before relying on the full suite as a gate for Phase 1,** decide separately what to do about `style_only_changes` (sections 6.2 and 6.4). It fails intermittently since A30's implementation (`204b54c`), independent of Phase 0. Its cause is a recorder re-check that races the test's short press.
   - **The decision is the one in 6.4:** may a check made after pointer-down verify the actions that press produces?
   - **Either answer settles both the flaky test and the "Saving…" case.** Answering no would also require the queue path to treat press-produced actions the same way.
   - **It touches locator verification, so it needs the architecture review.**
   - **Tests:** pressing for a person's length of time would make both the test and A30's tests closer to real use.
3. **Optionally,** bound the reference application's setup the way the drive is bounded. This report records two unexplained 20 s setup delays in an unbounded phase.

Phase 1, the production page watchdog, is not started and needs its own approval.
