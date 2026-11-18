# TraceForge — Day 6 Report: Stability, Validation & Release Readiness

Date: 2026-11-18. Branch `development`. Day 5 closure checkpoint `46f50f9` is preserved (an ancestor of every Day 6 commit); Day 5's reports are not edited.

## 1. Starting state

| | |
|---|---|
| Branch, HEAD | `development`, `46f50f9`, working tree clean |
| `46f50f9` an ancestor of HEAD | yes |
| Reference application | `reference/rwa` at `0729f68`; its `data/database.json` held the previous run's changes (one bank account added, one notification read). Harmless: the reference test copies `database-seed.json` over it before every run |
| Machine | Windows 11 Pro, AMD Ryzen AI 9 HX 370, 32 GB; Chrome **158.0.8127.36** (updated itself at 08:35 today; Day 1 ran on 157.0.8103.52); Node 24.20.0; Playwright 1.65.1 |
| Suite at `46f50f9` | `cargo test --workspace --no-fail-fast`: **201 passed, 1 failed, 9 ignored**. The failure: `reference_flow_replays_offline_and_is_verified` at line 282, a test defect (section 6, bug 1) |

## 2. Objectives and results

| # | Objective | Status | Evidence in one line |
|---|---|---|---|
| 1 | Independent reference-app validation | **COMPLETED** (as evidence; not as a supported workflow) | 3 recordings identical action for action: 4 of 13 verified, 9 unresolved with reasons, 12 of 12 requests with complete fixtures; generated replay `incomplete`, stops at step 2, so 0 served; with the 9 steps written by hand, 12 of 12 served; 0 connections to the stopped API in 6 replays |
| 2 | A13 | **BLOCKED** (outcome B: stays OPEN) | The Day 1 commit that defined acceptance now fails the same way (+12.8 to +17.5 ms) as the current code (+13.3 to +14.3 ms): the machine changed, not the recorder. Cause not identified. No ten-run acceptance attempted |
| 3 | Windows process-tree safety | **PARTIALLY COMPLETED** | Lifecycle mapped; normal end, timeout stop and external kill tested (0 leftovers). Whether `taskkill /T` follows a recycled parent id could not be tested (no id reuse in 1,000 attempts); 13 such ids exist on this machine now. Job-object proposal below, not implemented |
| 4 | Viewport consistency | **COMPLETED** (recommendation: useful but deferrable) | Recorder default 758×482, replay 1280×720; on the reference app no difference at those sizes, the target disappears below 600 px; failure is safe |
| 5 | Async request attribution | **COMPLETED** (no reliable improvement; limitation kept) | The sign-in request is issued after the submit's dispatch and later tasks (Day 5 measurement): no dispatch-based signal can claim it, and no sound causal signal is available cheaply |

Fixed on the way (section 6): two report-accuracy bugs (a false "other origin" warning; two different counts under one label) and one more fixture-count assumption in a replay test.

## 3. Priority 1: the independent reference application

### Setup, as reproduced

The steps, from the application's own scripts (Day 5 named the application, commit, ports and the mock-config step, but gave no command list):

1. `git clone https://github.com/cypress-io/cypress-realworld-app reference/rwa` and `git checkout 0729f68` (`reference/` is git-ignored).
2. Dependencies with Yarn 1 from the repository's `yarn.lock` (the app declares `yarn@1.22.22` and Node `^22 || ^24`). **Not re-verified today:** Yarn is not on this machine's `PATH` now, the command used on 2026-11-16 was not recorded (`node_modules/.yarn-integrity` is dated 2026-11-16 18:13), and the install downloads about 1 GB.
3. `copy:mock:awsexports` (`scripts/mock-aws-exports.js` to `src/aws-exports.js`; present).
4. Build: `vite build`. **Verified today:** `node node_modules/vite/bin/vite.js build --outDir <temp>` gives `index.html`, `assets/index-B5AfgDeN.js` and `assets/index-CxkBLAM7.css` byte-identical to the build in `reference/rwa/build` (only the source map differs; replay never fetches it).
5. Run: `cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`. The test re-seeds the database, starts the API (`ts-node backend/app.ts`, port 3001) and `spikes/static.js` serving `build/` on port 3000, records, stops the API, puts a listener on 3001, generates, verifies.

### Three recordings (sessions `1795014685649-42788`, `1795014791129-19780`, `1795015027035-25412`)

Identical in all three, action for action:

| # | Action | Result | Reason (from the recorder) |
|---|---|---|---|
| 1 | fill username | verified before the action, `getByRole('textbox', { name: 'Username' })` | |
| 2 | fill password | unresolved | the target was removed before it could be verified |
| 3 | click sign in | unresolved | the target was removed before it could be verified |
| 4 | click Bank Accounts (side menu) | unresolved | the page changed before the target could be verified |
| 5 | click Create | unresolved | the target was removed before it could be verified |
| 6 | fill bank name | verified before, `getByRole('textbox', { name: 'Bank Name' })` | |
| 7 | fill routing number | verified before, `getByRole('textbox', { name: 'Routing Number' })` | |
| 8 | fill account number | unresolved | the target was removed before it could be verified |
| 9 | click Save | unresolved | the target was removed before it could be verified |
| 10 | click Home | unresolved | the page changed before the target could be verified |
| 11 | click Mine tab | unresolved | the page changed before the target could be verified |
| 12 | click notifications | unresolved | the page changed before the target could be verified |
| 13 | click Dismiss | verified **after** the action, `locator('[data-test="notification-mark-read-8NnQy36xaMtB"]')` | |

4 of 13 verified; 9 unresolved, each with its reason. These are the Day 5 root causes (Material UI changes the pressed element; the page redraws inside the handler); option A accepts them. No locator was reported verified that did not prove itself: at replay, 4 of 4 executed generated steps proved their target is the recorded element (tag, attributes, text, position).

### Every API request

The API's own log has 13 lines per run: **1** is the test's readiness probe (`GET /checkAuth`, 401, before recording starts); **12** are the page's requests, and they are the 12 fixtures. The page's 4 CORS preflights (`OPTIONS`) do not reach the API's logger; the recorder saw them and marks them not recorded. Two of the 12 the API logged as `304`; the recorder holds them as the `200` with the body the page received from its cache. **No fixture is missing a body or marked unavailable.**

| Fixture | Call | Attribution | Waited for by |
|---|---|---|---|
| 1 | `POST /login` | ambiguous (actions 1, 2, 3) | — |
| 2, 3, 4 | `GET /notifications`, `POST /graphql`, `GET /transactions/public` (after sign-in) | ambiguous (1, 2, 3) | — |
| 5 | `POST /graphql` | action 4 | step 4 |
| 6, 7 | `POST /graphql` ×2 (bank account saved) | ambiguous (1 to 9) | — |
| 8, 9, 10 | `GET /transactions/public`, `/transactions`, `/notifications` | actions 10, 11, 12 | steps 10, 11, 12 |
| 11 | `PATCH /notifications/8NnQy36xaMtB` | action 13 | step 13 |
| 12 | `GET /notifications` (after the dismiss) | ambiguous | — |

### Why 0 fixtures were served

Because of the locators, and nothing else. Step 2 has no verified locator, so the generated test fails there on purpose (`notGenerated`), after step 1; the first API call belongs to step 3. The replay report says exactly that: 9 gaps, each naming its locator reason; all 12 missing fixtures "the replay stopped before this call was made"; 0 unexpected requests; the frontend loaded (`/`, the JS and the CSS from the base URL).

To test whether anything else would stop it, the reference test now also runs a **diagnostic replay** (committed, clearly marked, not TraceForge output): the generated test with its 9 unresolved steps written by hand, as a person finishing the test would, using the selectors the test recorded with and no element evidence; the 4 generated steps unchanged. API still stopped:

| | Generated test | Diagnostic: unresolved steps written by hand |
|---|---|---|
| Steps executed | 1 of 13 | 13 of 13 (4 TraceForge's, 9 by hand) |
| Fixtures served | 0 of 12 | **12 of 12** (2 runs) |
| Unexpected or unmatched requests | 0 | 0 |
| Targets proven to be the recorded element | 1 of 1 | 4 of 4 (the hand-written steps carry no evidence and are not counted) |
| Verdict | `incomplete` | `incomplete` (9 steps are not TraceForge's) |
| Connections to port 3001 | 0 | 0 |
| Non-file requests to the file server | 0 | 0 |

So request matching, fixtures and the frontend environment work on this application with the committed code: credentialed cross-origin calls matched by full URL and answered from the recording, client-side routing, lists drawn from recorded data. **Classification:** locator verification failures 9; request matching failures 0; missing response fixtures 0; frontend environment failures 0; replay configuration problems 0 (the first diagnostic attempt failed at step 13 because *my* hand-written selector matched 8 elements; the helper refused it, as it should).

**What this does not show:** that TraceForge produces a passing replay of this application. It does not, and with option A it will not on this design. Cross-origin *fixture serving* is now demonstrated on an application TraceForge's authors did not write; a fully generated cross-origin replay is still not.

### Did the incomplete replay name every reason?

Yes, with two inaccuracies, both fixed:

1. It warned "the page loaded resources from http://localhost:3001; replay blocks every origin but the one under test". Record 17 is a CORS preflight, which is never replayed, while every call to 3001 is answered from its fixture. A false warning (fixed, bug 2).
2. "1 request(s) to other origins were blocked" in the warnings and "11 request(s) to other origins were blocked" in the evidence, for the same avatars (fixed, bug 3).

### Backend isolation

In all 6 replays today (3 generated, 3 diagnostic): 0 connections to port 3001 (a listener took the API's port after the API was stopped) and 0 requests to the file server that were not files or pages. Asserted by the test.

### Correction to Day 5

DAY5.md says the app "folds its side menu away" below 1280 by 720. Its source (`MainLayout.tsx`) switches at Material UI's `sm` breakpoint, 600 px; measured: the side menu is docked and identical at 758×482 and 1280×720 (section 6, Priority 4). Day 5 is left as written.

## 4. Priority 2: A13

### Is the benchmark still what it was?

Yes. Since the baseline tag (`perf-baseline-day1`, commit `9b05183`) the harness only gained reporting (machine load, cold loads, labels) and the new `RecordOptions` fields; the spike app gained a bookkeeping string per API request and a redirect route, the same for baseline and recording. The measured quantities are unchanged: warmed page load (`loadEventEnd − startTime`, 30 per side after 3 warm-up loads, blocks alternated) and a 40-call burst.

### Environment

| Check | Found |
|---|---|
| Power | Morning: **on battery** (21%, discharging), scheme "Silent". Afternoon: mains, charging, scheme "Turbo" (switched with the power source). Day 5 recorded "Turbo, on mains"; yesterday's five A13 runs did not record power at all |
| Browser | Chrome 158 since 08:35 today; Day 1 and the slow runs of 2026-11-16 used 157, so the version does not explain the slowdown |
| CPU | 0 to 3% before each run (10% once) |
| Memory | about 12.7 to 14.9 GB free of 32 GB |
| Disk | 0.2 to 2.3% busy |
| GPU | no engine above 1% |
| Other software | Spotify, Rainmeter, NVIDIA overlay, Armoury Crate, PowerToys, this app; 20 or 21 `chrome.exe` (the user's Chrome). What ran on Day 1 is not recorded (13 `chrome.exe` in one Day 1 run) |
| Test app state | the same spike app and server, nothing persistent |

### Measurements

All release builds, `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture`, all "idle" by the harness's definition.

| Run | Code | Power | No-recorder page load | Added (budget 10 ms) | Per call (budget 2 ms) |
|---|---|---|---|---|---|
| 1 | current (`23bf08a`) | mains, Turbo | 22.1 ms | +13.2 ms | +0.97 ms |
| A/B 1 | **Day 1 commit `9b05183`** | mains, Turbo | 21.4 ms | **+14.2 ms** | +0.96 ms |
| A/B 1 | current | mains, Turbo | 19.3 ms | +14.3 ms | +1.04 ms |
| A/B 2 | Day 1 commit | mains, Turbo | 22.4 ms | +12.8 ms | +0.85 ms |
| A/B 2 | current | mains, Turbo | 20.2 ms | +13.3 ms | +0.95 ms |
| A/B 3 | Day 1 commit | mains, Turbo | 21.5 ms | +14.6 ms | +1.05 ms |
| A/B 3 | current | mains, Turbo | 19.9 ms | +13.4 ms | +0.91 ms |
| A/B 4 | Day 1 commit | mains, Turbo | 20.8 ms | +17.5 ms | +1.06 ms |
| A/B 4 | current | mains, Turbo | 20.9 ms | +13.6 ms | +0.90 ms |
| Day 1 (2026-11-15), for reference | `71f1e57` | not recorded | 9.7 to 9.8 ms | +8.6 to +10.4 ms (7 of 8 passed) | +0.38 to +0.53 ms |

Every run failed the page-load budget; every run met the per-call budget.

### What the measurements say

- **Proven: not a recorder regression.** The commit that defined acceptance on Day 1 fails today by as much as the current code, run alternately under the same conditions (Day 1 commit +12.8 to +17.5 ms; current +13.3 to +14.3 ms).
- **Proven: the machine is slower than on Day 1 without any recorder:** 19.3 to 22.4 ms against 9.7 ms. On Day 1 a busy machine (a game, CPU 28 to 45%) gave a 15 ms page load and +11.8 to +15.7 ms; today's figures look like that state, but the CPU counter reads idle.
- **Ruled out as the cause:** the power state (mains and Turbo gave the same figures), the Chrome version (157 was slow on 2026-11-16 too), memory, disk, GPU, the harness, the test app.
- **Where the time goes (diagnostic, not the harness):** a no-recorder load of the spike app in Playwright with the same Chrome took 25 to 28 ms: about 5 ms to the first byte of `index.html` from a local Node server, about 5 ms for `app.js`, the rest parsing and running the page. A loopback TCP connect in one Python process takes 0.35 ms and a small request/response 0.17 ms, so the network stack is not the main cost. There is no Day 1 breakdown to compare with.
- **Not found:** the cause of the slowdown. Candidates not tested: the background applications listed above, scheduling on this CPU's mixed core types, Windows' background power throttling of windowless processes, a system change between 2026-11-15 and 2026-11-16.

### Result: B. A13 remains OPEN

No valid acceptance run exists: the method requires the conditions of the Day 1 baseline, and the control shows they do not hold (the Day 1 commit itself fails). **The ten consecutive runs were not attempted**, because the environment could not be confirmed valid first. Thresholds, baseline, method and all measurements are unchanged and kept. Before the next attempt: on mains, close the background applications, and run the Day 1 commit first. Only if its no-recorder page load is back near 9.7 ms is the machine in a state where the ten runs mean something. (That precondition is a proposal; the method is yours to change.)

## 5. Priority 3: Windows process-tree safety

### What TraceForge starts, and how it ends

| Command | Processes | How they end |
|---|---|---|
| `traceforge record` | Chrome with a throwaway profile, and Chrome's own child processes | `Browser::drop` kills Chrome and deletes the profile; and `traceforge` first puts itself in a kill-on-close job (`main.rs`), which every process it starts inherits, so all of them end when `traceforge` exits for any reason |
| `traceforge verify` | node (Playwright runner), a node worker, Chrome (started by Playwright) with its children; `taskkill.exe` on a time-out | Normal end: Playwright closes its browser and node exits. Time-out: `taskkill /PID <node> /T /F`, then `kill` on node, then wait for node. Always: the same kill-on-close job when `traceforge` exits |

`verify` holds node's handle until it has waited for it, so node's own id cannot be reused meanwhile. It holds no handle on the worker or the browser, and does not check `taskkill`'s result.

### Tested (teardown test, since `279bce1`)

Processes are named by id **and** creation time, a "child" created before its parent is kept out, survivors are listed with id, parent id and role.

| Case | Processes seen | Left 500 ms after `traceforge` exited |
|---|---|---|
| Normal end (the replay fails on a step limit; Playwright closes its browser) | 11 | 0 |
| Time-out: `taskkill /T`, then the job | 10 | 0 |
| `traceforge` itself killed from outside (the job alone) | 10 | 0 |

Passed today in both runs it had (the baseline suite and the final suite). No unrelated process was seen to end. The historical failure of 2026-11-17 remains not reproduced and not explained.

### The stale-parent question

A process keeps its parent's id after the parent has ended, and Windows reuses ids. If a replay process is given the id of a process that has ended, any older process that named that id as its parent looks like the replay process's child. `taskkill /T` follows parent ids; Microsoft does not document whether it checks creation times.

- **Exposure, measured now:** 16 processes on this machine (among them `explorer.exe`, `csrss.exe`, `adb.exe`) name a parent id that has ended or now belongs to a later process: 13 distinct ids, out of about 13,700 possible below the highest id in use. Rough estimate, assuming ids are given out evenly: about 1 in 1,000 per new process, so about 1 in 100 for a replay's ten processes, and only when a replay is stopped on a time-out.
- **Tried, not achieved:** a direct test with dummy processes (a launcher that exits, then new dummies until one receives its id, then `taskkill /T` on that one, run only if nothing else named that id). Windows did not reuse the id in 400 attempts, nor in 600 with every handle to the launcher closed. Every dummy was stopped afterwards. **Whether `taskkill /T` would end the older process remains unknown.**
- **Consequence if it does:** an unrelated process is force-ended, possibly the user's shell. `csrss.exe` is protected and cannot be ended this way.

### Assessment and proposal (not implemented: needs your review and approval, per Day 5)

Acceptable for internal use; **not acceptable for an initial release without either evidence that `taskkill /T` checks creation times or a change.** Proposal, the narrowest sound one:

1. `verify` creates a job object of its own for the replay (nested inside the CLI's job; supported since Windows 8), with kill-on-close.
2. node is started suspended, put in that job, then resumed, so no process of the replay can start outside it (assigning after a normal start leaves a window).
3. On a time-out: `TerminateJobObject`, then wait until the job reports no active processes (bounded), then read the logs. No parent ids, no `taskkill`.
4. A replay process cannot escape: breakaway stays disallowed.

Trade-offs: about 60 lines of `unsafe` Win32 code; resuming a suspended process needs its main thread handle, which `std::process` does not give, so a Toolhelp thread lookup or a lower-level spawn is needed. Migration: none (no file or report format changes). Tests: the three cases above unchanged; a stopped replay leaves the job empty; a process started by the replay with breakaway requested is refused; a process outside the replay that names a replay process's id as its parent survives a stop (testable without id reuse by starting it with an explicit parent attribute).

## 6. Priority 4: viewport

| Fact | Measured |
|---|---|
| The recorder's browser (headless, as launched) | 758×482, device scale factor 1 |
| The generated test | no viewport in `playwright.config.ts`: Playwright's default, 1280×720 |
| A headed recording | whatever size the user's window has |
| Reference app, Bank Accounts side-menu item | 758×482 and 1280×720: present, visible, docked, same position and DOM path. 500×700 (below its 600 px breakpoint): **not in the page** (the mobile drawer is closed) |

What a mismatch does: a recorded step's target is missing or in another place at replay, and the step fails (`no element matches`, or "not provably the recorded element" by position). It fails safely: the locator and the element evidence are still checked, so it does not act on another element.

**Recommendation: useful but deferrable.** Not required for safety; it makes replays of responsive applications reproducible only by chance. When done: record the viewport (and device scale factor, as information) at session start, and write the viewport into the generated `playwright.config.ts`. Device scale factor emulation is not necessary for the desktop-only MVP.

## 7. Priority 5: asynchronous request attribution

What happens on the reference app (Day 5, measured with `TF_DIAG`): the page stops the `submit` event before it returns to `window`, so the recorder never sees that dispatch end and drops its evidence by its own rule. The sign-in request is issued about 20 ms after the submit event, from promise continuations, after later tasks have run.

Options considered:

| Option | Sound? | Verdict |
|---|---|---|
| A cleaner end-of-dispatch signal (a one-shot bubble listener on each ancestor of the target, checking `cancelBubble`) | Yes, as a signal | Would not help: the request is issued after the dispatch, so even a clean end would put it outside the window |
| Assign to the last action whose dispatch did not end cleanly | No | A guess by order and time |
| Async stack traces (CDP `Debugger.setAsyncCallStackDepth`, the request's initiator chain) | Possibly | Needs the Debugger domain on for the whole recording (a cost A13 cannot absorb), and the chain names functions, not the event, so the action would still be inferred |
| Patch the page's `Promise` and timers to carry an action id | Possibly | Changes the page's own world; intrusive, fragile, a redesign |

**Result: no reliable, low-cost improvement exists in the current evidence model; the ambiguity stays.** Effect on a release: such a step does not wait for its request by name; the next step waits for its element. The request is still answered (the diagnostic replay served it). Low impact.

## 8. Confirmed bugs and fixes

| # | Bug | Where found | Fix | Regression test |
|---|---|---|---|---|
| 1 | The ambiguous-fixture replay test assumed the sign-in fixture is id 1; a recording that caught a background poll first gave it id 2, and the poll (correctly served) was read as an arbitrary choice. Same class as Day 5's twin-id defect | Day 6 baseline suite (line 282) | ids taken from the fixtures (`a55eaff`) | the test itself; passed in the final suite |
| 2 | The generator warned that replay blocks the API's origin, because of the browser's CORS preflight (resource type `Other`) | reference app report, record 17 | a preflight (`OPTIONS` with `access-control-request-method`) is neither an other-origin resource nor a fixture (`458963a`) | `t17_a_cors_preflight_is_not_reported_as_a_blocked_resource` (fails without the fix: shown) |
| 3 | The verify report counted blocked other-origin requests two ways under one label: distinct addresses (1) in the warning, all requests (11) in the evidence | reference app report | the warning gives both: "11 request(s) ... (1 distinct address(es))" (`cfe94a5`) | `blocked_requests_to_other_origins_are_counted_the_same_way_in_warning_and_evidence` |

No product behaviour changed beyond these report texts and the missing false warning. Locator verification, redaction, request matching, attribution and process management are unchanged.

## 9. Tests

Added: 1 in `tf-codegen` (t17), 1 in `tf-verify`, the diagnostic replay inside the ignored `independent_reference_application`. Changed: one replay test now takes the sign-in id from the fixtures. No test ignored; no threshold or expectation relaxed.

Full workspace suite, `cargo test --workspace --no-fail-fast`:

| Run | Code | Passed | Failed | Ignored |
|---|---|---|---|---|
| Baseline | `46f50f9` | 201 | 1 (`reference_flow_replays_offline_and_is_verified`: bug 1) | 9 |
| **Final** | `23bf08a` | **204** | **0** | **9** |

Final run by test binary: `tf-capture` 65 passed, 5 ignored (lib 9, actions 5, backpressure 6, browser 4 + 1 ignored, capture 17, cdp 7, investigate 4 ignored, locators 3, mutation 6, resolver 8); `tf-redact` 57; `tf-codegen` 22; `tf-analyze` 16; `tf-store` 19 + 1 ignored; `tf-model` 6; `tf-verify` 4; `tf-cli` 15 + 3 ignored (generate 2, record 6, replay 7 + 1 ignored, perf 2 ignored).

The 9 ignored tests, all ignored before Day 6, none added: `recorder_child` (a helper the browser test runs as a child process), `keyboard_select_event_sequence`, `rapid_interaction_at_several_speeds`, `rapid_interaction_under_cpu_contention`, `speculative_resolution_cost` (investigations), `budgets_page_load_and_per_api_call` and `soak_recording` (A13 and A14, run alone in release), `independent_reference_application` (needs `reference/rwa`; run three times today), `storage_cost_file_against_sqlite` (a cost measurement). Unexplained failures in the final run: none.

Also run today: `cargo test -p tf-codegen` 22 passed; `cargo test -p tf-verify` 4 passed; `independent_reference_application` 3 times (passed; it asserts isolation and, since `23bf08a`, the diagnostic's 12 of 12); `reference_flow_replays_offline_and_is_verified` alone (passed); `api_traffic_has_no_way_out_of_a_replay` alone (passed); A13 as in section 4.

Diagnostic scripts used and not committed (all in the session's scratchpad): the navigation-timing breakdown, the loopback timing, the viewport comparison, the stale-parent `taskkill` experiment.

## 10. Decisions and reasoning

- Day 5's standing decisions hold: option A; no re-confirm; no weaker checks; no guessed locators or attributions; A13 thresholds and baseline untouched; replay described as against a user-provided frontend with recorded API fixtures and the API unavailable.
- The diagnostic replay is part of the reference test, marked as not TraceForge output, and counted nowhere as validation of the generated test.
- A13: no acceptance attempt while the control fails.
- Process management: no change without your approval; a proposal instead.
- Viewport: recommendation only.

## 11. Deferred, and needed from you

1. **Process management:** approve, change or reject the job-object proposal (section 5). Recommended before a release.
2. **A13:** whether the precondition in section 4 (the Day 1 commit's no-recorder page load back near 9.7 ms) may gate an acceptance attempt; and a machine state that meets it.
3. **Viewport capture:** schedule it or not (section 6).
4. The reference app's dependency install command, if it matters to you that step 2 of the setup is re-verified (it downloads about 1 GB).

Not started: Day 7.

## 12. Commits

| Commit | Content |
|---|---|
| `458963a` | Generator: a CORS preflight is not an other-origin resource; test t17 |
| `a55eaff` | Replay test: the sign-in fixture's id from the fixtures |
| `cfe94a5` | Verify: blocked other-origin requests counted one way, distinct addresses beside; unit test |
| `23bf08a` | Reference test: diagnostic replay with the unresolved steps written by hand |
| (this commit) | DAY6.md, DESIGN.md rev 13, ledger |

## 13. Final state

`development` at the commit that adds this report, after `23bf08a`; working tree clean after it; `46f50f9` an ancestor. `docs/DAY5.md` unchanged since `46f50f9`. The reference checkout is clean (its database re-seeded).
