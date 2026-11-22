# TraceForge — Proposal: Page-Level Liveness Detection

Date: 2026-11-21. Branch `development`, HEAD `cc31859` (Day 8, after `204b54c`). **Proposal only: nothing is implemented.** No production code, test, threshold, session-format or status change was made. A13 was not run.

Evidence labels used throughout:

- **[F] Fact:** read in the code at `cc31859`, or measured in this investigation, with the measurement named.
- **[H] Hypothesis:** plausible, not established.
- **[R] Recommendation:** what this proposal asks to be approved.
- **[X] Experimental starting value:** a number chosen for a first implementation. It is **not validated**; the validation plan (section 11) says what would validate it.

All measurements are from **one machine**: Windows 11 Pro 10.0.26300, 24 logical cores, Chrome 158.0.8127.36 in `--headless=new`. The machine was **not prepared** in the A13 sense (other applications were running). Nothing here was measured in headed Chrome. Appendix A says how each experiment was run.

## 1. Executive summary

**The problem.** TraceForge's only liveness check is the heartbeat in `capture.rs`. Every 2 s it calls `Browser.getVersion`, which Chrome's **main process** answers. A page whose renderer is suspended, whose script never returns, or which has crashed or closed does not stop that process answering. In every such case measured, the recording carried on, for up to 1,700 s, and would have ended `stopped`. Only a crash leaves anything in the session (a `renderer_crashed` warning); a stuck or closed page leaves nothing.

**What can be told apart.** No CDP command measured distinguishes "the page's script is busy" from "the page's renderer is suspended"; both look the same. What *can* be told apart, from evidence that was measured:

| Signal | Command or event | Answered while the page is stuck? |
|---|---|---|
| Chrome's main process | `Browser.getVersion` | yes |
| The page target exists | `Browser.getWindowForTarget`, `Page.getNavigationHistory` | yes, so it proves nothing about the page's execution |
| The page executes | `Runtime.evaluate("1")` | **no**: times out |
| The page was closed | any page-session command | fails at once with "Session with given id not found" |
| The page crashed | `Inspector.targetCrashed` event | the capture wrote its warning 0.3 s after the crash; page commands then time out |
| A dialog blocks the page | `Page.javascriptDialogOpening` event | event in 2 ms; page commands time out until the dialog is closed |
| Busy versus blocked (hint only) | renderer CPU time from `SystemInfo.getProcessInfo` | a spinning page's renderer gains about 1 s of CPU per second; which renderer is the page cannot be proven |

**The recommendation [R].**

- An **independent page watchdog**, beside the existing heartbeat, not merged into it. Its classification needs several signals to agree: Chrome's main process answers, the page target exists, no known explanation such as a dialog applies, and repeated execution probes fail.
- **Staged outputs:**
  1. Observe only: statistics, with no session-format change.
  2. Annotate: a session warning that makes the generated test's coverage `incomplete` when the page never recovered.
  3. Optionally, end an unattended recording with a new, precise reason.
- **`browser_unresponsive` is not reused**: it keeps its A21 meaning.

**The proposed starting values [X]:** probe every 2 s, 4 s timeout, at most one probe in flight. A page is confirmed unresponsive after 20 s without execution evidence and at least 3 consecutive probe timeouts, with Chrome's main process answering throughout. In healthy recordings of the reference application the slowest probe took 316 ms (634 probes, idle and with every core busy). These values are **not validated** against real long-task distributions, headed Chrome, or other machines.

**Separately, independent of the production watchdog:**

- **Test helpers** get a cumulative deadline. Today `settle()` can retry a stuck page for about 4,000 s; the slowest healthy `settle` took 9 ms and the slowest `wait_for` 652 ms.
- **Chrome's own logging stays off.** With `--enable-logging=stderr`, console text, exception messages and full URLs with query tokens were written verbatim. With the recorder's current flags stderr held two unrelated lines, and nothing about a renderer crash.

**What this does not do.** It cannot detect every renderer hang, cannot say why a page hung, and would not explain the 2026-11-21 workflow-2 stall. That stall's end at about 1,490 s remains unexplained.

## 2. Evidence and observations from the current implementation

### 2.1 The existing liveness check [F]

- **The heartbeat** is a task in `run()`.
  - Every `HEARTBEAT_EVERY` (2 s), it calls `Browser.getVersion` with `HEARTBEAT_TIMEOUT` (4 s) ([capture.rs:29-30](../../crates/tf-capture/src/capture.rs:29), task at [capture.rs:443](../../crates/tf-capture/src/capture.rs:443)).
  - The command has no session: it goes to Chrome's main process.
- **The end condition:** the loop ends the session as `browser_unresponsive` when `last_pong.elapsed() > UNRESPONSIVE_AFTER` (10 s) ([capture.rs:32](../../crates/tf-capture/src/capture.rs:32), [capture.rs:474](../../crates/tf-capture/src/capture.rs:474)).
- **What resets `last_pong`:**
  - a heartbeat answer;
  - **any CDP event** ([capture.rs:483](../../crates/tf-capture/src/capture.rs:483), "any event proves the browser is alive");
  - the end of a wait for the session writer ([capture.rs:508](../../crates/tf-capture/src/capture.rs:508)), because while the loop waits it is not reading.
- **So `browser_unresponsive` means precisely:** the recorder received nothing at all from Chrome over the pipe for 10 s while it was listening.
  - That covers a hung main process, a stalled pipe, or a reader that stopped reading.
  - The pipe reader stops reading when the event queue is full; replies wait behind it ([cdp.rs:69](../../crates/tf-capture/src/cdp.rs:69)).
  - It does not by itself say which.
- **Every CDP call has a timeout:** `DEFAULT_TIMEOUT` is 10 s ([cdp.rs:15](../../crates/tf-capture/src/cdp.rs:15)). A timed-out call leaves no pending entry (`Slot`, `call_with` at [cdp.rs:144](../../crates/tf-capture/src/cdp.rs:144)).
- **A renderer crash is a warning, not an end:** `Inspector.targetCrashed` writes `renderer_crashed` ([capture.rs:499](../../crates/tf-capture/src/capture.rs:499)) and the recording continues.
- **A closed or detached page target is not handled at all,** and neither is a JavaScript dialog. `Inspector.targetCrashed` is the only target-lifecycle event the capture code handles; nothing in `tf-capture` mentions `Target.detachedFromTarget`, `Target.targetDestroyed` or `Page.javascriptDialogOpening`.

### 2.2 What A21 tests [F]

A21 (DESIGN.md, Acceptance criteria table, row A21) says: "With the Chrome process suspended, the recorder ends the session as `browser_unresponsive` within 15 s". Its three tests all suspend the **main** process (`browser_pid`):

- [record.rs:169](../../crates/tf-cli/tests/record.rs:169);
- `hung_browser_ends_the_capture_as_unresponsive` in `crates/tf-capture/tests/capture.rs`;
- `hung_browser_times_out_then_recovers` in `crates/tf-capture/tests/cdp.rs`.

DESIGN.md §5.4 says "If the browser stops answering for 10 s the session is ended as `browser_unresponsive`". That is true of the main process only. **No test covers a page whose renderer stops while the main process runs.**

### 2.3 How an abnormal end is treated downstream [F]

- **`EndReason`:** `stopped`, `browser_closed`, `browser_crashed`, `browser_unresponsive`, `interrupted` (tf-model, `pub enum EndReason`).
- **Generation:** any end other than `stopped` or `browser_closed` adds a "session end" warning and makes coverage `incomplete` ([tf-codegen lib.rs:467](../../crates/tf-codegen/src/lib.rs:467)). So does a `renderer_crashed`, `cross_origin_frame` or `web_socket_not_recorded` warning ([lib.rs:471](../../crates/tf-codegen/src/lib.rs:471)).
- **Verification:** the same set are reported as gaps, so the replay can never be a full pass ([tf-verify lib.rs:292](../../crates/tf-verify/src/lib.rs:292)).
- **Compatibility:** both enums are deserialized strictly. A new `EndReason` or `WarningCode` value is a session-format addition that older builds cannot read, the same consequence as `at_press_start` on Day 8.

### 2.4 Teardown [F]

- **On `stopped`:** `Browser.close` with a 3 s timeout, then `wait_or_kill(5 s)`.
- **On any other end:** the `Browser` is dropped, which kills the main process and deletes the profile ([capture.rs:533-541](../../crates/tf-capture/src/capture.rs:533); `Browser::drop` in [browser.rs:148](../../crates/tf-capture/src/browser.rs:148)).
- **The heartbeat task** is aborted after the loop ([capture.rs:513](../../crates/tf-capture/src/capture.rs:513)).
- **Job objects:** the CLI puts itself in a kill-on-close job object ([main.rs:99](../../crates/tf-cli/src/main.rs:99), [main.rs:147](../../crates/tf-cli/src/main.rs:147)). The `tf-cli` integration tests do not; only `crates/tf-capture/tests/browser.rs` and `crates/tf-verify/tests/job.rs` use one.

### 2.5 Chrome's stderr [F]

Chrome is started with `stderr(Stdio::null())` ([browser.rs:97](../../crates/tf-capture/src/browser.rs:97)). Nothing Chrome writes is kept.

### 2.6 The test helpers [F]

All in `crates/tf-capture/src/testkit.rs`:

- **`eval`** ([testkit.rs:145](../../crates/tf-capture/src/testkit.rs:145)) retries 60 times. Each `Runtime.evaluate` has the 10 s default timeout, so on a stuck page it panics after about 600 s.
- **`wait_for`** ([testkit.rs:159](../../crates/tf-capture/src/testkit.rs:159)) calls `eval` up to 300 times.
- **`settle`** ([testkit.rs:172](../../crates/tf-capture/src/testkit.rs:172)) calls `eval_recorder` up to 400 times. `eval_recorder` returns `None` on the first failed call, and `Page.getFrameTree` times out on a stuck page (E1). So `settle` waits about 400 × 10 s, roughly 4,000 s, before it panics.
- **Who ends a stuck recording in a test:** nothing in the harness has a deadline across calls. The recorder's own heartbeat keeps answering (section 2.1).

### 2.7 Who ends a recording today [F]

- **`traceforge record`** waits for Ctrl+C, the browser closing, or `--duration` ([main.rs:158-166](../../crates/tf-cli/src/main.rs:158)).
- **`--headless`** makes recordings without a visible browser possible. With a stuck page such a recording runs until Ctrl+C or `--duration`.
- **In tests,** the drive closure ends it ([record.rs:133](../../crates/tf-cli/src/record.rs:133)).

### 2.8 The investigation before this proposal (2026-11-21) [F]

- **Page process frozen (about 126 s each case):**
  - Cases: the page's renderer process suspended (in that run every renderer was suspended); a page script `for(;;){}`.
  - Every `Browser.getVersion` answered; every page `Runtime.evaluate` timed out. In neither case did the recording end by itself.
- **The same script for 1,700 s,** with a probe asking the page about every 10 s:
  - `Browser.getVersion` answered in 1 ms at every 60 s check.
  - One renderer gained about 60 s of CPU per minute.
  - The recording never ended by itself.
- **Reproduction:** 18 pairs of workflow 1 then a watched workflow-2 recording (36 recordings). Every workflow-2 recording finished normally in 16.4 to 16.9 s. **The stall was not reproduced.**
- **The stalled run** (DAY8.md, addendum, "The stalled run"):
  - It ended `browser_unresponsive` 1,499.85 s after it started, with 0 actions.
  - Its session's end record is stamped as the loop breaks ([capture.rs:528](../../crates/tf-capture/src/capture.rs:528)), so for about 1,490 s something kept `last_pong` fresh, and then nothing did.
  - **Its cause is unknown.** It is not used as evidence for any mechanism in this proposal.

### 2.9 Measurements made for this proposal (Appendix A has the method) [F]

**E1: which commands answer, per page state.** Each command sent once, all at once, 2 s timeout:

| Command | Answered by (inferred from this table) | Healthy | Script never returns | `alert()` open | Renderer suspended | Renderer crashed | Target closed | Lifecycle frozen | Main process suspended |
|---|---|---|---|---|---|---|---|---|---|
| `Browser.getVersion` | main process | ok 0 ms | ok | ok | ok | ok | ok | ok | TIMEOUT |
| `Target.getTargetInfo` | main process | ok | ok | ok | ok | ok | error "No target with given id found" | ok | TIMEOUT |
| `SystemInfo.getProcessInfo` | main process | ok | ok | ok | ok | ok | ok | ok | TIMEOUT |
| `Page.getNavigationHistory` (page session) | main process | ok | ok | ok | ok | ok | error "Session with given id not found." | ok | TIMEOUT |
| `Page.getFrameTree` | renderer | ok | TIMEOUT | TIMEOUT | TIMEOUT | TIMEOUT | session error | ok | TIMEOUT |
| `Runtime.getHeapUsage` | renderer | ok | TIMEOUT | TIMEOUT | TIMEOUT | TIMEOUT | session error | ok | TIMEOUT |
| `Runtime.getIsolateId` | renderer | ok | TIMEOUT | TIMEOUT | TIMEOUT | TIMEOUT | session error | ok | TIMEOUT |
| `Runtime.evaluate("1")`, main world | renderer | ok 2 ms | TIMEOUT | TIMEOUT | TIMEOUT | TIMEOUT | session error | ok | TIMEOUT |
| `Runtime.evaluate("1")`, recorder's world | renderer | ok 2 ms | TIMEOUT | TIMEOUT | TIMEOUT | TIMEOUT | session error | ok | TIMEOUT |

In the columns after "Healthy", plain "ok" means the command answered within 2 s. In those runs every such answer took 0 to 2 ms.

Also measured:

- `Browser.getWindowForTarget` answered in 0 to 1 ms with the page healthy and with it spinning. It returns window bounds only, no page data.
- `Runtime.terminateExecution` answered in 1 ms while the script spun and ended the script; the next evaluate answered in 1 ms. It is **destructive**: it kills the page's running script.
- **Not measured** (the matrix was not run in these states): `Browser.getWindowForTarget` with the renderer suspended, crashed or closed; `Runtime.terminateExecution` with the renderer suspended.

**E2: one long task of 8 s.** A probe every 500 ms, 2 s timeout each:

- Probes sent at +0.0 to +6.0 s timed out.
- Those sent at +6.5, +7.0 and +7.5 s were all answered at +8.0 s, queued behind the task.
- Every later probe answered in 1 to 3 ms.
- Queued commands run in order when the page frees; recovery is visible on the first probe after the task.

**E3: a JavaScript dialog.**

- `Page.javascriptDialogOpening` (type `alert`) arrived 2 ms after the `alert()` call. `Runtime.evaluate` then timed out (2 s).
- `Page.handleJavaScriptDialog` answered in 4 ms, the next evaluate in 4 ms, and `Page.javascriptDialogClosed` was seen.
- This was raw CDP with no recorder. With the recorder running (E1, "`alert()` open"), page commands timed out the same way.

**E4: renderer crash (`Page.crash`).**

- The capture wrote `renderer_crashed` 0.3 s later. Page commands then **timed out** (they did not fail), while main-process commands answered.
- The recording continued for 20 s until stopped. The stop took 295 ms.

**E5: the recorded page's target closed,** with a second tab keeping Chrome open:

- Every page-session command failed in 1 ms with "Session with given id not found."
- **The capture wrote nothing at all.** The recording continued 20 s until stopped; the stop took 989 ms.
- Whether Chrome sent `Target.detachedFromTarget` or `Target.targetDestroyed` was **not observed**: the capture loop consumes the events.

**E6: cleanup.**

| `stop()` with | Capture finished | Page renderer afterwards | Main process afterwards |
|---|---|---|---|
| a suspended page renderer | 388 ms | gone | gone |
| a spinning page | 332 ms | gone | gone |

**E7: probe latency on healthy recordings of the reference application.** `Runtime.evaluate("1")` every 250 ms with a 10 s timeout, beside the real recorder, both workflows:

| Condition | Recordings | Probes | Answered | Median | Slowest |
|---|---|---|---|---|---|
| Idle machine | 6 (3 of each workflow) | 419 | 419 | 1.0 to 1.2 ms | 162 ms |
| 24 threads spinning at normal priority, one per logical core | 3 | 215 | 215 | 1.4 to 2.1 ms | 316 ms |

- The slowest probe of every run was in the first second after the page loaded. The next slowest were spread through the steps.
- The workflow steps took 16.6 to 18.2 s in every run, idle or loaded.
- `Runtime.getHeapUsage` sent beside each probe had identical latencies: it runs on the same thread and adds no information.

**E8: navigations.** A probe every 50 ms for 6 s across a reload, a navigation and a document that took 3 s to arrive: 120 of 120 answered, slowest 46.7 ms, no "context" errors.

**E9: page frozen through the Page Lifecycle API** (`Page.setWebLifecycleState frozen`): every command still answered in 0 to 2 ms (E1, "Lifecycle frozen"). [H] Chrome's own freezing of background tabs uses the same "frozen" state. Whether it behaves the same with a CDP client attached was not measured (V20).

**E10: identifying the page's renderer.** While the page spun, one renderer gained 2.06 to 2.07 s of CPU in 2 s and the other five gained 0.00 s (3 runs). This identifies the page's renderer as a **test technique**. It is not a proof usable in production: SystemInfo does not map processes to targets.

**E11: test-helper durations in healthy runs** (workflows 1 and 2 idle, workflow 1 under load):

| Helper | Calls | Slowest |
|---|---|---|
| `settle` | 69 | 9 ms |
| `wait_for` | 22 | 652 ms |

**E12: Chrome's stderr.** Chrome started as `Browser::launch` starts it, with stderr kept in a file. The run covered a URL with a query token, `console.log`, `console.error`, an uncaught exception and a renderer crash, all with synthetic markers:

| Flags | Size | Content | Synthetic markers present |
|---|---|---|---|
| The recorder's current flags | 2 lines, 386 bytes | two "Missing value path for key Software\Google\Chrome\Extensions\…" errors; **nothing about the crash** | none of 5 |
| `--enable-logging=stderr --v=0` added | 7 lines | the above, plus `INFO:CONSOLE` lines with console text verbatim, the uncaught exception message, and the page URL **with its query token** | 4 of 5 (the token in the query, `console.log`, `console.error`, the exception; the `fetch` URL was not logged) |

## 3. Problem definition and scope

**The problem.** A recording can run indefinitely with a dead page, and the session says nothing about it. In unattended runs (`--headless`, tests) nobody notices. In attended runs the user may notice, but the session still ends `stopped`. From the code in section 2.3 (not run for this case), generation would then report `complete` coverage for a recording whose last minutes captured nothing.

**In scope:**

- detecting that the page stopped executing while Chrome's main process runs;
- distinguishing that from a hung main process (A21), a closed page, a crashed page, a blocked dialog and recorder backpressure;
- what the session should say, and whether the recording should end;
- deadlines in the test helpers;
- retaining Chrome's stderr in controlled runs.

**Out of scope:**

- explaining or fixing the 2026-11-21 stall;
- out-of-process iframes (a cross-origin frame's renderer; such frames are already not recorded and are flagged `cross_origin_frame`);
- service workers and other workers;
- headed-Chrome behaviour, which is unmeasured;
- A13, the press-start rule, locators, replay.

**What "page liveness" means here [R].** The page's main thread ran a task we asked it to run within a bounded time. It is measured by `Runtime.evaluate("1")` answered. It is **not** proven by:

- any command Chrome's main process answers: `Browser.getVersion`, `Target.getTargetInfo`, `Browser.getWindowForTarget` and `Page.getNavigationHistory` all answered with the page stuck (E1);
- CDP events about the page, such as Network events. Which process emits them was not measured, so they are not used as execution evidence.

The recorder's own binding messages (`Runtime.bindingCalled`, name `__tf`) **are** execution evidence, since the recorder's script ran to send them. They are passive and free.

## 4. Monitoring approaches compared

| | A. Main-process heartbeat (today) | B. Page-target heartbeat | C. Page execution probe | D. Combination (C gated by A and B, plus events) | E. In-page push heartbeat | F. OS process signals |
|---|---|---|---|---|---|---|
| **Measures** | Chrome's main process reads the pipe and answers | the page target and its CDP session exist in the main process | the page's main thread runs a task | all three, plus known explanations (dialog, crash, close) | the recorder's timer fired and its message got out | a process's CPU time, existence |
| **Busy versus dead page** | no | no (E1) | no: both time out (E1) | no from CDP; a CPU hint only (E10) | no | partly: CPU rising suggests busy, flat suggests blocked; cannot map the renderer to the page with certainty |
| **Renderer suspended** | answers (E1, investigation) | answers | times out | classified "page unresponsive" | messages stop | CPU flat |
| **Infinite loop** | answers | answers | times out | classified "page unresponsive" | messages stop | one renderer at about 1 s of CPU per s |
| **CDP stalled** (main process or pipe) | times out: A21 | times out | times out | yields to A21: no page verdict | messages stop arriving | unaffected |
| **Overhead** | one main-process call per 2 s | one per probe | one task of about 1 ms round trip per probe (E7) on the page's thread | sum of A to C | a timer and a binding call per period in the page; A29-relevant | one `SystemInfo` call when diagnosing |
| **False positives** | recorder not reading (handled, [capture.rs:508](../../crates/tf-capture/src/capture.rs:508)); [H] machine sleep | none for liveness (it cannot fail on a stuck page) | long tasks, dialogs, debugger pauses, recorder backpressure, overload | reduced: dialogs and backpressure explained, main-process and target failures excluded; long tasks and debugger pauses remain | as C, plus throttled or frozen timers in background tabs (E9: CDP still answered a frozen page; that page timers stop when frozen is the Page Lifecycle model, not measured here) | other processes' CPU, mapping errors |
| **Recovery** | next answer | next answer | next answer; queued probes drain at once (E2) | episode closed on first execution evidence | next message | n/a |
| **Complexity** | exists | small | small | moderate: a state machine | moderate, and in the page | high, Windows-specific |
| **Security and privacy** | no page data | `Page.getNavigationHistory` returns URLs: use `Browser.getWindowForTarget` (bounds only) | the expression is the literal `1`; no page object is touched; the result is discarded | as A to C; diagnostics hold no page data | binding traffic is page-adjacent; the page cannot call it (it is bound to the recorder's world) | process ids and CPU only |

Conclusions:

- **[F]** A and B alone cannot detect a stuck page with the main process alive: they kept answering (E1).
- E was not measured. By its design it fails exactly when C does, and it adds timer-based false positives.
- **[F]** C alone cannot tell a stuck page from a stalled pipe or a hung main process.
- **[R]** D is needed: C, interpreted only while A and B succeed, with events supplying the explanations C cannot.
- **[R]** F stays a diagnostic annotation.
- **[R]** E is not added. The binding messages the recorder already sends are used as passive evidence.

## 5. Recommended design [R]

**One new task beside the heartbeat in `run()`, the page watchdog.** It never blocks the capture loop. It reports results over a bounded channel with `try_send`, exactly like the heartbeat's pong channel ([capture.rs:443-453](../../crates/tf-capture/src/capture.rs:443)).

1. **Probe.**
   - `Runtime.evaluate` on the page session with `{"expression": "1", "returnByValue": true, "silent": true}`, with no `contextId`, so it uses the main world's default context. That context survived reloads and navigations in E8 without errors.
   - **At most one probe in flight.** The next is sent one interval after the previous one answered or timed out.
   - A timed-out probe stays queued in the stuck renderer and runs when it frees (E2), so queued probes accumulate at one per probe period, about one per 6 s. Each is a trivial evaluation of `1`.
   - [X] After confirmation, the watchdog probes every 10 s instead, which bounds that accumulation further.
2. **Passive evidence.**
   - Any `Runtime.bindingCalled` from the recorder (`__tf`) counts as execution evidence at the time it was received.
   - The capture loop already sees these ([capture.rs:486](../../crates/tf-capture/src/capture.rs:486)). It records the time; it sends nothing.
3. **Gates, re-evaluated before any verdict:**
   - **Main process:** a heartbeat answer within the last `HEARTBEAT_TIMEOUT` plus `HEARTBEAT_EVERY` (6 s). If the main process is silent, A21's path decides and the page watchdog says nothing.
   - **Recorder listening:** no wait for the session writer overlapped the probe's window. The same rule as [capture.rs:508](../../crates/tf-capture/src/capture.rs:508): while the loop was not reading, replies may have been held in the pipe.
   - **Page target present:** `Browser.getWindowForTarget` for the recorded target answers (main process, bounds only, no page data; E1 and section 2.9). Sent only once a probe has failed, not every interval.
4. **Explanations, from events the capture loop already receives** (it enables `Page`, `Runtime` and `Inspector`, [capture.rs:142-150](../../crates/tf-capture/src/capture.rs:142)):
   - `Page.javascriptDialogOpening` and `Page.javascriptDialogClosed` (E3). The `Page.handleJavaScriptDialog` command is never sent: that would change what the page does.
   - `Inspector.targetCrashed` (E4).
   - A probe failing with "Session with given id not found" (E5), and, **to be validated**, `Target.detachedFromTarget` and `Target.targetDestroyed` for the recorded session or target.
5. **Diagnosis at confirmation (annotation only, never a decision input):**
   - Two `SystemInfo.getProcessInfo` samples 2 s apart.
   - Recorded as "a renderer gained N s of CPU in 2 s", or "no renderer gained CPU". From E10: busy, or blocked or suspended.
   - **Not** "the page's renderer", which cannot be proven.
6. **Outputs, staged (section 8).**
7. **Lifetime.** The watchdog is aborted where the heartbeat is ([capture.rs:513](../../crates/tf-capture/src/capture.rs:513)). An in-flight probe is a `call_with` with a hard timeout. Dropping it removes its pending entry (cdp.rs `Slot`). Cleanup therefore cannot wait on the page.
8. **Unchanged:** the heartbeat, `UNRESPONSIVE_AFTER`, the meaning of `browser_unresponsive`, the events, the session writer.

## 6. Proposed state machine [R]

States:

- **HEALTHY:** execution evidence (an answered probe, or a binding message) within the last probe interval plus probe timeout.
- **SUSPECTED:** the last probe timed out. Main process answering, recorder listening, no explanation applies. Nothing is written.
- **CONFIRMED:** page unresponsive. The rule is below.
- **RECOVERING:** the first execution evidence after SUSPECTED or CONFIRMED. A transient state that closes the episode and returns to HEALTHY.
- **INDETERMINATE:** the evidence cannot support a page verdict:
  - the main process is silent (A21's domain);
  - the recorder was not listening;
  - a probe failed with an unexpected error;
  - the target check itself timed out.
- **Explained states** (each suspends the page verdict):
  - **DIALOG:** a JavaScript dialog is open.
  - **CRASHED:** after `Inspector.targetCrashed`.
  - **DETACHED:** the page target is gone. Terminal for this page.

```
                 probe timeout, gates pass                 silence >= T_confirm and
   HEALTHY ───────────────────────────────────► SUSPECTED ──── >= N timeouts, gates pass ──► CONFIRMED
     ▲  ▲                                          │                                            │
     │  └──────────── execution evidence ──────────┘                                            │
     │                                                                                          │
     └── RECOVERING ◄──────────────────────── execution evidence ───────────────────────────────┘
                                                                                                │
   any state ── main process silent / recorder not listening / unexpected error ──► INDETERMINATE │
   any state ── dialog opening ──► DIALOG ── dialog closed + evidence ──► HEALTHY                │
   any state ── targetCrashed ──► CRASHED ── new context + evidence ──► HEALTHY                  │
   any state ── session not found / target gone ──► DETACHED (terminal)                          │
                                                    CONFIRMED for >= T_end, Stage 3 only ──► end recording
```

Transitions, with the evidence each requires:

| From | To | Required evidence |
|---|---|---|
| HEALTHY | SUSPECTED | a probe timed out, **and** the main-process gate, **and** the recorder-listening gate held for that probe's window, **and** no dialog, crash or detach is known |
| SUSPECTED | HEALTHY | any execution evidence; nothing is written, a counter in the statistics is incremented |
| SUSPECTED | CONFIRMED | no execution evidence for `T_confirm`, **and** at least `N_confirm` consecutive probes each **sent and timed out**, **and** the gates held for every one of them, **and** the target check answered |
| CONFIRMED | RECOVERING then HEALTHY | any execution evidence; the episode is closed with its duration |
| any | INDETERMINATE | the main-process gate or the listening gate failed, or a probe returned an error that is neither a timeout nor "session not found", or the target check timed out. The episode in progress, if any, is left open with its reason; no new verdict is made |
| INDETERMINATE | HEALTHY | execution evidence |
| INDETERMINATE | SUSPECTED | the gates hold again **and** a probe sent after that times out (counting restarts) |
| any | DIALOG | `Page.javascriptDialogOpening` |
| DIALOG | HEALTHY | `Page.javascriptDialogClosed` then execution evidence; timeouts while a dialog was open are not counted |
| any | CRASHED | `Inspector.targetCrashed` (the existing `renderer_crashed` warning is written as today); page probes are paused |
| CRASHED | HEALTHY | a new execution context (`Runtime.executionContextCreated` for the top frame, which the capture already receives) and execution evidence. Page probes resume after the context event; the user may have reloaded |
| any | DETACHED | a probe error "Session with given id not found", or (to be validated) a detach or destroy event for the recorded session or target |
| CONFIRMED | (end) | Stage 3 only: CONFIRMED continuously for `T_end` |

Two rules against false confirmation [R]:

- **Count probes, not elapsed time.** Confirmation needs `N_confirm` probes that were each sent and each timed out, not only a large `elapsed()`.
  - [H] If the machine sleeps, an `Instant`-based silence could appear long on waking. Probes sent after waking would answer, so counting probes protects the page verdict.
  - Whether Windows sleep affects the existing `last_pong` check is unverified (section 12).
- **Gates are re-checked at each transition,** not cached from the first suspicion.

**Different thresholds per failure type? [R]**

- No different numbers for "busy" and "blocked": CDP cannot tell them apart (E1).
- Dialog, crash and detach need no threshold: they are signalled by events or errors, not inferred from silence.

## 7. Threshold proposal and rationale

| Parameter | Start value | Basis | Status |
|---|---|---|---|
| Probe interval | 2 s | Same cadence as `HEARTBEAT_EVERY` ([capture.rs:29](../../crates/tf-capture/src/capture.rs:29)); one probe costs about 1 ms round trip (E7) | [X] effect on A13 not measured |
| Probe timeout | 4 s | Same as `HEARTBEAT_TIMEOUT` ([capture.rs:30](../../crates/tf-capture/src/capture.rs:30)); 12.7 times the slowest healthy probe (316 ms of 634, E7) | [X] one machine, one application, headless |
| Probes in flight | at most 1 | E2: timed-out commands stay queued and all run when the page frees; one in flight bounds the queue's growth to one per probe period | [R] design rule |
| Probe interval once CONFIRMED | 10 s | Bounds the queued probes in a page that stays stuck; recovery is still seen within 10 s | [X] |
| Suspicion | 1 probe timeout | Cheap and silent: nothing is written | [X] |
| `T_confirm` (silence) | 20 s | Twice `UNRESPONSIVE_AFTER`; well above E2's 8 s long task; detection then within about 24 s (20 s plus one probe timeout), comparable to A21's 15 s | [X] **not validated** against real long tasks: the reference application's longest probe was 316 ms, which says nothing about heavier applications |
| `N_confirm` | 3 consecutive timeouts | With a 2 s interval and 4 s timeout, 3 timeouts span at least 16 s; required in addition to `T_confirm` (sleep rule, section 6) | [X] |
| Recovery | 1 execution evidence | An answered evaluate proves the main thread ran a task | [R] |
| Episode merge | episodes less than 10 s apart are one episode | Limits flapping output (V10) | [X] |
| `T_end` (Stage 3 only) | 60 s of CONFIRMED | A policy choice: three times `T_confirm`, so that a confirmed episode has had two more chances to recover | [X] **a policy value, not a measurement**; owner decision (section 16) |
| Main-process gate | heartbeat answered within the last 6 s | `HEARTBEAT_EVERY` plus `HEARTBEAT_TIMEOUT` | [R] derived |
| Diagnosis sampling | 2 samples, 2 s apart | E10 separated the spinning renderer at that spacing | [X] annotation only |

**None of these thresholds is a reliability guarantee.** The validation plan (section 11) states what each must survive before the implementation can claim it.

## 8. Recording termination and status semantics

### 8.1 Behaviour per case [R]

| Case | Watchdog state | Recording | Session (Stage 2) | Notes |
|---|---|---|---|---|
| Main process responds, page responds | HEALTHY | continues | nothing | today's behaviour |
| Main process responds, page temporarily delayed (under `T_confirm`) | SUSPECTED, then HEALTHY | continues | nothing; a statistics counter | E2's 8 s task is this case |
| Main process responds, page repeatedly fails (over `T_confirm`) | CONFIRMED | continues (Stages 1 and 2); ends after `T_end` if Stage 3 is enabled and the recording is unattended | `page_unresponsive` warning with start, duration, whether it recovered, the CPU annotation | |
| Page target responds, page execution blocked | as the line above | as above | as above | E1: the target check answers while the probe times out; that is exactly the "page unresponsive" signature |
| Main process stops responding | INDETERMINATE | ends `browser_unresponsive` after 10 s, **unchanged** (A21) | as today | the page watchdog adds nothing |
| Page target disappears | DETACHED | Stage 2: warning `page_closed`; ending it is a separate decision (section 8.2) | warning | today: nothing written at all (E5) |
| The page probe itself times out | SUSPECTED if the gates hold, else INDETERMINATE | continues | nothing unless confirmed | the main-process heartbeat timing out is the "main process stops responding" line |
| Page recovers before the threshold | HEALTHY | continues | nothing | |
| Page recovers after confirmation | RECOVERING, then HEALTHY | continues | the episode, closed, with its duration | |
| No trustworthy diagnosis | INDETERMINATE | continues | Stage 2: if INDETERMINATE lasted at least `T_confirm`, a `page_liveness_unknown` note with its reason | never a termination |
| Dialog open | DIALOG | continues | nothing (dialogs are user interaction, not a failure) | E3 |
| Renderer crashed | CRASHED | continues | `renderer_crashed`, as today | E4; not reclassified as unresponsive |

**Why not end on page evidence by default [R]:**

- **Ending is the irreversible action.** A false end destroys the rest of a user's recording.
- **The known false-positive sources for "page unresponsive" cannot be excluded by CDP:**
  - legitimate long tasks;
  - a user paused in the debugger of their own DevTools;
  - UI the recorder cannot see.
- **A warning is cheap to be wrong about,** and it still changes what generation and replay claim: an episode open at the end makes coverage `incomplete`.
- **Unattended runs have bounds already:** `--duration` and test deadlines.

### 8.2 Proposed status changes, identified separately (not part of this task)

Each is a session-format addition: older builds cannot read a session that holds it (section 2.3). Each needs its own approval.

1. **`WarningCode::PageUnresponsive`** (Stage 2).
   - Detail: offset of the last execution evidence, duration, `recovered` or `open at end`, CPU annotation. No URL, title or page data.
   - Generation and verification: an episode **open at the end** makes coverage `incomplete`, like `renderer_crashed`. A recovered episode is a warning only. Whether recovered episodes should also make coverage incomplete is an open question (section 16).
2. **`WarningCode::PageClosed`** (Stage 2): the recorded page went away while Chrome kept running.
3. **`WarningCode::PageLivenessUnknown`** (Stage 2): INDETERMINATE for at least `T_confirm`. It would sit with the other gap codes in the same lists.
4. **`EndReason::PageUnresponsive`** (Stage 3 only): never `browser_unresponsive`. That reason keeps its A21 meaning: nothing at all from Chrome for 10 s.
5. **Possibly `EndReason::PageClosed`:** whether a closed page should end the recording, as closing the browser does (`browser_closed`), is an owner decision.

DESIGN.md wording [R]:

- §5.4's "If the browser stops answering" should say "Chrome's main process".
- A21's row should keep its test and gain a sentence that it does not cover the page's renderer.

That is a documentation clarification for a later approved change, not made here.

## 9. Test-harness deadline proposal (independent of the production watchdog)

**The problem [F].** `wait_for`, `settle`, `eval` and `eval_recorder` bound their **iterations**, not their **time**, and each iteration can take a full 10 s CDP timeout. On a stuck page, `settle` alone waits about 4,000 s (section 2.6).

**Proposal [R]:**

1. **A cumulative deadline.**
   - Each helper computes `deadline = now + budget` on entry.
   - Every CDP call inside it uses `min(10 s, deadline - now)` as its timeout.
   - Its retry loops end at the deadline. Iteration counts become a secondary bound.
   - Helpers that call helpers (`hover_at` calls `settle`; the reference tests' `person_clicks` calls both) pass the remaining time down, never a fresh budget.
2. **A drive deadline** for the long reference-application tests: the whole drive closure inside `tokio::time::timeout`.
3. **At expiry:** the test **fails by panicking**. It does not abort the process, so unwinding runs the `Drop` of `Server`, `Proc` and the capture task's `Browser`. The panic message holds a snapshot of:
   - what was being waited for (the expression or selector), the budget, the time spent;
   - the time since the page last answered, and since the recorder last sent a message, if known;
   - one `Browser.getVersion` (2 s), one page `Runtime.evaluate("1")` (2 s), and one `Browser.getWindowForTarget` (2 s): the section 2.9 signature in three lines;
   - two `SystemInfo.getProcessInfo` samples 1 s apart (CPU per process type);
   - `cdp.pending()`;
   - whether a dialog was announced, if the helper can see events;
   - the snapshot never evaluates page content and never prints values typed into fields.
4. **No orphans.**
   - [H] Unwinding a `#[tokio::test]` drops its runtime, its tasks and with them the `Browser`, which kills Chrome (section 2.4). This is **not verified** for the panic path; V14 verifies it.
   - [R] Test binaries that start Chrome or Node should call `kill_children_on_exit()`, as the CLI does. Then even an aborted test process leaves nothing running. Only two test files do today (section 2.4).
5. **Kept apart from production.**
   - Harness budgets are testkit constants with their own names. They never reference `tf_capture::capture` constants, and changing one never changes the other.
   - A test that wants to **observe** the production watchdog's verdict waits with an explicit budget longer than `T_confirm` plus one probe, e.g. 45 s. The default helper budget is not used for that.
6. **Starting budgets [X]:**
   - **`wait_for`, `settle`, `eval`: 30 s each.**
     - The slowest healthy calls were 652 ms and 9 ms (E11), so the margin is at least 46 times.
     - A stuck page then fails a test in about 30 s instead of 600 to 4,000 s.
   - **Drive deadline for the reference workflows: 120 s.**
     - The steps took 16.4 to 18.2 s, so the margin is at least 6.5 times.
   - **Validation:** the budgets are validated by running the full suite and the reference workflows 10 times each and recording each helper's maximum (V15).
   - If a healthy run comes within a factor of 5 of a budget, that is reported for a decision. Like every timing threshold, a budget is not relaxed without approval.

## 10. Diagnostics and logging proposal

**Evidence [F] (E12):**

- With the recorder's flags, Chrome's stderr is nearly empty: 2 unrelated lines, none about a renderer crash. Its diagnostic value is low and so is its risk.
- With `--enable-logging=stderr` it holds console text, exception messages and URLs with query strings: recorded data, unredacted.

**Proposal [R]:**

1. **Never pass Chrome logging flags** (`--enable-logging`, `--v`, `--vmodule`, `--log-file`) in production. In tests, only behind an explicit opt-in, and only with synthetic data.
2. **Capture stderr with the default flags:**
   - **in tests, by default:** a bounded ring buffer (the last 64 KB [X]), written to the test's own temporary directory **only when the test fails**, and checked with the existing seeded-secret scan before it is printed;
   - **in production, opt-in only:** a `--diagnostics` switch; the same bound; written to `<data dir>/diagnostics/<session id>.stderr.txt`, outside the session and outside the generated project; passed through the redactor's string rules first. Never uploaded, never inside an export.
   - [H] Default-flag stderr can contain local paths, for example the profile directory, which holds the Windows user name; this is why production stays opt-in.
3. **TraceForge's own liveness log is the more useful diagnostic.** It records:
   - watchdog transitions with monotonic offsets;
   - probe round-trip time (minimum, median, maximum per minute);
   - gate results;
   - CPU-annotation samples (process type, CPU seconds);
   - `cdp.pending()`;
   - backpressure waits.

   **Content rules:** no URLs, titles, DOM, console text, field values, headers or bodies; process ids and counts only.
   - **Stage 1:** the record summary and `Stats` (in memory; no session-format change, like `locators_at_press` on Day 8).
   - **With `--diagnostics`:** a JSON sidecar beside the stderr file, keyed by the session id (the session directory name).
4. **Association with a recording** is by session id only. The session itself never references the diagnostics files, so sharing a session never shares them.

## 11. Validation matrix

Every row runs on a prepared machine where timing matters, states its sample size, and records both **detection** and **false positives**. "Run" means the stated number of repetitions. Rows marked "unit" use a simulated clock and a fake CDP, needed where a condition cannot be induced in Chrome.

| # | Case | Induced by | Runs | Must detect | Must not | Measured |
|---|---|---|---|---|---|---|
| V1 | Healthy reference recordings | workflows 1 and 2, idle machine | 10 each | — | any CONFIRMED; any SUSPECTED written to the session | probe RTT distribution; suspicion count |
| V2 | Healthy under CPU contention | V1 with one spinning thread per logical core, and again at above-normal priority | 5 each | — | any CONFIRMED | RTT maximum; suspicion count (E7 saw none) |
| V3 | Temporarily delayed page | one long task of 3, 8, 12 and 15 s (silence counts from the last evidence, up to one interval before the task, so tasks stay at least 5 s under `T_confirm`) | 5 each | SUSPECTED for the longer ones | CONFIRMED for any | time from task end to HEALTHY |
| V4 | Delay just over the threshold | long task of 25 s | 5 | CONFIRMED, then RECOVERING within one probe interval of the task's end | a second episode | confirmation time |
| V5 | Infinite loop | `for(;;){}` in the main world, and in the recorder's world | 5 each | CONFIRMED within `T_confirm` + 4 s; CPU annotation "a renderer gained ≈2 s in 2 s" | `browser_unresponsive` | detection time |
| V6 | Suspended renderer | the page's renderer identified by CPU (E10), then suspended for 30 s and 120 s | 5 each | CONFIRMED; CPU annotation "no renderer gained CPU" | `browser_unresponsive` | detection time |
| V7 | Renderer recovery | V6 resumed before and after confirmation; V5 ended by a `Runtime.terminateExecution` from the test | 5 each | the episode closed with the right duration | an episode left open | recovery latency |
| V8 | Page-target CDP timeout with the renderer fine | cannot be induced in Chrome by the means used here | unit | INDETERMINATE (target check timed out) | CONFIRMED | — |
| V9 | Main-process failure | suspend `browser_pid` (the A21 test) | A21's own runs, unchanged | `browser_unresponsive` within 15 s, unchanged | any page warning | A21's figure |
| V10 | Repeated probe failures | (a) stalls of 5 s every 10 s for 2 min; (b) stalls of 25 s with 15 s between; (c) stalls of 25 s with 5 s between | 3 each | (b) one episode per stall; (c) the stalls merged into one episode | any episode for (a); any termination | episode count |
| V11 | Dialogs | `alert`, `confirm`, `prompt`, `beforeunload` held open for 60 s | 3 each | DIALOG | CONFIRMED | — |
| V12 | Crash and close | `Page.crash`; closing the target with another tab open; closing the only tab | 3 each | CRASHED (then HEALTHY after a reload); DETACHED in 1 probe interval; `browser_closed` as today for the only tab | a `page_unresponsive` verdict | detection time; whether detach and destroy events arrive |
| V13 | Navigation churn and frozen lifecycle | E8's sequence repeated for 2 min; `Page.setWebLifecycleState frozen` for 60 s | 3 each | — | any SUSPECTED | — |
| V14 | Watchdog cleanup | `stop()` in each state (HEALTHY, SUSPECTED, CONFIRMED, DIALOG, CRASHED); end while a probe is in flight; a test-helper deadline expiring | 5 each | — | stop slower than today's bound (3 s close + 5 s kill); any surviving Chrome or Node process (`pid_alive` on main and renderer pids); `cdp.pending() != 0` after stop | stop time |
| V15 | Harness deadlines | full suite and both workflows | 10 each | — | any helper over a fifth of its budget | per-helper maximum |
| V16 | Session finalization and recovery | episodes open and closed at the end; the recorder process killed during CONFIRMED, then `traceforge recover` | 3 each | a valid finalized session; recovery gives `recovered_session`, the episode with no end, `interrupted` | an unreadable session | — |
| V17 | Capture loop not blocked | the page stuck for 60 s straight after the test app's burst button has sent its API calls | 3 | — | a loop tick gap over 100 ms [X]; any lost exchange (completeness against the server counter, as in DESIGN.md's ledger) | tick gap maximum |
| V18 | Recorder overhead | A29 assertions in all existing tests; A13 with the watchdog on and off, **A13's methodology and thresholds unchanged**, on a prepared machine | as A13 defines | — | any A29 handler over 2 ms; A13 outside its budgets | A29 maxima; A13 figures |
| V19 | Machine sleep | headed laptop, recording, sleep for 2 min, wake | 3 | — | CONFIRMED on waking (probes answer) | [H] also check whether the existing check ends `browser_unresponsive` on wake |
| V20 | Headed specifics | recorded tab in the background for 6 min; window minimized; the user's own DevTools paused at a breakpoint | 3 each | the breakpoint: expected CONFIRMED, documented as a known false positive | CONFIRMED for background and minimized | — |
| V21 | Privacy of outputs | every row above with seeded secrets in URLs, console and fields | all | — | any seeded secret in warnings, `Stats`, summaries, diagnostics or stderr captures | seeded-secret scan |

## 12. Risks, limitations and mitigations

| Risk | Kind | Mitigation | Residual |
|---|---|---|---|
| False termination of a recording | false positive | No termination in Stages 1 and 2; Stage 3 only for unattended recordings, after `T_end`, with its own reason | a legitimate task longer than `T_end` in an unattended run ends it |
| A legitimately long task flagged | false positive | `T_confirm` 20 s; a warning, not an end; recovery closes the episode | heavier applications than the reference one are unmeasured |
| The user's debugger paused at a breakpoint | false positive | none from CDP without enabling `Debugger` on the recorder's session, which is not proposed (cost, side effects) | documented (V20) |
| Missed hang: the page answers probes but is wrong (for example, a stuck `requestAnimationFrame` loop that yields) | missed | none: that is not unresponsiveness | out of scope |
| Missed hang inside an out-of-process iframe | missed | none; those frames are already flagged `cross_origin_frame` | out of scope |
| Busy and blocked indistinguishable | limitation | CPU annotation as a hint, never a decision | the annotation can name the wrong renderer if several are busy |
| Renderer suspension behaves differently from real hangs | test validity | V5 and V6 cover both a busy and a suspended renderer; real hangs are neither exactly | [F] in the investigation, when every renderer was suspended, one could no longer be opened when the probe tried to resume it: it had exited, for a reason not checked. Suspending only the page's renderer resumed cleanly (E1) |
| CDP behaviour during a busy renderer | dependency | E1 measured it for Chrome 158; the probe uses only `Runtime.evaluate` | other Chrome versions: rerun E1 when Chrome changes major version |
| Recorder backpressure read as a page hang | false positive | the recorder-listening gate (section 5, item 3) | — |
| Machine sleep or clock jumps | false positive | count probes, not elapsed time | [H] the existing `last_pong` check may have this exposure; unverified (V19) |
| The watchdog blocks or slows the capture loop | interaction | a separate task, `try_send`, one probe in flight | V17 |
| Overhead and A13 | interaction | 1 probe per 2 s, about 1 ms round trip (E7) | unmeasured under A13 (V18) |
| Races between termination, recovery and finalization | correctness | the loop decides once; the watchdog is aborted before finalization; an episode open at the end is written "open at end", never guessed closed | V14, V16 |
| Diagnostic data exposure | privacy | no page data in watchdog outputs; Chrome logging flags never in production; stderr opt-in, bounded, redacted, outside the session | V21 |
| The watchdog cannot detect every failure | limitation | stated in DESIGN.md and in the warning's wording ("the page did not answer for N s"), never "the page hung because…" | — |
| The original 2026-11-21 stall | unknown | not used as evidence; the watchdog would report a page-level episode **if** that was what happened, and says nothing about what ended it at 1,490 s | unexplained |

## 13. Alternatives considered

1. **Extend the existing heartbeat to require page answers** (one watchdog, `browser_unresponsive` on page silence).
   - For: smallest change; no new reasons.
   - Against: conflates three failure classes into one reason. It ends the recording on any long task or open dialog, 10 s after it starts. It changes A21's meaning silently.
   - **Rejected.**
2. **Independent page watchdog with gates and staged outputs** (this proposal).
   - For: precise semantics; conservative by default; each stage separately approvable.
   - Against: a state machine and, from Stage 2, session-format additions.
   - **Recommended.**
3. **In-page push heartbeat** from the recorder (a timer posting through the `__tf` binding).
   - For: measures the page's task scheduling with no CDP command.
   - Against: page timers are throttled in background tabs and do not run in frozen pages (the Page Lifecycle model; not measured here), while CDP still answered a frozen page (E9). It puts periodic work in the page (A29 surface). It is no better than the pull probe at telling busy from blocked.
   - **Rejected,** except that existing binding messages count as passive evidence.
4. **OS-level signals** (per-process CPU, Windows hung-window detection).
   - For: independent of CDP.
   - Against: headless has no window; renderer-to-page mapping is unprovable (E10); Windows-specific.
   - **Diagnostic annotation only.**
5. **Do nothing in production;** add only test deadlines and document A21's scope.
   - For: no risk to recordings; cheapest.
   - Against: unattended recordings run to `--duration` with a dead page, and the session still claims `complete` coverage.
   - **Viable minimal alternative.** It is Phase 0 of this proposal on its own.
6. **Destructive recovery** (`Runtime.terminateExecution` on a confirmed page; it answered in 1 ms while the script spun, E1).
   - For: could restore a spinning page.
   - Against: it changes the application's behaviour under recording. It kills the user's script.
   - **Rejected for production;** allowed in tests (V7).

## 14. Implementation phases

Each phase is separately approvable and ends with its validation rows passing.

| Phase | Content | Session format | Status semantics | Validation |
|---|---|---|---|---|
| 0 | Test-harness deadlines, expiry snapshot, `kill_children_on_exit()` in test binaries that start Chrome or Node | none | none | V14 (deadline part), V15 |
| 1 | Page watchdog, observe only: probe, gates, explanations, state machine, `Stats` and record-summary counters (episodes, longest silence, suspicions, RTT maximum); nothing written to the session | none | none | V1 to V7, V9 to V14, V17, V18 |
| 2 | Annotation: `page_unresponsive`, `page_closed`, `page_liveness_unknown` warnings; generation and verification gap lists; DESIGN.md A21 and §5.4 wording; a new acceptance row | **addition** (older builds cannot read sessions holding the new codes) | coverage `incomplete` for an episode open at the end | V16, V21, plus Phase 1's rows re-run |
| 3 (optional) | End unattended recordings after `T_end` with `page_unresponsive` | **addition** | new end reason | V4, V5, V6 with termination; V20 |
| 4 (optional) | `--diagnostics`: stderr ring buffer and liveness sidecar | none (sidecar outside the session) | none | V21 |

Files a Phase 1 implementation would touch:

- `crates/tf-capture/src/capture.rs`: the task, the loop's gates, events;
- `crates/tf-capture/src/network.rs`: `Stats`;
- `crates/tf-cli/src/main.rs`: summary;
- a new `crates/tf-capture/tests/liveness.rs` with its own ports;
- a `crates/tf-cli/tests/record.rs` case.

Phase 2 adds `crates/tf-model/src/lib.rs`, `crates/tf-codegen/src/lib.rs` and `crates/tf-verify/src/lib.rs`.

## 15. Acceptance criteria for a future implementation task

A Phase 1 to 2 implementation is acceptable only if, on a prepared machine:

1. **Detection:**
   - With an infinite loop (V5) or a suspended renderer (V6), CONFIRMED is reached within `T_confirm` + 4 s of the page's last execution evidence in 5 of 5 runs of each, with the main process answering throughout.
   - Phase 2: the session holds `page_unresponsive` with the duration.
2. **No false confirmation:**
   - zero CONFIRMED in V1 (20 runs), V2 (10 runs), V3, V11, V13 and the background and minimized cases of V20;
   - every suspicion in V1 and V2 is counted and reported.
3. **Recovery:** in V4 and V7 every episode is closed within one probe interval of the page answering again (10 s once confirmed), and its duration is within that interval of the true stall.
4. **A21 unchanged:** V9 ends `browser_unresponsive` within 15 s with no page warning. The existing A21 tests pass unmodified.
5. **Explained states:** V11 never confirms. In V12, a crash is CRASHED and never `page_unresponsive`, and a closed target is DETACHED within one probe interval.
6. **Cleanup:** in V14, stop time is within today's bound in every state, no Chrome or Node process survives, and `cdp.pending()` is 0.
7. **The loop is not blocked:** in V17, no exchange is lost, and the tick gap stays within the bound set for that row.
8. **Overhead:** A29 maxima stay under 2 ms in every existing test. A13 is measured with its methodology and thresholds unchanged, and the result is reported as it is: a failure is reported, not explained away.
9. **Privacy:** V21 finds no seeded secret anywhere the watchdog writes.
10. **Honesty of wording:** no output says why a page hung; outputs say what was observed and for how long.
11. **Format discipline:** Phase 1 leaves the session format unchanged: a session recorded with it uses only record kinds and values that exist at `cc31859`, and a build at `cc31859` reads it. Phase 2's additions are listed in DESIGN.md with their compatibility consequence.

## 16. Explicit unresolved questions

1. **Termination policy:**
   - Should any recording end on page evidence? If so, which ones count as unattended (`--headless`, `--headless --duration`, test drives)?
   - Is 60 s (`T_end`) the right policy value?
2. **New reasons:** are `page_unresponsive` (end) and `page_unresponsive`, `page_closed`, `page_liveness_unknown` (warnings) the right names? Is the session-format addition acceptable?
3. **Recovered episodes:** should a recovered episode make coverage `incomplete`, or remain a warning? The recording during the episode captured no page events.
4. **A closed page:** should closing the recorded page while Chrome keeps running end the recording, like closing the browser?
5. **Headed behaviour** is unmeasured: background-tab freezing and throttling with a CDP client attached, the user's debugger, the print dialog, Chrome's own "page unresponsive" prompt.
6. **Machine sleep:** does the existing `last_pong` check end recordings as `browser_unresponsive` after a laptop sleeps? This is a possible pre-existing issue, not established.
7. **Detach events:** does Chrome send `Target.detachedFromTarget` or `Target.targetDestroyed` for the recorded page when it is closed (E5 could not observe it)?
8. **Diagnostics:** should stderr capture be on by default in tests (recommended) and opt-in in production (recommended)? Where should the opt-in sidecar live?
9. **Other machines and Chrome versions:** the probe-latency evidence is one machine and Chrome 158. How many environments must V1 and V2 cover before `T_confirm` is accepted?
10. **The 2026-11-21 stall:** it remains unexplained. Whether its first 1,490 s were a page-level stall is unknown; why it ended then is unknown. Stage 1's statistics would show a page-level episode in such a run; nothing proposed here would explain it.

## Appendix A: how the evidence was gathered

**The tooling:**

- A scratch Rust crate outside the repository. It used `tf-capture` (with `testkit`) and `tf-model` from this repository by path, at `cc31859`, with the repository's `Cargo.lock` and its own target directory. It was deleted afterwards.
- The repository was not modified. Running the reference application reset and changed `reference/rwa/data/database.json` from its seed, exactly as every reference-application test does; that file is git-ignored.

**Common to most experiments:**

- **The page:** the test application (`spikes/app/server.js`) or the reference application (`reference/rwa` at `0729f68`, its API and its static build, started as `rwa_up` starts them).
- **The capture:** started with `tf_capture::capture::start` and default options, so the real recorder, Fetch interception and locator engine were active. Its event stream was drained throughout: an undrained stream makes the capture stop reading Chrome, which would have made every probe time out.

**Per experiment:**

- **E1:**
  - The commands in the table, sent at once with a 2 s timeout each, in each state.
  - "Script never returns": `Runtime.evaluate("for(;;){}")` sent without waiting.
  - "Renderer suspended": `NtSuspendProcess` on the renderer identified by E10.
  - "`alert()` open": `alert('liveness probe')` sent without waiting.
  - "Lifecycle frozen": `Page.setWebLifecycleState {state: "frozen"}`.
  - "Main process suspended": `NtSuspendProcess` on `browser_pid` for about 2 s.
  - "Crashed": `Page.crash`.
  - "Target closed": `Target.closeTarget` with a second tab created first.
- **E2:** `(()=>{const t=Date.now();while(Date.now()-t<8000){}})()` sent without waiting; 24 probes at 500 ms spacing, 2 s timeout each, sent independently.
- **E3:** raw CDP (`Browser::launch`, `Cdp::connect`, `Page.enable`, `Runtime.enable`), no recorder; events read directly.
- **E4, E5:** observed for 20 s after the event, then `stop()`.
- **E6:** the page's renderer identified (E10), the spin ended, the renderer suspended, then `stop()`; second variant: the page left spinning. `pid_alive` checked 0.5 s after the capture finished.
- **E7:**
  - The drives of `independent_reference_application` and `independent_reference_payment_flow`, copied into the scratch crate unchanged, against `capture::start` instead of `record()` (no session written).
  - A prober sending `Runtime.evaluate("1")` and `Runtime.getHeapUsage` every 250 ms, 10 s timeout.
  - The load variant: 24 threads, one per logical core, running a multiply-add loop at normal priority for the whole recording.
- **E8:** a probe every 50 ms for 6 s while `Page.reload` (+0.5 s), `Page.navigate` (+1.5 s) and a navigation to `/api/stall?ms=3000` (+3.0 s) were sent.
- **E10:** `SystemInfo.getProcessInfo` twice, 2 s apart, while the page spun.
- **E11:** each `settle()` and `wait_for()` call in the copied drives timed from outside the helper.
- **E12:**
  - Chrome launched with exactly `Browser::launch`'s flags and stderr to a file; second run with `--enable-logging=stderr --v=0` added.
  - The page loaded with `?token=TF-SYNTH-QUERY-7f3a`; then it called `console.log`, `console.error` and `fetch`, and threw an uncaught exception from a timer, with synthetic markers; then `Page.crash`, `Browser.close`.
  - The file was searched for the markers. Both profiles were deleted afterwards.
