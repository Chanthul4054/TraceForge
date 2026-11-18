# TraceForge — Day 5 Report

Date: 2026-11-16, continued 2026-11-17, closed out 2026-11-18 (see "Day 5 closure" below). Scope: cross-application validation, replay request policy, SQLite storage, A13.

## DAY 5: CLOSED — WITH OUTSTANDING VALIDATION ITEMS

Closed as an engineering milestone by the user's decision of 2026-11-18, at commit `f9451f6`.

- **Day 5 implementation and stability work: closed.**
- **Outstanding validation and environmental issues: carried forward as open items** (list below). Day 5 did **not** satisfy every original acceptance criterion: the second application is not validated, cross-origin replay is not validated, and A13 is not accepted.

### Completed and closed

- Re-confirm on change removed (`6da1ade`); option A is the standing locator decision; the existing conservative verification (A30) is kept unchanged.
- Redaction speed fixed (`fa70fda`): output unchanged, the 5 s threshold unchanged, the timing test passes.
- Replay process management investigated as far as the evidence allows; tests now name a Windows process by id plus creation time; normal-end and forced-termination checks added (`279bce1`).
- The replay test that depended on the fixture count corrected (`279bce1`).
- Full workspace suite at `279bce1`: 202 passed, 0 failed, 9 ignored. Documentation and ledger: `f9451f6`.

### Carried forward (open, not resolved)

| | Item | State |
|---|---|---|
| A | Independent reference application | 4 of 13 locators verified, 9 actions `unresolved`. Accepted under option A. **Not validated** as a supported end-to-end workflow |
| B | Cross-origin replay | **Not validated.** The first application's results do not show it is supported |
| C | A13 performance | **OPEN.** Page load +10.6 to +12.8 ms against +10 ms (median), per call +0.80 to +0.92 ms against +2 ms; the machine's own page load is about twice Day 1's even without the recorder; no valid acceptance run. Baseline `9b05183`, thresholds and method unchanged |
| D | Replay process-tree failure of 2026-11-17 | Not reproduced. Id reuse is the likely explanation; the cause cannot be established and is **not** claimed fixed. Separate future investigation: `taskkill /T` follows parent ids. No job-object redesign without an architecture and security review and your approval |
| E | Other | Sign-in request attribution stays `ambiguous`. Browser viewport size is not recorded. Two one-off failures stay unexplained (isolation check 2026-11-16; teardown 2026-11-17) |

### Standing decisions

1. Option A is the standing locator decision.
2. Never generate a wrong locator to improve verification figures.
3. Do not reintroduce re-confirm on change unless explicitly asked.
4. Do not relax the 2 ms budget.
5. Do not change A13's thresholds or baseline.
6. Do not claim capabilities that are not validated.
7. Keep the evidence of failed experiments and unresolved issues.

### Phase states on 2026-11-18

Three of the five phases reached their goal; two did not:

| Phase | State |
|---|---|
| 1. Second reference application | **Built, run, recorded, diagnosed. Not validated.** 4 of 13 recorded actions get a verified locator and the replay is `incomplete`; cross-origin replay is not validated. The cause is established; the proposed fix failed its cost budget at stage 1 and was rejected. **Decision (2026-11-18): option A, the limitation is accepted.** The dormant code is removed |
| 2. Replay request policy | Done. 19 ways out tested in a real browser; 0 API requests reached a server. One unexplained failure of 2026-11-16, recorded as the isolation check; possibly a test defect found on 2026-11-18 instead (closure, below) |
| 3. SQLite storage | Done. Same contract, 9 more tests. Not wired into the CLI |
| 4. A13 | **Still OPEN.** Failed 5 of 5 on 2026-11-16 and 5 of 5 on 2026-11-18 (+10.6 to +12.8 ms against 10 ms; per call within budget). The page load without a recorder is still twice Day 1's |
| 5. Tests and documents | Done. Final suite 202 passed, 0 failed, 9 ignored. The redaction timing test is fixed (cause in the code, not the machine); two test defects in the replay tests are fixed |

Product decision recorded (user, 2026-11-16): the user supplies the frontend build or a running frontend server. TraceForge does not record frontend files. Replay is: user-provided frontend, recorded API fixtures, backend unavailable, isolation checked independently. It is not described as completely hermetic.

## Commits

| Commit | Content |
|---|---|
| `d92fbff` | Replay request policy and its tests |
| `154014a` | SQLite backend, shared finalisation and recovery, copy between backends |
| (this report) | Counters that say what hit them, teardown test, DAY5.md, DESIGN.md rev 8, ledger |
| `20d78d1` | Reference app run (ignored test), recorder profile without password prompts, file server for a supplied build |
| `80cf265` | Diagnosis script, labelled short ids are not secrets, profile regression test |
| `ebd78c7` | `Access-Control-Allow-Credentials` is not redacted |
| `74dc6c6` | Continuation report, architecture review |
| `fa73efd` | Stage 1 budget, committed before any measurement |
| `ca34d61` | Re-confirm behind a test switch, default off; stage 1 measurements; results |
| `6da1ade` | Dormant re-confirm code removed (option A) |
| `fa70fda` | Redaction: shared regexes, 5.7-6.7 s to 0.7 s, output unchanged |
| `279bce1` | Replay tests: processes named by id and creation time, normal and forced shutdown checked, ambiguous-fixture case fixed |
| (this commit) | Day 5 closure report, DESIGN.md rev 11, ledger |

## Day 5 closure (2026-11-18)

Starting point: `development` at `ca34d61`, working tree clean, reference application at `0729f68`. The machine had been restarted that morning.

### Where things stand

| | |
|---|---|
| **Implemented and validated** | Replay request policy (Phase 2). SQLite backend behind the same contract (Phase 3, not used by the CLI). CORS flag not redacted (`ebd78c7`). Labelled short ids not treated as secrets (`80cf265`). Recorder profile without password manager, nothing else changed (`80cf265`, regression test). Redaction speed: shared regexes (`fa70fda`). Teardown test names processes by id and creation time, and checks the normal end, the timeout stop and a killed `traceforge` (`279bce1`). Ambiguous-fixture case uses the real twin id (`279bce1`) |
| **Implemented, not fully validated** | Cross-origin replay: it passed 3 of 3 only under the rejected experiment; with the committed code the reference replay is `incomplete`, so it is **not validated** |
| **Investigated and deliberately deferred** | Re-confirm on change (rejected, option A). Window size in the recording. An honest end-of-dispatch for `submit` events the page stops. A job-object kill for `verify` (below) |
| **Known limitations** | Reference application: 4 of 13 verified locators, 9 `unresolved`. Sign-in request attribution `ambiguous`. A label of neutral words plus a random part under 20 characters is not redacted |
| **Open issues** | A13 (failed 5 of 5 today). The isolation failure of 2026-11-16 (not reproduced, possibly not what it was recorded as; below). The teardown failure of 2026-11-17 (not reproduced; cause not established) |

### Locator decision: option A, final (user, 2026-11-18)

The limitation is accepted: on the reference application 4 of 13 actions get a verified locator, and the other 9 stay `unresolved` with their reason. A missing locator is preferred to a wrong verified one. Not authorised and not done: stage 2 or 3 of re-confirm, a different budget, a re-check that depends on timing, weaker mutation checks, guessed or positional selectors, a redesign.

Why re-confirm was rejected: a re-check costs as much as the engine's query, and the query grows with the page. Per batch, against a 2 ms budget (maximum), two runs: 50 rows 0.7 ms; 300 rows 2.00 ms; 3,000 rows 26 ms median, 36 to 42 ms max (structure-only selectors). Role selectors: 2.6, 15 to 19 and 715 to 725 ms median. Full tables under "Stage 1: result".

Cleanup (`6da1ade`): the dormant code is removed. `recorder.js` is byte for byte what it was at `74dc6c6`, before the experiment, and the measurement test went with it. Reason: with option A it can never run in production, yet it ran a wrapper on every page change of every recorded page and kept a switch in the recorder's world. Kept: every measurement here and in the ledger, and the code in commit `ca34d61`. To reproduce the measurements: `git worktree add ../tf-stage1 ca34d61`, then in that directory `cargo test -p tf-capture --test reconfirm -- --ignored --nocapture --test-threads 1`. Production path after cleanup: `cargo test -p tf-capture`, 65 passed, 0 failed, 5 ignored, the same as before the experiment.

### Priority 1: the process left running after a stopped replay

**What the failure of 2026-11-17 was.** `waits_are_bounded_and_a_stuck_replay_is_stopped_with_its_processes` lists the processes under `traceforge verify` once, 4 s into a replay that cannot finish, and checks 500 ms after `traceforge` exits that none of them still runs. Once, under the full suite, one id (3672) was still listed. The test knew ids only, so which process it was, and whether it was even the same process, cannot be recovered.

**How `verify` stops a replay (read from the code).** On its time limit it runs `taskkill /PID <node> /T /F` (node is the Playwright runner, kept as a `Child`, so its own id cannot be reused while `verify` waits), then kills node and waits for node only. It does not wait for the runner's worker or the browser. The guarantee for those is the job object: `traceforge verify` puts itself in a kill-on-close job before it starts anything (`main.rs`), every process it starts inherits the job, breakaway is not allowed, and when `traceforge` exits Windows ends every process still in the job. `taskkill`'s exit status is not checked.

**What was wrong in the test (proven).** It identified a process by id alone, in two ways that Windows does not support:

1. An id is reused. Between the listing and the check (about 3 s, under a suite that starts and stops hundreds of processes) an id of the tree can be given to an unrelated new process, which then counts as "left running".
2. A process keeps its parent's id after the parent has ended. An unrelated older process whose dead parent had the id now held by one of the replay's processes is listed as that process's child, joins the tree, and is never killed by the replay.

The test now names a process by id **and** creation time, keeps out a "child" created before its parent, and lists each survivor with id, parent id and role (Playwright runner, worker, browser, GPU, renderer, utility, crashpad, console host).

**Which of these, or something else, caused the one failure: not established.** It did not recur in any run since (below), and the run that failed kept no names. Proven: the replay's own processes all go in every observed case. Hypothesis, the most likely: a false positive of kind 1 or 2. Not ruled out: a browser process still being torn down 500 ms after `traceforge` exited, on a loaded machine.

Answers to the questions asked, as far as the evidence goes:

| Question | Answer |
|---|---|
| Which process survived; its id and parent | Unknown: the failing run kept ids only (id 3672) |
| Direct replay process, descendant, shell or browser | Unknown for that run. Tree observed since: runner, worker, browser, crashpad, GPU, 2 utility, 3 renderers |
| Termination requested and acknowledged | Requested (`taskkill /T /F`, then `kill`); node's exit is awaited; `taskkill`'s own result is not checked |
| Race in tree enumeration | Yes, in the test (one listing, ids only): fixed. In `verify`, `taskkill /T` also walks ids at one moment; processes it misses are ended by the job when `traceforge` exits |
| Termination reliable on Windows | In every observed run: 0 survivors, 500 ms after exit, for the timeout stop, a normal end and a killed `traceforge`. Termination itself is asynchronous; `verify` does not wait for the grandchildren |
| Handles retained correctly | Node's handle is held until it is awaited. No handle is held on grandchildren, so their ids can be reused at once |
| Can a child escape | Not through the job (no breakaway). Only a process started on the replay's behalf by a system service would; none was seen |
| Shutdown ordering race | `verify` returns before the browser has gone; the job ends what is left when `traceforge` exits. As a library call without the CLI's job, only `taskkill` protects |
| Does 500 ms expose a cleanup defect | Not in any observed run. Unknown for the one failure |

**Not changed, a risk to know about.** `taskkill /T` follows parent ids. If it does not check creation times (Microsoft does not document either way), it could end an unrelated older process whose dead parent's id a replay process now holds. Never observed. The sound fix is to end the replay through a job object of its own instead of `taskkill`. That is a change to process management, not proven necessary, and left for your decision.

**Runs since the diagnostics were added (2026-11-18):** the test alone 2 times; the replay test file 5 times in a row (7 tests in parallel each time); the full workspace suite 3 times. The teardown test passed every time: 0 survivors. Foreign "children" and reused ids are printed only when output is shown (the 7 runs outside the workspace suite): 0 of each.

### A second failure found under load: the ambiguous-fixture case (test defect, fixed)

`reference_flow_replays_offline_and_is_verified` failed twice today under load at `replay.rs:278` (replay file run 5; workspace run 2). The replay was right: it refused the call and said "fits recorded calls 1, 12 … cannot be told apart". The test was wrong: it adds a twin fixture with id `count + 1` and then expected the text "1, 11", i.e. exactly 10 fixtures. How many fixtures a recording has depends on how many background polls it caught (10 or more), so whenever a recording caught one more poll the test failed. The check beside it (no fixture 1 or 11 served) had the same fixed 11 and would have missed fixture 12 being served. Both now use the twin's real id; the expected text is otherwise unchanged (`279bce1`).

**Bearing on the isolation failure of 2026-11-16.** That failure was recorded as "line 278, a backend counter was not 0, message lost". At the commits of that day before `d02f2d1`, line 278 is indeed the counter check. `d02f2d1` added ten lines above it, which made 278 this ambiguous-fixture check. If the run that failed already had those lines, it was this defect, not a counter. Which code that run used is not recorded, so this is a hypothesis. The isolation failure stays recorded as unexplained. Since then the counter check has passed in every run that reached it. In the two runs today that stopped at line 278 it was not reached.

### Priority 2: redaction speed

`one_body_with_thousands_of_new_tokens_is_fast` (one JSON body of 5,000 new 32-character hex tokens, limit 5 s) took 6.2 to 7.5 s on Day 5. Profiled on 2026-11-18, idle machine, debug build as the suite runs it, three rounds:

| Part | Before | After `fa70fda` |
|---|---|---|
| `body()` in all | 5.74 to 6.75 s | 0.66 to 0.75 s |
| per-string rules (`text_rules` × 5,000) | 5.27 to 5.71 s | 0.25 to 0.33 s |
| final hunt for known secrets (`scrub`) | 0.45 to 0.51 s | 0.44 to 0.58 s |
| placeholders (`ph` × 5,000) | 0.09 to 0.10 s | 0.09 to 0.12 s |
| 10 regexes cloned, then one match, × 5,000 | **5.56 to 5.77 s** | — |
| the same 10 regexes shared, one match, × 5,000 | 0.06 to 0.07 s | — |
| the test itself | 6.69 s, **failed** | 0.71 to 0.74 s, passed (3 runs) |

**Cause (proven): algorithmic, not the machine.** `text_rules` cloned its ten compiled regexes for every string, so that it could call `self` while matching. A cloned `Regex` starts with empty search caches and rebuilds them at its first match, so every string paid for building those caches again. That was 95% of the time. The slower machine only pushed an already slow path over the limit.

**Fix.** The compiled regexes are held in `Arc`s and shared; nothing else changed: same patterns, same order, same rules. Identical behaviour, checked two ways: all 57 `tf-redact` tests pass unchanged (adversarial, leak-rate and correctness tests included), and a 6,351-line corpus gave byte-identical output before and after. The corpus is 1,816 inputs (hex, UUID, base64url tokens of 12 to 43 characters, JWT, bearer, vendor tokens, URLs with credentials, `name=value` pairs, multipart, cookies) through text, JSON body, URL, header, multipart and set-cookie paths, then `finalize`: 4,042 placeholders, 1,711 secrets. The corpus and profiling tests were temporary and are not committed. Threshold unchanged.

### Priority 4: A13

Criterion, baseline (`9b05183`, tag `perf-baseline-day1`) and method unchanged. Five release invocations, 2026-11-18, CPU 0 to 3% before, 18 other `chrome.exe` processes running:

| Invocation | Baseline page load | Added (budget 10 ms) | Per API call (budget 2 ms) |
|---|---|---|---|
| 1 | 21.6 ms | **+10.6 ms** | +0.84 ms |
| 2 | 19.9 ms | **+11.4 ms** | +0.80 ms |
| 3 | 20.0 ms | **+12.4 ms** | +0.92 ms |
| 4 | 19.5 ms | **+12.8 ms** | +0.90 ms |
| 5 | 19.2 ms | **+12.2 ms** | +0.81 ms |

**A13 stays OPEN: failed 5 of 5 on page load; per-call overhead within budget every time.** The restart helped: +10.6 to +12.8 ms against +16.7 to +20.5 ms on 2026-11-16. But the page load *without* a recorder is still 19 to 22 ms against 9.7 ms on Day 1, so the machine is still not in its Day 1 state, and these are not valid acceptance runs either way. Not done: running the tagged baseline commit again today, and finding out what slows the machine.

### Tests on 2026-11-18

`cargo test --workspace --no-fail-fast`, three runs:

| Run | Passed | Failed | Ignored | Failure |
|---|---|---|---|---|
| 1 (code of `279bce1` without the twin-id fix) | 202 | 0 | 9 | — |
| 2 (same code) | 201 | 1 | 9 | `reference_flow_replays_offline_and_is_verified` at line 278: the ambiguous-fixture defect above, fixed in `279bce1` |
| **Final, at `279bce1`** | **202** | **0** | **9** | — |

Final run by crate: `tf-capture` 65 passed, 0 failed, 5 ignored; `tf-redact` 57, 0, 0; `tf-cli` 15, 0, 3 (replay tests 7, 0, 1; the ignored ones are the reference application run and the two A13 measurements); `tf-codegen` 21; `tf-store` 19, 0, 1; `tf-analyze` 16; `tf-model` 6; `tf-verify` 3. The ignored tests are the timing-sensitive and long ones marked "run alone", as before. The two re-confirm measurements are gone with the code.

Also run: the replay test file 5 times in a row (before the twin-id fix): 4 passed, 1 hit the ambiguous-fixture defect. The teardown test passed in all 5.

Reference application, alone, at `279bce1` (`cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`): 13 actions recorded, **4 verified and generated**, 12 fixtures expected, 0 served, 12 failed or unmatched, **0 connections to port 3001, 0 non-file requests to the frontend server**, replay `incomplete` (session `1795012470173-30880`). The same result as before, now the accepted one. Sign-in request: `ambiguous` between three actions, as before.

Remaining failures in the final run: none. Not reproduced and not explained: the teardown failure of 2026-11-17 and the isolation failure of 2026-11-16 (above). Existing expectations changed: none. Changed tests: the teardown test now identifies processes properly and checks two more ways a replay can end; the ambiguous-fixture case uses the twin's real id instead of assuming the fixture count.

### Can Day 5 be closed?

*(2026-11-18, later: closed as an engineering milestone with outstanding validation items, by the user's decision; see the top of this report.)*

**Not as complete.** Two of its goals are not met. The second application is recorded and diagnosed but not validated, and with option A it will not be on this design: 4 of 13, replay `incomplete`, so cross-origin replay is not validated. A13 is open. What remains is either decided (option A) or outside the code (the machine for A13). Whether Day 5 is closed with these as recorded limitations and open issues is your decision.

## Phase 1: second reference application

*(Rewritten 2026-11-17. The earlier text said "blocked"; the build and run were authorised on 2026-11-16.)*

**Application:** `cypress-io/cypress-realworld-app` at commit `0729f68`, in `reference/rwa` (git-ignored). React, Material UI, Formik, client-side routing. Frontend build served on port 3000 by `spikes/static.js`; Express API on port 3001, another origin, with cookies and CORS. The API needed the app's own mock-config step (`copy:mock:awsexports`) before it started. Nothing in the app was changed.

**Workflow recorded (real input events, 13 actions):** type user name, type password, sign in; open bank accounts; open the new-account form; type bank name, routing number, account number; save; go home; open the personal tab; open notifications; dismiss one notification. 13 API requests during recording.

**State with the committed code: not validated.** 4 of 13 actions get a verified locator, so 9 steps are not generated and the replay is `incomplete`. Isolation held in every run.

### Diagnosis: what happens to each action's target

Method: `TF_DIAG=1` on the reference run loads `crates/tf-cli/tests/diag.js` into the page's own world, apart from the recorder. It gives every node a number and writes down, around each action, whether the target is still the same node, whether it is still in the page, whether another node answers to the same `data-test` or `id`, and every page change in between, placed relative to the target. Four diagnostic runs, same picture each time.

**Proven for all 13 actions:**

- The locator check ahead of the action ran and succeeded every time. The recorder's own note on each failed action is "checked ahead, but the page changed since".
- At the moment of the action the target was the same node as when it was checked, in the page, and the only node with its `data-test` or `id`. React replaced no target before its action.

**Root cause 1: a page change that cannot affect the check throws the check away.** Material UI draws its press effect by inserting a `<span>` into the pressed element at mouse-down and changing that span's class at mouse-up. Mouse-up and click are dispatched back to back; no task of the recorder's can run between them. The recorder's rule is that any change anywhere in the page voids every check. So the check made while the pointer rested is void when the click arrives.

**Root cause 2: after the action it is too late.** The fallback checks the target in a task after the action. On this app the action's own effect has changed the page by then, in the same task as the click (React renders synchronously in the handler). The recorder's task also ran late: 10 to 40 ms after the action, after the sign-in response had been handled.

| # | Action | Check ahead lost to | After the action |
|---|---|---|---|
| 1 | fill user name | not lost | (verified before) |
| 2 | fill password | press effect of the Sign In button (the field's change event fires at that press); a style rule added | target removed (sign-in left the page) or page changed |
| 3 | click Sign In | its own press effect | target removed before the recorder's task ran |
| 4 | click bank accounts link | its own press effect | target untouched; the page content next to it was replaced |
| 5 | click new account | its own press effect | target removed inside its own click handlers |
| 6, 7 | fill bank name, routing number | not lost (next press was on a plain field) | (verified before) |
| 8 | fill account number | press effect of the Save button | target removed |
| 9 | click Save | its own press effect | target removed |
| 10 | click home link | its own press effect | target untouched; content replaced |
| 11 | click personal tab | its own press effect | target's own attributes changed (`class`, `tabindex`, `aria-selected`) |
| 12 | click notifications | its own press effect | target untouched; content replaced |
| 13 | click dismiss | its own press effect | nothing changed before the recorder's task: verified after the action |

Counted by cause: root cause 1 hit 10 of 13 actions (all 8 clicks, 2 fills). Of those 10, the after-the-action check could rescue 1.

**Ruled out by the evidence:** React replacing the target; dialog portals; generated class names (no locator used one); missing pointer or focus signal; gaps in what the observer sees.

**One oddity, harmless here:** Material UI icons carry `data-testid` (`NotificationsIcon`), which the recorder treats as actionable. The engine still resolved the click to the link around the icon.

### Fixed (small, separate from the locator question)

1. **A label joined to a short id was treated as a secret** (`80cf265`). `notification-mark-read-8NnQy36xaMtB` is 35 characters with letters and digits, so the look-alone rule redacted it and blocked action 13. It is a record id of the app: the same 12 characters stand unredacted in the request URL `/notifications/8NnQy36xaMtB`, because 12 is under the 20-character threshold. Rule now: lowercase words at the front of a candidate are set aside before it is judged, unless they name something sensitive (`api-key-`, `auth_token_`, ...). Tests: five harmless ids stay; ten secrets are still redacted, including a long random part behind words, sensitive words, a UUID, vendor tokens. Measured cost: random base64url tokens of 24 characters, 1.54% not redacted against 1.28% that have no digit (the known gap); 32 and 43 characters, no difference. **Narrowed, stated as a test:** a random part under 20 characters behind neutral words (`myapp-live-` + 16 characters) is no longer caught; alone it never was.
2. **`Access-Control-Allow-Credentials: true` was redacted** (`ebd78c7`), because the header's name contains "credential". The recorded response then carried `{{secret:1}}` in that header, the browser refused it at replay, and the page never saw its sign-in answer. This is the one cross-origin defect found. The header is now judged by its value like any other text.
3. **Recorder profile, reviewed** (`80cf265`). The password-manager setting is one file in the recorder's own throwaway profile, written before Chrome starts. Test `the_throwaway_profile_has_no_password_manager_and_nothing_else_is_changed`: the file holds exactly three settings; Chrome's command line names that directory as its profile; Chrome keeps the settings; Safe Browsing is not switched off; no flag that weakens web security, the sandbox, certificates or site isolation is passed. One thing to know: Chrome's breached-password warning is one of the three, off inside that profile only.

### Sign-in request: ambiguous, and it stays ambiguous

Proven: the two form submissions (sign-in, save account) are the two requests without dispatch evidence. The page stops its `submit` event before it returns to `window` (Formik does this), so the recorder never sees that dispatch end, and by its own rule drops evidence from a dispatch that did not end cleanly. The sign-in request is issued about 20 ms after the submit event, from promise continuations. Timing then leaves three candidates (two fills and the click), and the recorder says so.

Not changed. No evidence available today excludes the other two actions without a clock. An end-of-dispatch signal that does not depend on the event returning to `window` would be needed; I know of none that is sound. Effect on replay: the step does not wait for that response by name; the next step waits for its element. The replay under the experiment below passed that way.

### Window size

Not recorded. The recorder's headless window is smaller than Playwright's default 1280 by 720, and below that width this app folds its side menu away, so a recording and its replay see different pages. The reference run sets 1280 by 720 by hand. Recording the size and writing it into the generated config is a small model change, kept apart from the locator question and not done.

### Experiment (not committed): re-confirm on change

To measure the proposal below before asking for it, I applied it to a working copy, ran the reference flow three times and reverted. The change is saved outside the repository; the tree holds none of it.

What it does: when the page changes, the two elements the next action is likely to land on (under the pointer, in focus) are checked again at once with the selectors already generated for them. Same engine, same rule (exactly one match, and it is the target). An entry that still holds stays; all others are dropped as today.

| Run (session) | Verified locators | Generated | Fixtures served | Failed or unmatched | Connections to 3001 | Non-file requests to the frontend server | Status |
|---|---|---|---|---|---|---|---|
| `1794886044873-32004` | 13 of 13 | 13 | 12 of 12 | 0 | 0 | 0 | `passed` |
| `1794886095945-33492` | 13 of 13 | 13 | 12 of 12 | 0 | 0 | 0 | `passed` |
| `1794886137331-34708` | 13 of 13 | 13 | 12 of 12 | 0 | 0 | 0 | `passed` |

Cost measured in the page: 57 page-change batches per run, 63 or 64 re-checks, 43 ms in total over a 17-second session, **largest single batch 2.2 to 2.3 ms** (one or two batches per run above 2 ms). Every re-check held (0 dropped).

**This is evidence for a proposal, not validation.** The committed code gives:

| Run (session) | Verified locators | Generated | Fixtures served | Failed or unmatched | Connections to 3001 | Non-file requests to the frontend server | Status |
|---|---|---|---|---|---|---|---|
| `1794884690998-14964` (before the id fix) | 3 of 13 | 3 | 0 | 12 | 0 | 0 | `incomplete` |
| `1794885260148-2616`, `1794885343497-15640`, `1794885433521-12092` (diagnostic) | 4 of 13 | 4 | 0 | 12 | 0 | 0 | `incomplete` |
| `1794886184359-35368` (final, no diagnostics) | 4 of 13 | 4 | 0 | 12 | 0 | 0 | `incomplete` |

What the three passing experimental replays did exercise, with the API stopped: fixtures matched by full URL on the other origin; credentialed cross-origin requests answered from the recording (preflights never reach the helper; Playwright answers them when it fulfils the request); client-side route changes; lists re-rendered from recorded data; 13 of 13 targets proven to be the recorded element. Avatars from `api.dicebear.com` were blocked, as designed.

## Architecture review: locator verification on React applications (2026-11-17)

Implementation is stopped here. The points below are for your decision.

**1. Root causes (proven).** As above: (1) any page change voids every check, and Material UI changes the pressed element between press and click; (2) the check after the action sees the page after the action's own effect. Neither is about identifying the wrong element: in all 13 cases the element was right and uniquely identifiable at the moment of the action.

**2. Evidence.** Four diagnostic runs and five plain runs on the reference application, tables above. Reproduce: `TF_DIAG=1 cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`.

**3. Why tuning is not enough (proven).** The rest time, the quiet time and the retry count all schedule tasks. No task runs between mouse-up and click, or between mouse-down and the blur that reports a fill. A fix must either check again inside that window, or decide that a change does not matter.

**4. Proposal: re-confirm on change.** Keep everything. Add one step: when the observer reports a change, re-check the pointer's and the focus's element at once, with their already generated selectors, by engine query. Keep the entry only if the query returns exactly that element. The rule in A30 is unchanged word for word: a locator is verified only if the page did not change between the check and the action. The check is simply repeated right after each change.

**5. Comparison.**

| | Today | Re-confirm on change (proposed) | Check inside the click handler | Decide which changes matter |
|---|---|---|---|---|
| What makes a locator verified | engine check, no change since | the same | the same, at the action itself | engine check, no *relevant* change since |
| New reasoning about safety | — | none | none | a proof per selector kind; easy to get wrong |
| Engine work in the recorder's event handlers (A29) | none | none | yes; conflicts with the Day 2 decision | none |
| Engine work on the page's thread outside the recorder's tasks | none | yes: a query in the observer's callback, per change batch | yes | none |
| Reference app | 4 of 13 | 13 of 13 (measured) | not measured | at most 11 of 13 (the two fills use role selectors) |

**6. Expected improvement and possible regressions.** Measured improvement: 4 to 13 of 13 on this app. Hypothesis: similar on other apps that redraw on press or on every keystroke. Regressions to expect: (a) page-thread time per change batch. Measured 2.3 ms at worst on this small app; **not measured on the 300-row and 3,000-row pages**, where a role query will cost more. The observer callback runs inside the page's own event handling, so this is the same kind of cost the Day 2 decision moved out of the handlers, though smaller (a query, not a generation). (b) The experiment also walked the page for shadow roots on every batch; that walk needs a cheaper form. (c) A13 cannot be checked on this machine as it is.

**7. Compatibility.** No change to the session format, the model, stored sessions or generated tests. Results still say `before_action`.

**8. Migration.** None.

**9. Tests needed before it is called safe.** A fixture page that behaves like Material UI (child inserted on press, class changed on release, page redrawn in the click handler): verified. Adversarial pages, each must stay unresolved: a second element matching the selector appears between check and action; the target's name or attribute changes so the selector no longer finds it; the target is replaced by a look-alike node; a change inside a shadow root; a style rule that hides or shows a match. All existing locator, mutation and resolver tests unchanged. Cost per batch on 50, 300 and 3,000 rows, with a limit agreed first. Three reference runs, then replay.

**10. Stages.** (1) Cost measurement only, behind a test switch, on the look-alike-row pages; agree a per-batch limit. (2) Re-confirm for structure-only selectors (CSS, the cheap kind): covers the 8 clicks here. (3) Role and text selectors if stage 1's numbers allow, else skip a re-check whose last cost was over the limit and leave the action unresolved: covers the 2 fills. (4) Adversarial tests. (5) Reference app three times, cross-origin replay declared validated or not. Separate small items: window size in the recording; an honest end-of-dispatch for stopped `submit` events.

**Decision needed:** approve re-confirm on change (all stages, or stages 1 and 2 first), choose another column of the table, or accept 4 of 13 on Material UI apps as a stated limitation.

**Decision (2026-11-17):** stage 1 approved. Stage 2 only if the measurements meet a budget documented beforehand; if not, stop and report. Then: full workspace suite, the reference flow three times, backend isolation evidence and updated cost figures before anything further. A targeted change to the existing design, not a redesign.

## Stage 1: budget for re-confirm on change (written before measuring)

**What is measured.** One *batch* is one call of the recorder's MutationObserver callback in which at least one element under the pointer or in focus had a check ahead to protect. Its cost is everything re-confirm adds to that call on the page's thread: watching the shadow roots that arrived with the change, the engine queries, and the bookkeeping. Timed in the page with `performance.now()`, every batch kept.

**Budget for stage 2.** Every batch under **2 ms**, the maximum over all batches, not a median. Same figure and same rule as A29 for the recorder's own handlers, because this work runs on the same thread at nearly the same moment (inside the page's own event handling, at its next microtask checkpoint). Required on the pages of 50, 300 and 3,000 look-alike rows, for the selector kind stage 2 re-checks (structure-only: no `internal:` engine), in three situations:

1. a row's button under the pointer gets a child inserted, its class changed, the child removed (what Material UI does on press and release), twenty times over, so one check is re-confirmed again and again against every look-alike row;
2. a button outside the table rests under the pointer while the whole table is drawn again (the most nodes a batch can bring, all walked for shadow roots).

If any batch in situation 1 or 2 is at or over 2 ms, the budget is not met and stage 2 is not implemented.

**Measured but not budgeted (stage 3 information).** Role and text selectors (`getByRole(... { name })`), re-checked on the same pages in a mode that records the cost and changes no outcome.

## Stage 1: result. Budget not met; stage 2 not implemented

The re-check was added to the recorder behind a switch that only tests set (`globalThis.__tfReconfirm` in the recorder's isolated world), **default `off`**. With it off the recorder behaves as before: `cargo test -p tf-capture`, 65 passed, 0 failed, 7 ignored (two of those are the new measurements). Two runs, same machine, headless Chrome 157:

| Page | Situation | Run 1: median / max per batch | Run 2: median / max per batch | Under 2 ms? |
|---|---|---|---|---|
| 50 rows | row button pressed 20 times (60 batches) | 0.30 / 0.60 ms | 0.30 / 0.70 ms | yes |
| 50 rows | table drawn again under a resting pointer (10 batches) | 0.40 / 0.50 ms | 0.30 / 0.50 ms | yes |
| 300 rows | row button pressed 20 times | 1.20 / **2.00 ms** | 1.10 / **2.00 ms** | **no** (at the limit) |
| 300 rows | table drawn again | 1.20 / **2.00 ms** | 1.20 / 1.80 ms | **no** in run 1 |
| 3,000 rows | row button pressed 20 times | **26.7 / 42.1 ms** | **26.0 / 35.7 ms** | **no**, 13 to 21 times over |
| 3,000 rows | table drawn again | **11.0 / 24.2 ms** | **10.6 / 22.7 ms** | **no** |
| 50 rows | role selector (information) | 2.6 / 3.7 ms | 2.6 / 2.8 ms | — |
| 300 rows | role selector (information) | 18.8 / 22.9 ms | 14.7 / 21.0 ms | — |
| 3,000 rows | role selector (information) | 715 / 738 ms | 725 / 835 ms | — |

`performance.now()` in the page has 0.1 ms resolution; 2.00 ms counts as over under the rule written beforehand ("at or over").

What the measurement also showed, true at every size: every re-check held (the target was still the one match), and the real click after twenty "presses" was verified before the action with that row's own locator (`tr:nth-child(1501) > td:nth-child(2) > button` on 3,000 rows). So the re-check works; it costs too much on large pages.

**Where the time goes (proven in part).** The engine's query, not the shadow-root walk. On 3,000 rows a batch that brings the whole table (walked in full) costs less than a batch that adds one `<span>` to a button but re-checks a longer selector. Hypothesis, not tested: the engine evaluates CSS itself, over the whole document, so that it can look inside open shadow roots; the browser's own `querySelectorAll` would be far cheaper but is not the matcher a generated test runs, so using it would need its own safety argument. Not tried: that would be a workaround of the kind you ruled out.

**Stopped here, as agreed.** Re-confirm stays off. With the committed code the reference application stays at 4 of 13 verified locators and its replay at `incomplete`. Cross-origin replay is not validated.

**Options for your decision (none started):**

- **A. Accept the limitation.** On pages that redraw the pressed element (Material UI and similar), most actions are `unresolved`. Nothing wrong is ever generated; the user sees which actions lack a locator.
- **B. Re-confirm only where it is cheap, decided before the change.** When the resolver makes a check ahead (in its own task, outside every handler), it also times one query of the selector. The callback re-checks only entries whose query was well under the budget; every other entry is dropped as today. Safety rule unchanged, and the fallback is today's behaviour. Not measured: how well one timed query predicts the next. On 300 rows the same query varied from 1.1 to 2.0 ms, so a margin is needed and an occasional batch over 2 ms is possible. The cost on the reference application itself also needs measuring again with the cheaper shadow-root walk. It would go through the same steps: budget first, then measurement, then your approval.
- **C. Change the budget.** That is your call. I do not recommend it without a reason beyond making the numbers pass.

**Decided 2026-11-18: option A.** B and C are not authorised. The code was removed (`6da1ade`); see "Day 5 closure".

Reproduce: `cargo test -p tf-capture --test reconfirm -- --ignored --nocapture --test-threads 1`.

Full workspace suite afterwards: 200 passed, 2 failed, 11 ignored. One failure is the known `tf-redact` timing test. The other is new and unexplained: in `waits_are_bounded_and_a_stuck_replay_is_stopped_with_its_processes`, one process of a stopped replay was still alive 500 ms after the stop. The test alone then passed 3 of 3. The replay stage runs no recorder code, so this change is an unlikely cause, but that is not proven. The test does not record which process it was; that is the first thing to add if it happens again.

## Phase 2: what can leave a replay

Audit of Day 4's helper, then the change.

| Way out | Day 4 | Day 5 |
|---|---|---|
| fetch / XHR | Answered from fixtures or refused | Same |
| `<img>`, `<script>`, `<link>`, frame, navigation to an API path | **Passed to the base URL** | Refused if the path is under a first path segment the recording shows used by API calls, unless that exact path was one of the application's files when recorded |
| EventSource | **Passed to the base URL** | Refused: server-sent events are not recorded |
| `sendBeacon` | Refused (not GET) | Refused, named as a beacon |
| Form POST | Refused | Same |
| WebSocket | Closed and reported | Same, on the whole context |
| Window or tab opened by the page | **Not intercepted at all** | Intercepted (routing moved from the page to the browser context) and reported as unsupported |
| Worker | Not tested | Intercepted; tested |
| Service worker | Blocked by configuration | Same; tested: the worker script is never fetched |
| Other origins | Blocked, listed | Same |
| Redirect answered by the frontend server | **Followed by the browser with no check** | Each hop fetched and checked first; refused if it leaves the origin or lands on an API path |
| Redirect answered to an API call in the recording | Not replayed | Same |

Rules, in order, for a request that is not fetch/XHR:

1. EventSource, beacon, WebSocket: refused wherever they point.
2. Another origin: blocked and listed.
3. Not GET: refused.
4. Path under an API root of the recording and not a recorded frontend file: refused.
5. Otherwise fetched from the base URL one hop at a time and handed to the page. Listed, with a note if the recording never saw it.

The generated test now carries the list of the application's own file paths as recorded (`const frontend = [...]`).

Legitimate files are not blocked: a script and an image the recording never saw, and a redirect to a file, all pass and are listed as "not seen in the recording".

Diagnostics show method, path, parameter names and resource type. Parameter values are elided.

### Evidence

`api_traffic_has_no_way_out_of_a_replay`: one recording, then the page tries each way on load, one replay each. The file server counts every `/api/` request it receives, whatever made it.

| Tried | Result | API requests received |
|---|---|---|
| image, script, stylesheet, frame, navigation to `/api/...` | refused (`api_like`) | 0 |
| EventSource, beacon | refused (`unsupported`) | 0 |
| form POST | refused (`unexpected`) | 0 |
| WebSocket | refused (`websocket`) | 0 |
| fetch from a worker | refused (`unmatched`) | 0 |
| `window.open('/api/...')` | refused, and reported as another window | 0 |
| fetch to the same server under another origin | refused (`unmatched`) | 0 |
| redirect to an API path, redirect to another origin | refused (`redirect`) | 0 |
| page calling the API every 3 ms through test teardown | refused (`unmatched`) | 0 |
| service worker, then a fetch | refused (`unmatched`); worker script never fetched | 0 |
| image from another origin | blocked, listed; replay passes | 0 |
| new script and image; redirect to a file | fetched, listed; replay passes | 0 |

19 cases, every one with 0.

### One unexplained failure

In one full workspace run, `reference_flow_replays_offline_and_is_verified` failed at its last isolation check (`replay.rs:278`: both counters must be 0 after the tampered replays). My output filter dropped the message, so I do not know which counter it was or what the request was. *(2026-11-18: possibly a different assertion; see "A second failure found under load" in the closure.)*

- Not reproduced: 13 later runs of that test passed (alone, the replay file 8 times, all `tf-cli` tests 3 times, the final workspace run).
- Tested and ruled out: a polling page slipping a request out during teardown (0 in 4 runs at one request per 3 ms).
- Not ruled out: another process connecting to the trap's port (the trap counts any TCP connection).
- Both counters now record what hit them: the trap keeps the first bytes of each connection, the file server keeps the last API request with its user agent and referer. The next failure will say what it was.

Until it is explained, the claim "no API request reaches a backend" stands at 13 of 14 runs of that test, not at every run.

### Remaining gap

A non-fetch GET to an API path is refused only if the recording shows a fetch/XHR call under the same first path segment. An app whose only use of `/thumbs/...` is `<img>` tags served by its API would have those requests passed to the base URL. They are listed in the report. Not built: a way for the user to declare API prefixes.

## Phase 3: SQLite backend

`tf_store::sqlite::SqliteStore`. `SessionStore` and `SessionSink` are unchanged. The file backend stays.

- **Schema v1:** `sessions(id, state)` and `records(session_id, n, json)`. State is `partial` or `final`.
- **Finalisation, recovery, deletion:** one transaction each. A reader sees before or after. A killed process leaves the session as it was.
- **Shared logic:** attribution, settling pending actions, the final redaction pass and the recovery rebuild moved into one module (`steps.rs`) used by both backends. The file backend's 10 tests pass unchanged.
- **Migrations:** numbered by `PRAGMA user_version`, applied in one transaction. A database from a newer version is refused by name and left untouched. A migration that fails changes nothing.
- **Concurrency:** WAL mode; each sink and each call has its own connection; writers wait up to 5 s. A second session under an existing id is refused.
- **Scrubbed text leaves the file:** `secure_delete` plus emptying the write-ahead log after each scrub. Tested on the bytes of the database, its log and its index, not on query results.
- **Files into the database:** `tf_store::copy(from, to, id)` uses the contract only.

| Test | Result |
|---|---|
| `contract::check` against SQLite | passes (the same function the file backend passes) |
| Same recording through both backends | sessions equal |
| File session copied in, and back out | equal both ways; an existing session is not overwritten |
| Secret stored before it was named | in the database bytes before the scrub, absent after; same after finalisation; discarded session's bytes gone |
| Writer process killed with `abort()` mid-recording | finalised session intact; interrupted one quarantined, then recovered with all 500 records plus the two recovery records |
| Damaged row; abandoned finalisation | row dropped at finalisation; abandoned transaction publishes nothing and removes nothing |
| Migrations | fresh database at version 1; later version adds a column and keeps rows; newer database refused, bytes unchanged; failed migration rolled back |
| 4 writers and a reader at once | 300 records each, in order, none mixed; reader always sees the finished session whole |
| 5,000 records of 4 KB | loaded in order |
| Generator on a session from each backend | byte-identical output |

**Not done:** the CLI still records to files. `record` already talks to storage through the trait, but `generate`, `recover` and `discard` take a session directory. Switching needs a decision on how a session in a database is named on the command line.

### Cost against the file backend

Release build, 2 KB records, today's machine (see Phase 4 for its state).

| Records | Append, file | Append, SQLite | Finalise, file | Finalise, SQLite | Load, file | Load, SQLite | Size, file | Size, SQLite |
|---|---|---|---|---|---|---|---|---|
| 100 | 1.5 ms | 12.7 ms | 48 ms | 20 ms | 42 ms | 15 ms | 0.2 MB | 0.5 MB |
| 1,000 | 10 ms | 169 ms | 64 ms | 119 ms | 21 ms | 31 ms | 2.4 MB | 4.7 MB |
| 10,000 | 142 ms | 1,939 ms | 448 ms | 1,417 ms | 130 ms | 254 ms | 23.8 MB | 46.8 MB |
| 50,000 | 676 ms | 11,358 ms | 2,486 ms | 8,315 ms | 688 ms | 1,291 ms | 119 MB | 234 MB |

SQLite is slower and larger: about 0.2 ms per appended record against 0.014 ms, three times the finalisation time, twice the disk space (finalisation rewrites every row and the freed pages are not reclaimed). Nothing was tuned. Candidates if it matters: batched commits while recording, `VACUUM` after finalisation.

## Phase 4: A13

Criterion unchanged: at most +10 ms median page load and +2 ms per API call; accepted only after ten consecutive valid idle invocations. Baseline unchanged (`9b05183`, tag `perf-baseline-day1`).

| Run | CPU load | Baseline page load | Added | Per call |
|---|---|---|---|---|
| Current code, 5 invocations | 0 to 2% | 20.0 to 22.5 ms | **+16.7, +20.5, +19.2, +18.3, +18.3 ms: failed 5 of 5** | +0.95 to +1.21 ms |
| Tagged Day 1 baseline commit, 3 invocations, same hour | idle | 19.8 to 21.3 ms | +18.3, +15.2, +16.8 ms: failed 3 of 3 | +1.06 to +1.15 ms |
| Day 1 record, for comparison | 0 to 6% | 9.7 to 9.8 ms | +8.6 to +10.4 ms | +0.38 to +0.53 ms |

- The page load without any recorder takes twice as long today as on Day 1. The commit that passed 7 of 8 on Day 1 fails 3 of 3 today.
- The recorder code has not changed since Day 3 (`git diff` on `tf-capture` shows test helpers only).
- So today's figures say the machine is slower, not that the recorder regressed. They are not valid acceptance runs either way.
- Other signs of the same state: replay startup 2.2 s against 0.9 s this morning; an unchanged redaction timing test now takes 6.2 to 6.6 s against its 5 s limit.
- The test's "idle" check reads CPU load only, and that read 0 to 2%. It does not detect this state. I did not change the test.

**A13 stays OPEN.** Ten consecutive valid idle runs were not obtained. Cause of the slowdown not found (power plan reads "Turbo", on mains power, Chrome 157 as before).

## Tests

`cargo test --workspace --no-fail-fast`, final run: **196 passed, 1 failed, 8 ignored.** An earlier run the same day: 195 passed, 2 failed.

| Failure | Cause |
|---|---|
| `tf-redact: one_body_with_thousands_of_new_tokens_is_fast` (both runs) | 6.2 to 6.6 s against a 5 s limit, also 3 of 3 reruns. Code unchanged since Day 3; it passed in every Day 4 run. Not changed, not relaxed |
| `tf-cli: reference_flow_replays_offline_and_is_verified` (earlier run only) | The unexplained isolation failure above. Passed in the final run and 12 others |

New tests: 9 in `tf-store` (1 more ignored: the cost measurement), 1 in `tf-codegen`, 1 in `tf-cli` (19 cases).

Existing expectations changed: none. The Day 4 replay tests pass with the stricter policy as they were written, apart from added diagnostic text in three assertion messages.

### Suite on 2026-11-17 (after `80cf265`)

`cargo test --workspace --no-fail-fast`: **200 passed, 1 failed, 9 ignored.** The failure is the same timing test (6.2 to 7.5 s against 5 s; 6.2 s with and without today's change). The isolation check passed. New: 3 tests in `tf-redact` (a 4th, the CORS flag, was added after this run and passes alone), 1 in `tf-capture`. Existing expectations changed: none. The suite was not rerun after `ebd78c7` (a one-line header rule).

## Known limitations

1. Everything in DAY4.md still holds, except its limitation 2 (non-fetch API GETs), which is now narrowed to the gap described under Phase 2.
2. Second application: recorded and diagnosed, **not validated**. 4 of 13 actions verified; accepted as a limitation (option A, 2026-11-18). On pages that change the pressed element (Material UI and the like) most actions are `unresolved`.
3. The isolation check failed once without explanation (2026-11-16); possibly a test defect since fixed, not proven. A teardown check failed once (2026-11-17); not reproduced, cause not established.
4. SQLite is not used by the CLI and is slower than files.
5. A13 open; the machine is still slower than on Day 1 after a restart.
6. `reference/rwa` (about 1 GB with dependencies) is on disk, git-ignored, used only by the ignored reference application test.
7. `verify` ends a stuck replay with `taskkill /T`, which follows parent ids; the job object is the guarantee. A job of its own for the replay would be sounder (closure, Priority 1).
8. Sign-in attribution on the reference application stays `ambiguous`; window size is not recorded.

## Needed from you

1. ~~Whether Day 5 is closed~~ Decided 2026-11-18: closed with outstanding validation items.
2. A13: a restart did not bring the machine back to its Day 1 speed. Either find what slows it, or decide how A13 is to be judged on this machine; the criterion is unchanged until you decide.
3. Whether `verify` should end a replay through a job object of its own instead of `taskkill /T` (not proven necessary; needs an architecture and security review first).
4. How a session in a database is named on the command line, before the CLI switches.

## Reproduce

```
cargo test -p tf-cli --test replay api_traffic -- --nocapture
cargo test -p tf-store
cargo test -p tf-store --release storage_cost -- --ignored --nocapture
cargo test -p tf-codegen the_storage_backend
cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture
cargo test -p tf-cli --test replay waits_are_bounded -- --nocapture
cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture
cargo test --workspace --no-fail-fast
```
