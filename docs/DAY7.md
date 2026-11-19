# TraceForge — Day 7 Report: Product Validation, Reliability & Release Readiness

Date: 2026-11-19. Branch `development`. Starting checkpoint `32ac134` (the job-object work, accepted). Day 5 and Day 6 reports are not edited.

## 1. Objective and outcome

The objective was validation, not features. In short:

- **A13:** investigated with the original method. **BLOCKED:** the Day 1 control fails today, so no acceptance attempt was made. A13 stays OPEN.
- **Reference application:** the first workflow reproduced exactly. A second, different workflow was added.
- **Usability:** one small improvement, evidenced and tested.
- **Reliability:** one new regression test, for a gap the second workflow exposed.
- **Release readiness:** suitable for internal use, **not yet for a beta**.

| # | Priority | Status | In one line |
|---|---|---|---|
| A | A13 performance acceptance | **BLOCKED** (stays OPEN) | Day 1 commit, Day 1 harness: no-recorder page load 18.6 to 19.0 ms against 9.7 on Day 1 (control limit 11 ms), so the acceptance sequence stopped. Every slow figure since 11-16 follows one reboot; cause not found |
| B | Independent application | **COMPLETED** (as evidence) | Workflow 1: 4 of 13 verified, the same as Day 6, 4 of 4 runs. Workflow 2 (payment with search): 2 of 10 verified; generated replay `incomplete`. With the unresolved steps written by hand: workflow 1 served 12 of 12; workflow 2 served 9 of 10 and **failed**, because the page searched twice where the recorder holds one fill. Isolation held in 14 replays |
| C | Generated-test usability | **COMPLETED** (one fix, the rest deferred) | A step that was not generated now carries the recorded element and value as a comment (`339ec47`). Six findings deferred, ranked |
| D | Reliability and regression | **COMPLETED** | No defect giving a wrong result was found. One untested guarantee is now tested (`e0e6e5e`): a required recorded call that no step waits for, never made in replay |
| E | Release readiness | **COMPLETED** | Internal use: yes. Beta: not yet. Section 8 |

## 2. Starting state

| | |
|---|---|
| Branch, HEAD | `development`, `32ac134`, working tree clean |
| `32ac134` an ancestor of HEAD | yes (it is HEAD) |
| Reference application | `reference/rwa` at `0729f68`, build present, not modified |
| Machine | Windows 11 Pro 26H2, build 26300.9711 (OS installed 2026-03-29). AMD Ryzen AI 9 HX 370 (12 cores, 24 threads), 31.1 GB. Chrome 158.0.8127.36, Node 24.20.0, Playwright 1.65.1 |

## 3. Priority A: A13

### Method, as on Day 1

`cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture`:

- Spike app on localhost; one browser alive at a time.
- Baseline and recording blocks alternated, 2 rounds × 15 warmed runs per side (30 each), after 3 warm-up loads per block.
- Page load is `loadEventEnd − startTime`; per call is (recording − baseline) of a 40-call burst, divided by 40.
- Thresholds: +10 ms page load (median), +2 ms per call.
- Acceptance: 10 consecutive valid idle invocations.

The Day 1 commit `9b05183` was built in a temporary worktree (removed afterwards) and run with **its own harness**. Nothing in the method, thresholds or baseline was changed.

### The control, fixed before measuring

The Day 1 commit must reproduce Day 1's machine state: **no-recorder warmed page load median ≤ 11 ms** on an idle machine. Day 1's idle runs gave 9.7 to 10.2 ms and its busy run 15 ms, so 11 ms separates the two states. If the control fails, the acceptance sequence is not run.

### Environment

| Check | Found |
|---|---|
| Power | **On battery** (54% → 51%, discharging), scheme "Silent". Day 6 measured the same slowness on mains with "Turbo", so power alone does not explain it |
| CPU load | 0% before the runs; 0 to 2% after. The machine is idle by the harness's definition |
| Memory | 14.6 GB free of 31.1 GB |
| Other software | The user's Chrome (16 to 19 `chrome.exe`), Armoury Crate (4 processes), NVIDIA container, PowerToys (13 processes), Radeon Software, Rainmeter, Spotify, the Claude app, Command Palette |
| Last boot | 2026-11-19 18:23 |
| Day 1 comparison | Day 1 power state and background software were not recorded |

### Raw results: the Day 1 commit, its own harness, 3 consecutive invocations (18:38 to 18:39)

| Run | Baseline page load, median (p95) | Recording, median (p95) | Added (budget 10) | Burst: baseline / recording median | Per call (budget 2) | Records |
|---|---|---|---|---|---|---|
| 1 | 18.6 ms (55.1) | 32.9 ms (39.5) | **+14.3 ms** | 34.1 / 68.7 ms | +0.86 ms | 1,598 |
| 2 | 18.6 ms (40.9) | 33.8 ms (45.1) | **+15.2 ms** | 36.0 / 69.2 ms | +0.83 ms | 1,598 |
| 3 | 19.0 ms (66.5) | 33.7 ms (44.2) | **+14.7 ms** | 35.3 / 72.4 ms | +0.93 ms | 1,596 |
| Day 1 (`71f1e57`, 8 idle runs) | 9.7 to 9.8 ms | — | +8.6 to +10.4 ms | — | +0.38 to +0.53 ms | — |

**Control: FAILED.** The no-recorder page load is 18.6 to 19.0 ms, against the 11 ms limit. Steps 4 (baseline against current code, as acceptance evidence) and 5 (ten runs) were not run. The current code was not measured today: the brief gates that comparison on a valid control. Day 6 measured it alternately with the Day 1 commit (+13.3 to +14.3 ms against +12.8 to +17.5 ms), and the recorder has not changed since.

### What changed on the machine

- **Boot boundary.** Day 1 (2026-11-15) ran entirely inside one boot (2026-11-14 20:20 to 2026-11-16 10:19). Every slow A13 figure (2026-11-16, 11-18, 11-19) was measured after a later boot.
- **Installed in that window:**
  - No Windows cumulative or feature update; Defender definitions only.
  - Kernel services installed: NVIDIA FrameView (`FrameViewKM_x64.sys`, 2026-11-14 10:51 to 11:03, before Day 1's boot) and ASUS `IOMap64.sys` (reinstalled 11-14 21:13, 11-16 12:26 and 11-16 18:09).
  - Chrome 158 arrived on 11-18; 157 was already slow on 11-16.
- **Not determined:** which of these, if any, explains a no-recorder page load twice as slow. I may not change power settings, drivers or other system settings, nor close the user's applications. So no further environmental control was within my reach.

### Is the benchmark itself sound?

It measures what it says, in the same run, against its own baseline. One observation calls for a methodology review:

- The added time scales with the machine's state: +9.2 ms at a 9.7 ms baseline on Day 1, +14 to +15 ms at 18.6 to 19.0 ms today.
- An absolute +10 ms budget therefore passes or fails with the environment, not only with the recorder.
- The per-call figure stays far inside its budget either way (+0.83 to +0.93 ms against 2).

This is evidence that the page-load figure is confounded by the environment. Per the brief, I stopped and **propose a separate methodology review** (not done):

- (a) make the control (no-recorder load near the reference value) an explicit precondition of every acceptance run; or
- (b) state the budget relative to the in-run baseline; or
- (c) fix a reference environment.

### Status

**A13: OPEN. Priority A: BLOCKED** (control invalid; environment not controllable by me).

Needed from you for a valid attempt, in this order:
1. Mains power and the "Turbo" scheme.
2. Quit Armoury Crate, the NVIDIA overlay, PowerToys, Rainmeter, Spotify and your Chrome.
3. Reboot, then run the Day 1 commit first. Only if its no-recorder load is back at or below 11 ms do the ten runs mean anything.

## 4. Priority B: independent application

Application: `cypress-io/cypress-realworld-app` at `0729f68` (React, Material UI, Formik, XState), in `reference/rwa`. Nothing reinstalled, rebuilt or modified. The API runs on port 3001 (another origin), the build is served on port 3000. Every replay runs with the API stopped and a listener on its port.

### Workflow 1 (Day 5 and 6): sign in, bank account, lists, dismiss a notification

`cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`, 3 runs, plus 1 after the helper refactor below.

| | Day 6 (3 runs) | Day 7 (4 runs: `1795093983662-31040`, `1795094035252-10744`, `1795094085351-7164`, `1795094742460-28060`) |
|---|---|---|
| Actions | 13 | 13, identical in every run |
| Verified locators | 4 (actions 1, 6, 7 before; 13 after) | **4**, the same four |
| Unresolved | 9, each with a reason | 9. Action 2's reason varies between runs: "the page changed" in 3 runs, "the target was removed" in 1. Day 6 had "removed" in all three. The outcome is the same either way: the reason races, the result does not |
| API requests (page) | 12 | 12, plus 1 readiness probe; 4 CORS preflights seen and not recorded |
| Fixtures, bodies | 12, all complete | 12, all complete |
| Attribution | 7 ambiguous | 7 ambiguous, 5 attributed |
| Generated replay | `incomplete`, stops at step 2, 0 served | the same, in every run |
| Diagnostic, unresolved steps by hand | 12 of 12 served | **12 of 12** served, 0 unexpected, 0 failures; one run served them as 1, 3, 2, …: the two concurrent calls after sign-in arrived in the other order and were matched correctly |
| Generated steps proven to be the recorded element | 4 of 4 | 4 of 4 |
| Connections to port 3001 / non-file requests to the file server | 0 / 0 | 0 / 0 |

### Workflow 2 (new): a payment to a contact found by search

Steps:
1. Sign in.
2. New.
3. Type "Da", pause, then type "rrel" into the search box. It searches on every change, 200 ms debounced.
4. Pick Darrel Ortiz.
5. Amount 25, note "Day 7 lunch".
6. Pay, then back to the list.

Same method as workflow 1. Test `independent_reference_payment_flow` (`febc920`), 3 valid runs:

| | Runs `1795094549060-27688`, `1795094629546-30056`, `1795094688074-17404` |
|---|---|
| Actions | 10, identical in every run |
| Verified locators | **2** (username; amount), before the action |
| Unresolved | 8, the same reasons in every run |
| API requests (page) | 10, plus 1 probe: `GET /users/search?q=Da` and `?q=Darrel` are **two** requests |
| Fixtures, bodies | 10, all complete |
| Attribution | 8 ambiguous (both searches, the payment `POST /transactions`, the sign-in group, a `checkAuth`), 2 attributed |
| Generated replay | `incomplete`, stops at step 2, 0 served |
| Diagnostic, unresolved steps by hand | **9 of 10 served, status `failed`**: "recorded call 6 (GET …/users/search?q=Da, record 33) was never made in replay". 0 unexpected requests |
| Generated steps proven | 2 of 2 |
| Connections to port 3001 / non-file requests | 0 / 0 |

Two earlier attempts failed in my own test script, not in TraceForge, and are not counted:

- One waited for a search result list that the fuzzy search does not narrow to one name.
- One lacked a hand-written selector for the element actually clicked: a `<span>` inside the contact row.

**What workflow 2 shows.** The recorder holds one fill action for the field, with its final value, "Darrel". The page asked the API at each pause in the typing. Replay types the value once, so the first search is never made. Neither search has a step waiting on it (their cause is ambiguous), so only the end of the replay can notice. It did: it named the call and failed the replay, rather than passing. This is a limit of fill-level recording, reported honestly. A search-as-you-type flow cannot pass replay today without a person rewriting the step to type in parts.

### Why the locators are unresolved (Step 2)

Evidence: the recorder's own note on each action (`ahead`), from the session files of the last run of each workflow. 17 unresolved actions:

| What changed the page between the check and the action | Count | Classification |
|---|---|---|
| Material UI's press effect: the class of the ripple `<span>` inside the pressed control | 11 | UI framework behaviour (a transient change unrelated to the target), voiding a conservative check. The rule A30 and option A make it unresolved on purpose |
| A style sheet inserted at the press of Sign In (Material UI's styling engine), during the password field's blur | 2 | the same |
| A child inserted into a `<span>` (the ripple) at the press of Save or Pay, during the previous field's blur | 2 | the same |
| The search field's own `value` attribute, rewritten while typing and the results redrew | 1 | a transient change on the target itself during typing; the re-check lost the race with the redraws |
| "no pointer or focus signalled this element": the contact row is a Material UI `<li>` with a click handler and no role, so the recorder's actionable set (`button, a, [role], input, select, textarea, [data-testid]`) never names it, and no check ahead was attempted. The click's recorded target is the deepest element, the phone-number `<span>` | 1 | recording-quality limit on a non-semantic clickable element: a legitimate ambiguity (nothing on the page says which ancestor handles the click) |

- **What the causes are not:** in no case was the wrong element identified, and no evidence is missing. 15 of 17 are the root cause proven on Day 5. The other two are new: the field rewritten under typing, and the non-semantic clickable.
- **Why no experiment was run:** under option A an experiment is not justified. Re-confirm on change was measured and rejected on Day 5, and none of the new cases would be reached by a narrower safe change I can name. **Verification was not weakened, and no selector was guessed.**

### Honest interpretation

| | Workflow 1 | Workflow 2 |
|---|---|---|
| Recording | yes, complete (bodies 12 of 12) | yes, complete (10 of 10) |
| Locator verification | 4 of 13 | 2 of 10 |
| Generation | `incomplete`, every gap named | `incomplete`, every gap named |
| Replay execution (generated test) | stops at step 2 by design | stops at step 2 by design |
| Fixture serving | 12 of 12, **hand-written steps only** | 9 of 10, hand-written steps only; failed for a recording limit |
| Isolation | held | held |

- **What this does not show:** a generated replay passing on an application TraceForge's authors did not write. That has not happened on either workflow.
- **Cross-origin:** fixture serving across origins is demonstrated (with hand-written steps). **Cross-origin replay is not validated:** no generated cross-origin replay has passed.

## 5. Priority C: generated-test usability

Reviewed on the real projects generated today: the files, a run through `traceforge verify`, and a run with plain Playwright outside TraceForge. For the plain run, the frontend was started by hand and the project run with `node …/@playwright/test/cli.js test`, the installed modules standing in for `npm install`.

### What works

- **Structure.** Six files with clear roles:
  - `flow.spec.ts`, the steps;
  - `flow.fixtures.json`, the recorded answers, readable JSON;
  - `traceforge-routes.ts`, the replay helper;
  - `playwright.config.ts`, with `baseURL` from `TF_BASE` and the recorded origin as default;
  - `package.json`, pinning `@playwright/test` to the version whose engine checked the locators;
  - `traceforge-report.json`, what was and was not generated.
- **Reproducible.** `workers: 1`, `retries: 0`, no sleeps, bounded waits; the project is byte-identical for the same session (t14).
- **The action sequence is preserved.** One step per recorded action, in order. Each step's title names the action and the locator.
- **It fails clearly.** Each generated step proves its target is the recorded element before acting (tag, attributes, text, position). There are no misleading assertions: the only assertion is that the helper found no problem.
- **It runs outside TraceForge.** With the frontend running and Playwright installed, `playwright test` runs it and fails at the first step that was not generated, with TraceForge's message.

### Failure clarity, by kind (as messages read)

| Kind | Example | What / where / why / evidence / next step |
|---|---|---|
| Locator blocker | "step 2 (record 11) was not generated: Fill has no verified locator: the target was removed before it could be verified" | what, where, why: yes. Evidence and next step: **only since `339ec47`** (below) |
| Missing response | "recorded call 6 (GET …/users/search?q=Da, record 33) was never made in replay" | what, where (record), why (never made): yes. Next step: not said |
| Unmatched request | "no recorded answer for GET /api/unrecorded?x=… (…)" | yes, with the reason in brackets |
| Ambiguous fixture | "… fits recorded calls 1, 12, which are different calls; they can only be told apart by values the recording redacted" | yes, including why |
| Time-out | "the whole replay did not finish within 6 s; its job object was ended, and none of its processes was left 93 ms later" | yes |
| Isolation | "… (script) was refused: …" | yes, with the rule |
| Incomplete, recovered, untrusted | status word plus reasons; a recovered session is never `passed` | yes |

Mostly, messages say what, where and why, but not what to do next. The exception is secrets ("set TF_SECRET_STEP_n").

### Implemented: what the recording holds, in each step that was not generated (`339ec47`)

- **Evidence.** On the reference application, 9 of 13 and 8 of 10 steps must be written by hand. The session holds each one's element (tag, `id`, `name`, `placeholder`, `href`, text) and typed value. The generated test showed neither, so a person had to read `session.ndjson` by record number. Day 6's diagnostic used the selectors of the test that drove the recording, not anything TraceForge gave.
- **Change.** One comment line in each such step, for example:
  `// Recorded: fill <input id="transaction-create-description-input" name="description" placeholder="Add a note" type="text">, value "Day 7 lunch". Evidence for writing this step by hand; no locator for it was verified.`
  A secret is named by its variable only: "typing the secret from TF_SECRET_STEP_2 (never recorded)".
- **Safety.** It is a description, not a locator; nothing is guessed and no step is generated. Every recorded part is a string literal, and line breaks left in the tag (which the page names) are escaped, so nothing recorded can end the comment and become code. Test t18 covers a hostile tag holding U+2028 and `\n` followed by code; it fails without the escaping (checked by removing it).
- **Regression.** All 24 generator tests pass. The reference tests' hand-written-steps diagnostic still works with the new line.

### Deferred, ranked

1. **No instructions in the generated project.** Nothing says to `npm install`, to start the frontend, what `TF_BASE` and `TF_SECRET_STEP_n` are, or how `playwright test` differs from `traceforge verify`. The only guidance is two header comments and the CLI's usage line. There is no README for TraceForge itself either (A19, time to first test, is not met). Proposal: a short generated `README.md`.
2. **Failure artefacts land in the project.** `traceforge verify` keeps Playwright's output outside the project, because page snapshots "can hold what was typed into fields". A developer's plain `playwright test` writes `test-results/` into the project, and the project has no `.gitignore`. Proposal: `outputDir` outside the project, or a generated `.gitignore`. Not measured: whether a snapshot holds a secret typed from `TF_SECRET_STEP_n`.
3. **Search-as-you-type (section 4).** The developer is told the call was never made, but not that typing in parts would make it. Proposal for a later day: record fill segments when the page issues a request mid-typing.
4. **Failure location.** Playwright's code frame shows the `notGenerated` helper (line 11), not the step. The stack shows the step's line. Small fix possible: throw at the step.
5. **Next-step hints.** The CLI summary could say what to do for each kind of failure (write the step, re-record, set a variable).
6. **The helper is 272 lines** of TypeScript a developer may read when a replay fails. It is necessary (matching, isolation, proof of targets) and its messages are specific; no change proposed.

## 6. Priority D: reliability review

| Area | Today's evidence | Finding |
|---|---|---|
| Recording finalisation | the 7 counted recordings, all `finalized`, ended `Stopped` | holds |
| Session recovery | suite (`a_recovered_session_is_never_a_trusted_pass`, store contract) | holds; not exercised on the reference app |
| Redaction | seeded-secret scan of every generated project and diagnostic copy, both workflows; the password was never recorded (secret fill) | holds for these; best effort (Day 1 gaps unchanged) |
| Request attribution | ambiguity kept: 7 of 12 and 8 of 10; nothing attributed with assertable confidence was wrong | holds; most calls of a Formik app stay ambiguous (Day 5) |
| Fixture matching | concurrent calls matched in either order; two identical `GET /transactions/public` matched in turn; two searches told apart by query | holds |
| Replay isolation | 14 replays, 0 connections to the API's port, 0 non-file requests | holds |
| Generated blocker handling | every unresolved action stops the test at its place (self-check); t18 | holds |
| Locator verification | 6 of 23 verified, 6 of 6 proven at replay, 0 wrong | holds; low coverage (section 4) |
| Job object, Windows teardown | job tests A to H and the CLI teardown test in the suite | holds |
| Storage contracts | suite | holds |

**Defects found:** none that gives a wrong result.

**A gap in coverage, closed (`e0e6e5e`).** The end-of-replay check (a required recorded call that no step waits on, never made) was tested only through the verdict logic, never as the generated helper runs it. The test driver never ended the replay. It now does. Test t19 is the reference application's search case in miniature:
- one search made, the other not: the unmade one is named at the end, and a background poll is not;
- both made: nothing is reported.

It fails if `finish` stops reporting unmade calls (checked by disabling it).

**New tests this priority: 1** (t19; t18 belongs to Priority C). The second reference workflow is an ignored test, like the first; it needs the external application.

## 7. Tests

| Run | Result |
|---|---|
| A13, Day 1 commit, 3 invocations | failed the page-load budget 3 of 3 (+14.3, +15.2, +14.7 ms); per call within budget 3 of 3. Not acceptance runs: control invalid |
| Reference workflow 1 | 4 of 4 passed (3 before the helper move, 1 after) |
| Reference workflow 2 | 3 of 3 passed (2 earlier attempts failed in the test script, fixed, not counted) |
| `cargo test -p tf-codegen` | 24 passed (t18, t19 new; each shown to fail without what it guards) |
| Plain Playwright on a generated project | ran; failed at step 2 with TraceForge's message, as designed |
| Full workspace suite | `cargo test --workspace --no-fail-fast` at `e0e6e5e`: **217 passed, 0 failed, 11 ignored** (Day 6's end: 215 / 0 / 10; +t18, +t19, +1 ignored reference test) |
| Windows-specific | job-object tests (10) and the CLI teardown test, in the suite: passed |
| Clippy | no new warnings (existing ones are in lines not touched) |

Ignored tests: 11. The 10 before today (Day 6's 9, plus the lifecycle measurement of `8316d6b`), plus `independent_reference_payment_flow`, which needs the external reference application, as its sibling does. None hides a failure.

## 8. Release readiness

| Requirement | Status | Evidence, and why not higher |
|---|---|---|
| Capture reliability | **PARTIAL** | Spike app (soak, A14) and one independent app, 2 workflows, 7 counted recordings, all finalised, all bodies captured. A1 (against a HAR) never run; one independent app only |
| Action coverage | **PARTIAL** | Click, fill, check, select, Enter; unsupported features flagged (A12). Typing in parts is collapsed into one fill, and replay then fails (workflow 2); non-semantic clickables are not checked ahead |
| Locator reliability: correctness | **PASS** | 0 wrong locators in all evidence; every generated step proves its target; adversarial page-change tests |
| Locator reliability: coverage | **FAIL** | 6 of 23 actions verified on the reference application. A4 (≥ 4 of 5 flows pass with no hand edits) and A3 are unmet on any independent app. Accepted under option A, still unmet |
| Request attribution | **PARTIAL** | No wrong assertable attribution; most calls on a Formik app are ambiguous; A7 never measured against ground truth |
| Fixture completeness | **PARTIAL** | 22 of 22 bodies on the reference app, 150 of 150 on the spike app; A2 on one independent app only |
| Request matching | **PARTIAL** | 12 of 12 and 9 of 10 served with hand-written steps (the miss is the recording limit); never through a fully generated replay of an independent app |
| Replay isolation | **PASS** | 0 backend contact in every replay since Day 5 (19 ways out tested; 14 replays today) |
| Generated test quality | **PARTIAL** | Readable, ordered, honest, runs standalone; but incomplete on every independent workflow; no instructions |
| Session storage | **PASS** | Store contract on both backends; the CLI records to files (Day 5) |
| Redaction | **PARTIAL** | A9 and A25 evidenced, seeded-secret scans pass; best effort with known gaps (digit-free tokens) |
| Recovery | **PASS** | Killed-recorder recovery and untrusted verdicts tested |
| Windows process safety | **PASS** | Job object, tests A to H (WINDOWS-JOB-OBJECT.md) |
| Cross-origin behaviour | **PARTIAL** | Cross-origin fixture serving with hand-written steps; no generated cross-origin replay has passed: **not validated** |
| Performance: page load (A13) | **BLOCKED** | Control invalid on this machine since 2026-11-16 |
| Performance: per call (A13), resources (A14) | **PASS** | +0.83 to +0.93 ms per call (budget 2) even now; 30-minute soak passed (Day 1) |
| Installation and setup | **FAIL** | No README, no packaged binary (roadmap Day 7 item), no generated instructions; reference-app setup steps not re-verified (Yarn absent, Day 6) |
| Documentation | **PARTIAL** | Thorough engineering documentation; no user documentation |
| Developer experience | **PARTIAL** | Clear failure messages, standalone runs work, unresolved steps now carry evidence; much hand-writing on component-library apps; A19 not met |
| Known limitations | documented | Sections 4 and 5; DESIGN.md; WINDOWS-JOB-OBJECT.md §8 |

### Recommendation: suitable for internal use; **not yet suitable for beta**

Blocking a private beta, by severity:

1. On a typical React and Material UI application, both independent workflows produce a test that stops at step 2. The product's core promise (a generated test that replays offline) is not delivered there, and locator coverage is the cause in 15 of 17 cases.
2. A user cannot install it or get started without the authors (no README, no binary, no instructions in the project).
3. Typing that triggers requests mid-way (search boxes) cannot replay.
4. A13 cannot be judged on this machine.

The test count (217 passing) is not a reason to release: the gaps above are in what the tests do not cover.

## 9. Changes and commits

| Commit | What |
|---|---|
| `febc920` | Reference test: workflow 2 (payment with search); the shared set-up, sign-in and hand-written-steps diagnostic moved into helpers unchanged |
| `339ec47` | Generator: recorded evidence on each step that was not generated; test t18 |
| `e0e6e5e` | Route-helper driver ends the replay; test t19 |
| this report | DAY7.md; DESIGN.md rev 15 and ledger rows |

Files: `crates/tf-cli/tests/replay.rs`, `crates/tf-codegen/src/lib.rs`, `crates/tf-codegen/tests/generate.rs`, `crates/tf-codegen/tests/drive-routes.mjs`, `docs/DAY7.md`, `docs/DESIGN.md`. Nothing pushed.

## 10. Outstanding limitations

- A13 OPEN: no valid environment; the methodology review is proposed, not done.
- No generated replay of an independent application has passed. Cross-origin replay is not validated.
- Fill-level recording cannot reproduce requests made while typing.
- Clickable elements without a role or test id get no check ahead.
- The reason given for an unresolved action can vary between runs (the outcome does not).
- Generated projects carry no instructions and no `.gitignore`; failure artefacts land in the project on a plain run.
- Sign-in and other Formik submissions stay ambiguous (Day 5).

## 11. Day 8 recommendations, from today's evidence

1. **Locator coverage on component-library apps (decision for you).** It is the largest blocker: 15 of 17 unresolved actions come from one framework behaviour. Option A stands, and re-confirm on change is rejected. Day 8 should not change verification without your decision. What it can usefully do is measure how many changes on these pages touch only a descendant of the pressed element that no generated selector depends on, to see whether a provably safe rule exists before anyone proposes one.
2. **Generated project instructions and output location:** a short generated README, `outputDir` outside the project, a `.gitignore`. Small, testable, and it moves A19.
3. **Typing that triggers requests:** record a fill segment when the page issues a request mid-typing, so replay types in the same parts. Measured need: workflow 2.
4. **A13 in a controlled session with you** (section 3), Day 1 commit first, and the methodology review.
5. **Packaging:** a Windows binary and a README for TraceForge itself (the roadmap's Day 7 item, not done today).
