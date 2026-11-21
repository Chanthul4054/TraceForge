# TraceForge — Day 8 Report: Secrets in Failure Artefacts, Generated-Project Usability, Locator and Typing Research

Date: 2026-11-20. Branch `development`. Starting checkpoint `0ef4462` (Day 7). The Day 5, Day 6, Day 7 and job-object reports are not edited. Nothing was pushed.

*Addendum, 2026-11-21: section 4.6 was approved with A30 reworded by the project owner, and the rule is implemented. See the addendum at the end. Sections 1 to 12 are left as written on 2026-11-20.*

## 1. Objective and outcome

The objective was demonstrable engineering progress on security and usability, plus bounded research. In short:

- **Priority 1, secrets:** a real leak was found and measured. Playwright's snapshot of a failed page wrote a supplied secret to disk. It is now prevented, with a regression test. Two surfaces stay unmitigated and are documented.
- **Priority 2, locators:** a safe, measurable rule was found and demonstrated, but **outside the tree only**. With it, workflow 1 replays end to end. Production behaviour is **unchanged**; the rule changes A30 and needs your decision (section 4.6).
- **Priority 3, usability:** each generated project now has a README, a `.gitignore` and clearer failure messages.
- **Priority 4, search-as-you-type:** measured and **deferred**, with evidence. A causal (not timing-based) attribution source was found and is described as the next step.
- **Priority 5, A13:** **BLOCKED**. The machine was not prepared, so nothing was measured.

| # | Priority | Status | In one line |
|---|---|---|---|
| 1 | Secrets in failure artefacts | **COMPLETED, with stated residual risks** | Playwright 1.65.1 writes a snapshot of a failed page listing every field's value, password included, to `test-results/`, the HTML report and verify's temporary folder. Now off while a secret is supplied (`8b725fc`); verify also forces `--trace off`. Unmitigated: traces a developer turns on, and assertions a person writes on the field. Untested: screenshots and videos |
| 2 | Locator press effect | **RESEARCH COMPLETED; behaviour UNCHANGED; decision needed** | Every Material UI press effect measured happens *after* pointer-down. A check that still held when the press began verifies, out of the tree, 13 of 13 actions in workflow 1 (product: 4) and 8 of 10 in workflow 2 (product: 2). Workflow 1's generated test then **passes** replay with the API stopped, 13 of 13 targets proven. It changes A30's definition, so it is proposed, not implemented |
| 3 | Generated-project usability | **COMPLETED** | Generated README and `.gitignore` (`b630ff6`); clearer failures for a step not generated and for files edited apart (`bedfda7`) |
| 4 | Search-as-you-type | **RESEARCH COMPLETED; DEFERRED** | Each search starts 206–220 ms after its input event, from a timer, outside every dispatch. Replay types once, so the first search cannot happen without a wait that would claim a cause TraceForge cannot prove. Chrome's async call stacks can name the cause; adopting them is a design change with an unmeasured cost |
| 5 | A13 | **BLOCKED** (not run; stays OPEN) | Last boot 2026-11-19 18:23, before this brief; Armoury Crate, PowerToys, NVIDIA Overlay, Radeon Software and Rainmeter running. AC and Turbo were on. No control or recorder run made |
| 6 | Scope | held | No UI, storage, cross-origin, new action type, packaging, commercial work or Playwright redesign |

## 2. Starting state

| | |
|---|---|
| Branch, HEAD | `development`, `0ef4462`, working tree clean |
| Reference application | `reference/rwa` at `0729f68`. Source and build not modified. `data/database.json` is rewritten from the seed by every reference test, as on Day 7 |
| Tools | Windows 11 Pro build 26300, Chrome 158.0.8127.36, Node 24.20.0, Playwright 1.65.1, rustc 1.99.1 |
| Secrets used | synthetic only: `s3cret` (the reference application's seeded password) and a synthetic token for the spike sign-in. No real credential anywhere |

## 3. Priority 1: secrets in failure artefacts

### Method

A synthetic secret was typed into the spike application's password field during recording. The project was generated, and the secret was supplied at replay in `TF_SECRET_STEP_n`. Four failure scenarios were made by editing a copy of the generated test:

- **S1:** failure before the entry (the first locator broken);
- **S2:** failure right after the entry (the next step fails);
- **S3:** a person's assertion on the secret field (`toHaveValue`) fails;
- **S4:** the test times out after the entry.

Each scenario was run four ways:

- **plain:** line reporter;
- **trace:** `--trace on`;
- **html:** HTML reporter;
- **verify-like:** verify's own flags, a JSON reporter and `--output` in a temporary folder.

Every file left behind (the project, `test-results/`, `playwright-report/`, the temporary folder, inside `trace.zip` too) and everything printed was then scanned for the secret, raw, URL-encoded and base64. Sixteen runs before the fix and sixteen after.

### Before the fix: where the secret was found

| Artefact | S1 before entry | S2 after entry | S3 assertion | S4 time-out |
|---|---|---|---|---|
| `test-results/<test>/error-context.md` (verify: its temporary `results/`) | no | **yes** | **yes** | **yes** |
| HTML report `playwright-report/data/*.md` (its copy of the above) | no | **yes** | **yes** | **yes** |
| `trace.zip` (only when tracing is on) | no | **yes** | **yes** | **yes** |
| Printed output (Playwright's own) | no | no | **yes** (the assertion's expected and received values) | no |
| `test-results/.last-run.json` | no | no | no | no |
| The route helper's log (`log.ndjson`, verify) | no | no | no | no |
| `traceforge verify`'s printed output and `traceforge-replay.json` | no | no | no (first line of the error only, supplied secrets scrubbed) | no |

**Cause.** On failure, Playwright 1.65.1 attaches a snapshot of the page to `error-context.md`: the accessibility tree in its "ai" mode, listing every textbox with its value, password fields included (`- textbox "Password" [active]: <value>`). The HTML report copies it. Playwright skips this snapshot when `PLAYWRIGHT_NO_COPY_PROMPT` is set (`playwright/lib/index.js`, `_takePageSnapshot`).

### Fix (`8b725fc`): prevention, not post-processing

- **Generated `playwright.config.ts`:** while any `TF_SECRET_STEP_n` is non-empty, it sets `PLAYWRIGHT_NO_COPY_PROMPT=1`. That is Playwright's own switch, so nothing written is redacted after the fact.
- **`traceforge verify`:** when a secret is supplied, it sets the same switch and adds `--trace off`, whatever the project's config says. verify keeps no trace anyway.
- **Kept:** `error-context.md` is still written, with the error and its code frame. The secret never appears in the code, which reads it from `process.env`. With no secret supplied, nothing changes.

### After the fix

| Surface | Status | Evidence |
|---|---|---|
| Failed-page snapshot in `error-context.md`, after-entry failures and time-outs (S2, S4) | **Mitigated** | 0 of 12 runs (plain, html, verify-like) leave a file holding the secret; the snapshot is gone and the error stays |
| HTML report's copy | **Mitigated** | same |
| verify's temporary folder | **Mitigated** for the snapshot; deleted after the run as before | — |
| Traces in a run verify makes | **Mitigated** | `--trace off` is asserted in the regression test |
| Traces a developer turns on in a standalone run | **Unmitigated** | the trace records the fill's parameters, the DOM and request bodies; the README says so under "Secrets" |
| An assertion a person writes on the secret field (S3) | **Unmitigated** in a standalone run | Playwright prints the expected and received values and writes them in `error-context.md`. verify prints only the first line and scrubs supplied secrets from its report; its temporary folder holds the message until verify deletes it |
| verify's temporary folder after verify is killed | **Residual** | it is left behind in `%TEMP%`, now without a snapshot; with an S3-style assertion, it would hold the message |
| Screenshots and videos | **Untested** by content | binary; the generated config does not turn them on |
| `.last-run.json`, the helper's log, verify's output and report | **Clean** before and after | — |
| A secret the recorder did not mark secret (a non-password field) | out of scope | its value is recorded like any other; redaction rules apply (A27) |

**Not claimed:** complete redaction. A developer can still write the secret to disk by turning on tracing, or by asserting on the field.

### Regression test

`a_supplied_secret_is_in_no_failure_artefact` (`crates/tf-cli/tests/replay.rs`) records the spike sign-in, generates the project, then:

1. **Shows the leak.** With the guard removed (the leak control), it asserts that a `- textbox "Password"` line ending in the secret is in `error-context.md`.
2. **Checks the fix after the entry.** A failure right after the entry (line reporter) and a time-out while waiting after it (HTML reporter). For each, the failure is described, `error-context.md` holds "# Error details", and no file or output holds the secret.
3. **Checks verify with the guard removed.** A spy config records each Playwright process's view. With a secret supplied, every process has the snapshot off and runs with `--trace off`; without one, neither. No `test-results/` is created in the project, and the secret is nowhere.

Mutation-checked: the test fails with either half removed, the config guard or verify's switch.

## 4. Priority 2: the Material UI press effect (research; production unchanged)

### 4.1 What changes on a press: measured

Instrument: `crates/tf-cli/tests/diag.js`, run with `TF_DIAG=1` on workflow 1 and extended today (`2f7a0fe`). In the page's own world, it records every page change relative to:

- hover;
- pointer-down (capture, before any page handler);
- pointer-up;
- the click event;
- the end of its handlers.

Each change is placed relative to the target (the target itself, inside it, an ancestor, elsewhere), together with what an added node holds (text, a role or focus, aria-hidden) and the style sheets' rule count.

Results for the 13 presses of workflow 1 (product recorder):

| Window | What happened |
|---|---|
| From the check ahead to pointer-down | **Nothing**, for 10 of 13 presses. For 3 (`bankaccount-new`, `nav-personal-tab`, `notification-mark-read`), the previous press's ripple `<span>` was removed elsewhere, after the hover. The recorder re-checks after such a change: the pointer rested on the element, 30 ms quiet, up to 4 times |
| Pointer-down to pointer-up | The ripple `<span>` is inserted inside the pressed control (mousedown). The previously focused field blurs (mousedown's default action): its label, legend and outline change class elsewhere; a field's `change` event fires here. At Sign In and Save, Material UI's style engine adds rules (6 sheets, 149 → 156 rules) |
| Pointer-up to the click event | The ripple's child gets `MuiTouchRipple-childLeaving` (mouseup): **this is the change the Day 7 notes name** ("attributes on `<span>` [class]") |
| Classification | **Transient:** ripple insert, class, removal about 550 ms later. **Structural:** none on the target. **Application state:** the field blur (the change event belongs to the previous fill) |

For the 8 recorded clicks, the changes from pointer-down to the click were:

- confined to the pressed element's descendants for 5;
- elsewhere too for 3: Sign In and Save (blur and style rules), and the notifications link, where the recorded target is the `<svg role="presentation">` inside it.

**Proven for these 13 presses:**

- no press effect happened before the press;
- none changed what the recorder takes as the pressed element's identity (tag, the attributes it records, text, position).

This is measured on one application, not a general law.

### 4.2 When does a replay resolve a click's locator? Measured

`spikes/day8/counter.js`, Playwright 1.65.1 and real Chrome, on a page whose pointer-down reveals a second "Pay" button:

- `getByRole('button', { name: 'Pay', exact: true }).click()` **succeeds and clicks the original**, while after the press the locator matches 2 elements.
- With the twin present before the press, the same call fails with Playwright's strict mode violation.

So Playwright resolves a click's locator **before it presses**, against the page as it was before the press.

Also measured, for a mouse click through `Input.dispatchMouseEvent`, as in the recorder's tests: pointerdown, mousedown, pointerup, mouseup and click run with no task in between. A tap had a task between touchend and mousedown in one of two runs. A keyboard click has no pointer event and `detail` 0.

### 4.3 Candidate rule 1 (Day 7's direction): ignore changes inside the pressed element. **Unsafe.**

Each counterexample makes a change that is confined to descendants and adds no text. It then counts the matches of `getByRole('button', { name: 'Pay', exact: true })` (real Chrome):

| Counterexample | Before | After |
|---|---|---|
| A1: a class on a textless descendant reveals a twin elsewhere through CSS `:has()` | 1 | **2** |
| A2: the same class hides the label through a sibling combinator inside the target (its name changes) | 1 | **0** |
| A3: a textless `<img alt="Pay">` inserted into another control gives it the name | 1 | **2** |
| A4: a textless `<span role="img" aria-label="Pay">` inserted into another control | 1 | **2** |
| A5: control, the same class change with no rule depending on it | 1 | 1 |

A rule that is safe against A1–A4 would have to know every CSS rule's effect and every accessible-name source. That cannot be checked cheaply inside a handler: cross-origin sheets cannot even be read. Even if it were safe, it would cover at most 5 of the 9 unresolved actions in workflow 1, and none of the fills. **Rejected.**

### 4.4 Candidate rule 2: a check that still held when the press began verifies the actions that press produces

**Rule.** At pointer-down, before any page handler, the recorder flushes its pending change records and the style-sheet count. It notes whether its check of the pressed element is still true, and whether the check of the focused text field is. Then:

- **The click.** The click that ends that press (trusted, `detail` > 0, the very pressed element, released in the same task) uses the check made then, provided the element's own evidence is unchanged at the click.
- **The fill.** The `change` of the field the press takes the focus from uses that field's check.

**Nothing else is relaxed:**

- a change of any kind *before* the press still voids the check;
- so does a property change on the target (disabled, checked, value);
- so does a different target, a keyboard or scripted click, or a press released elsewhere.

**Why it is sound.** The replay resolves before it presses (4.2). The page the check describes is therefore exactly the page the replay's locator is evaluated against, and the press's own effects come after, in the recording and in the replay alike.

This is not re-confirm on change: the engine runs no more often than today.

**Where it was tried:** an archived copy of `bedfda7` in the session's scratch folder, with its own build folder. That copy's `tf-capture` is identical to `0ef4462`'s. The diff is in the appendix. A first version mis-bound an `else`, which gave ordinary verified actions a stale `ahead` note. Status and locators were not affected. It was fixed, and the adversarial pages and workflow 1 were re-measured on the fixed version. Workflow 2 (8 of 10) was measured on the first version only, and the bug does not change a verification result. **No line of it is in the tree.**

### 4.5 Experiments, measurements and counterexamples (prototype)

**Adversarial pages** (prototype only). These are synthetic pages with a ripple reduced to Material UI's: a textless span inserted at mousedown, its child's class changed at mouseup.

| Case | Result | As required? |
|---|---|---|
| 1. The ripple alone | verified at the press, `getByRole('button', { name: 'Pay' })` | yes |
| 2. The press reveals a second "Pay" | verified at the press as "Pay" (unique before the press, 2 matches after) | yes, per 4.2; **this is the semantic change in A30** |
| 3. The press renames its own button ("Paying") | refused at the press (its evidence changed). The queued check then verified it after the action, as today | yes. The first version accepted it and was tightened: the evidence would have described a different button from the locator's |
| 4. A twin revealed after the check and before the press | refused at the press; the queued check gave `locator('[id="t"]')`, as today | yes |
| 5. A keyboard click after the pointer rested | refused (no press); as today | yes |
| 6. Pressed on one button, released on another | refused (the click goes to their ancestor); as today | yes |
| 7. The press replaces its button with a copy | Chrome dispatches no click at all; nothing recorded | yes |
| 8. A checkbox in a label, under a ripple | verified at the press, `getByRole('checkbox', { name: 'Accept the terms' })` | yes |
| 9. A fill ended by the press of another button | the fill and the click both verified at the press | yes |

**Cost.**

- **Handler time:** the slowest intent handler, the press's added work included, measured 0.60 to 0.80 ms over 4 runs; the slowest capturing handler measured 0.30 to 0.40 ms. A29's limit is 2 ms per handler.
- **Engine time:** no added engine work, since it uses checks already made.
- **Not measured** on the reference application: handler time with the rule on, and page load (A13 is blocked).

**Reference application, same harness, product recorder against prototype:**

| | Product, today | Prototype |
|---|---|---|
| Workflow 1, verified locators | 4 of 13 (same as Day 7) | **13 of 13** |
| Workflow 1, generated | `incomplete` | **`complete`**, 13 steps, 12 fixtures |
| Workflow 1, `traceforge verify` with the API stopped | `incomplete` | **`passed`**: 12 of 12 fixtures served, 13 of 13 executed targets proven to be the recorded element, 0 connections to port 3001 (2 runs) |
| Workflow 2, verified locators | 2 of 10 (same as Day 7) | **8 of 10** |
| Workflow 2, generated replay | `incomplete`, 0 served | `incomplete` at step 5, the search field (not generated); 4 of 4 targets proven |
| The 2 left in workflow 2 | — | the search field, re-rendered under typing ("target removed"); the contact row, an `<li>` with no role. Neither is a press effect; both stay unresolved |

**No false positive was found.** Every target the prototype verified on the reference application was then proven at replay to be the recorded element: tag, attributes, text and position, 13 of 13 and 4 of 4.

That is evidence for these two flows, not a proof for every application. Shadow roots attached after a check stay the known gap of DAY2.md, unchanged by the rule.

### 4.6 Proposal (architecture review; not implemented; your decision)

1. **Root cause (proven).** A30 voids a check on any change between the check and the click. On Material UI, the press itself always changes the page before the click: the ripple, and the blur of the previous field.
2. **Evidence.** Sections 4.1 to 4.5: all 13 presses measured, the moment Playwright resolves measured, nine adversarial pages, both workflows.
3. **Why incremental fixes fail.** Ignoring "harmless" changes is unsafe (A1–A4). Re-confirm on change is rejected (Day 5). Timing-based exceptions are prohibited.
4. **Proposal.** Rule 2 (4.4), as in the appendix, behind a switch defaulting to off during a trial if you prefer.
5. **Comparison.** Rule 1: unsafe, coverage 5 of 9 at most. Re-confirm: rejected on cost. Rule 2: no added engine work, at most 0.8 ms in the handler, 9 of 9 and 6 of 8 of the unresolved actions on the two workflows.
6. **Improvements and regressions.**
   - **Improvements:** coverage, and workflow 1 passes end to end.
   - **Regression in meaning:** "verified" would mean "unique on the page as it was when the action's press began", not "…when the click event was dispatched". Case 2 shows a locator that is ambiguous on the page after the press.
7. **Compatibility.** Session format unchanged. Generated code unchanged. A note in `ahead` records that a check was taken at the press.
8. **Migration.** None. Old sessions keep their results.
9. **Tests to add with it:**
   - the nine adversarial cases above as `tf-capture` tests, including the five where it must refuse or record nothing;
   - the existing `resolver`, `mutation` and `locators` suites unchanged and passing;
   - workflow 1 asserting `passed`;
   - handler time asserted under A29.
10. **Staged plan.**
    1. Your decision on the A30 wording.
    2. Tests first, failing on the product.
    3. The rule.
    4. Both reference workflows, 3 runs each.
    5. The full suite.

Until then, behaviour is unchanged: no locator is generated that is not verified under today's A30.

### 4.7 Not done

- The non-semantic `<li>` (no role, `onClick`): no rule proposed, because nothing on the page says which ancestor handles the click.
- The search field re-rendered under typing: see Priority 4.

## 5. Priority 3: generated-project usability

### A. README (`b630ff6`)

Each generated project now has a `README.md` made from what was recorded. It covers:

- **Status:** complete, or which steps are missing.
- **Steps not generated:** each one and why.
- **Secrets:** the variable for each secret step, and what can still write a supplied secret to disk (a trace, or a person's assertion).
- **Prerequisites:** Node and npm, Chrome (`npx playwright install chrome` if it is missing), and the frontend served by the user.
- **Install:** `npm install`, which pins `@playwright/test`.
- **Run:** PowerShell and bash, with the recorded origin as `TF_BASE`; headed; the HTML report; `traceforge verify`; `TF_STEP_TIMEOUT_MS`.
- **Files and failures:** what each file is, and what each kind of failure means.
- **Known limits:** not completely hermetic; only recorded calls; WebSocket and SSE refused; typing replayed as one fill; one page.

It was followed as written on a generated project. `npm install` was stood in for by the installed modules.

Test `t20_the_readme_describes_this_project` checks:

- that every placeholder is filled;
- that every file the README lists exists;
- that its timeout, browser channel and version agree with the files;
- both the complete and the incomplete wording.

### B. `.gitignore` and output isolation (`b630ff6`)

- The `.gitignore` covers `node_modules/`, `test-results/`, `playwright-report/`, `blob-report/`, `playwright/.cache/` and `traceforge-replay.json`, and ignores none of the project's own files (tested).
- A `README.md` or `.gitignore` a person put in the folder is kept on regeneration, and the summary says so. Nothing else of theirs is touched: a non-empty folder that TraceForge did not write is still refused.
- Not done: moving Playwright's `outputDir` out of the project. The `.gitignore` covers it, and `verify` already writes outside the project.

### C. Failure clarity (`bedfda7`)

- **A step that was not generated** now fails with what to do: "Write it by hand in its place in flow.spec.ts (the comment there says what was recorded), or record the flow again; see README.md".
- **A step waiting for a recorded call that `flow.fixtures.json` no longer holds** (the files were edited apart) now fails after its action with that cause. It failed with `TypeError: Cannot read properties of undefined`. The reference flow's missing-response case asserts it.
- **Tried and not kept:** Playwright's boxed steps (`box: true`). They drop the error's location and code frame altogether.

## 6. Priority 4: search-as-you-type (research; deferred)

### Measured (workflow 2, product recorder, `TF_DIAG=1`)

| ms | Event |
|---|---|
| 6772.9 | `input` on the search field, value "Da" |
| 6993.4 | `GET /users/search?q=Da`, 220.4 ms later. The input's dispatch had ended and a later task had run: issued from a timer (the application's 200 ms debounce) |
| 8342.4 | `input`, value "Darrel" |
| 8548.8 | `GET /users/search?q=Darrel`, 206.4 ms later, from a timer |
| 9480.3 | `change` on the field, during the press on a contact row: the recorder's one fill, "Darrel" |

- **Recording.** Both searches are recorded with their answers, and their cause is reported as uncertain: no dispatch was open. That is correct by A26's rule.
- **Replay.** It fills "Darrel" once, so the page asks only for `q=Darrel`. The end-of-replay check names `q=Da` as never made, and the replay fails. Reproduced today, on the prototype too.

### Options evaluated

| Option | Verdict |
|---|---|
| Make the first search optional, or match it to the second | **No.** Permissive matching (prohibited) |
| Type in parts at replay, with pauses | **No.** Arbitrary waits (prohibited); the debounce decides, not the test |
| Type in parts at replay, waiting for each part's search | Needs the recorder to record the value at each request (a new kind of fill segment), and each step to wait for a request whose cause is uncertain. That **claims a cause from timing**, so no |
| Ask Chrome what caused the request | **Promising, not adopted.** With async call stacks on (`Debugger.enable`, `Runtime.setAsyncCallStackDepth` 32), `Network.requestWillBeSent` reports the search as "setTimeout scheduled in `onSearchInput`" and a poll as "setInterval" (`spikes/day8/asyncstack.js`, a debounced page like the reference one). That is causal evidence, not timing. Open: it names the handler function (minified in production builds), not the input event that scheduled it; the Debugger domain's cost on recording is not measured (the two page-load figures taken were cold against warm, not a measurement); and fill segments change the recorder's action model |

**Conclusion: deferred.** No change was made, and no permissive matching, invented request or wait was added.

Next step, if you want it: a measured design note on async-stack attribution, covering:

- cost under A13's method, once A13 can run;
- binding a timer to the input event that scheduled it;
- recording a fill segment only where that binding is proven.

This is a design change for your review, not an increment.

## 7. Priority 5: A13

**BLOCKED. Not attempted, and A13 stays OPEN.** The preconditions were checked, read-only, at the start of the day and again at 15:52:

| Precondition | State |
|---|---|
| AC power | yes |
| Power plan | Turbo |
| Rebooted for the session | **no.** Last boot 2026-11-19 18:23, before this brief |
| Background applications closed | **no.** Armoury Crate (4 processes), PowerToys (12), NVIDIA Overlay (5), Radeon Software, Rainmeter and Chrome were running |
| Methodology and thresholds | unchanged: baseline `9b05183` (`perf-baseline-day1`), +10 ms page load, +2 ms per call, 10 consecutive valid idle invocations |

Because the machine was not prepared, the Day 1 control was not run, and no recorder measurement was made. No setting was changed and no application was closed.

**Next step, precisely:**

1. With you present, reboot.
2. Leave Armoury Crate, PowerToys, NVIDIA Overlay, Radeon Software, Rainmeter, Spotify and Chrome closed.
3. Keep AC power and Turbo.
4. Run the Day 1 control first: `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture`, in a worktree of `9b05183`.
5. Continue only if its no-recorder page load is within 11 ms. If it is not, the Day 7 methodology review comes first.

## 8. Tests

| Test | Result |
|---|---|
| `a_supplied_secret_is_in_no_failure_artefact` (new) | passes; fails with the config guard or verify's switch removed |
| `t20_the_readme_describes_this_project` (new); `t01`; the CLI `generate` test (README and `.gitignore` kept, then recreated) | pass |
| `reference_flow_replays_offline_and_is_verified` (missing-response case now expects the new message) | passes; fails with the message removed |
| Reference workflows 1 and 2 (ignored; run alone) | pass, product recorder, with the diagnosis; results in section 4 |
| Full workspace suite, `cargo test --workspace --no-fail-fast` at `2f7a0fe` | **218 passed, 1 failed, 11 ignored.** Day 7 had 217 passed; Day 8 adds 2 tests. The failure: `rapid_consecutive_clicks_keep_order_and_never_borrow_a_locator`, whose first action's capturing handler took **2.10 ms** against A29's 2 ms. Its code and the recorder are unchanged since Day 5. It then passed 8 of 8 reruns: 5 alone (slowest handler 0.40 to 1.30 ms) and 3 with its whole binary. Not reproduced and cause not proven: the suite ran its browsers in parallel on an unprepared machine (section 7). Threshold not changed |

## 9. Clippy and format

- **`cargo clippy --workspace --all-targets`:** no errors. 16 warnings, all at the places known before Day 8: `tf-verify` (3), `tf-codegen` tests (8), `tf-cli` tests `perf` (2) and `record` (1), `tf-redact` (1), `tf-capture` `network.rs` (1). Each warned line was last changed on 2026-11-16 (checked with `git blame`); none is in Day 8 code.
- **`cargo fmt --all -- --check`:** the repository is not rustfmt-clean: 899 differences, 879 at `0ef4462`. The 20 added are in the files edited today, written in their existing style. `cargo fmt` was not run, because it would rewrite the whole repository.

## 10. Changes and commits

| Commit | What |
|---|---|
| `8b725fc` | Failure-snapshot secret leak: config guard, verify's switch and `--trace off`, regression test |
| `b630ff6` | Generated `README.md` and `.gitignore`; a person's own copies kept |
| `bedfda7` | Clearer failures: steps not generated; fixtures edited apart |
| `2f7a0fe` | Reference-application diagnosis extended (test code only) |
| `2c77a94` | Research scripts in `spikes/day8/` (not product code) |
| the commit after it | This report; DESIGN.md rev 16 and ledger |

The press-start prototype and its adversarial-page test live only in the session's scratch folder; their diff is in the appendix. The Playwright experiments (sections 4.2, 4.3 and 6) are in `spikes/day8/`, as research scripts (`node spikes/day8/counter.js`, `node spikes/day8/asyncstack.js`).

## 11. Outstanding issues

1. **Locator coverage on component-library applications:** a decision for you (section 4.6).
2. **A13:** blocked by machine state (section 7).
3. **Secrets:** traces a developer turns on, and assertions written on a secret field, still write a supplied secret. Screenshots and videos are untested. A killed verify leaves its temporary folder.
4. **Search-as-you-type:** cannot pass replay without a person rewriting the step (section 6).
5. **Clickable elements with no role** (the contact row): unresolved by design.
6. Inherited and unchanged: cross-origin replay not validated; the teardown concern from Day 5.
7. **One suite failure not reproduced:** A29's 2 ms limit in `rapid_consecutive_clicks_keep_order_and_never_borrow_a_locator` (2.10 ms once, then 8 of 8 passes). Cause not proven; worth watching in the next full run on a prepared machine.

## 12. Honest assessment

**Day 8 is partially complete.**

- **Done:** Priorities 1 and 3 are done and tested. Priorities 2 and 4 are researched with experiments, measurements and counterexamples.
- **Not done:** Priority 5 was not attempted, because the machine was not prepared.
- **Suite:** the full suite is not clean. One timing assertion failed once in code unchanged since Day 5, and did not reproduce in 8 reruns.

The day's most useful finding is a negative one turned into a candidate. "Ignore harmless changes" cannot be made safe. "Use the check that held when the press began" matches how Playwright replays, needs no extra engine work, and on the reference application turns 4 of 13 into 13 of 13 with a passing replay. It changes what "verified" means, though, so it waits for your decision; nothing in the product depends on it.

The security fix closes the leak that was measured. It does not make supplied secrets safe from everything a developer can switch on, and this report does not claim otherwise.

## Appendix: the press-start prototype (not in the tree)

Applied to `crates/tf-capture/src/recorder.js`, unchanged since `6da1ade` and identical at `0ef4462` and `bedfda7`, in a scratch copy only:

```diff
--- a/crates/tf-capture/src/recorder.js
+++ b/crates/tf-capture/src/recorder.js
@@ -233,9 +233,15 @@
     const now = stateOf(el), before = { ...now };
     if ((o.type === 'check' || o.type === 'uncheck') && el.type === 'checkbox') before.checked = !now.checked;
     const own = el.type === 'radio' ? 'checked' : (o.type === 'fill' || o.type === 'select') ? 'value' : null;
+    let atPress = false;
+    if (!ready && pw && e && e.isTrusted) {
+      const p = o.type === 'fill' ? press && press.field : e.detail > 0 ? released : null;
+      // The target itself must be what it was at the press: its evidence is taken now, its locator was checked then.
+      if (p && p.el === el && p.entry && (o.type === 'fill' || p.ev === JSON.stringify(o.target))) { ready = p.entry; atPress = true; }
+    }
     const drift = ready && differs(ready.state, before, own);
     if (drift) ready = null; // checked ahead on a target that has since changed in a way no mutation record shows
-    if (ready) { o.status = 'verified'; o.locators = ready.list; o.resolve_ms = ready.ms; ready.used = 1; }
+    if (ready) { o.status = 'verified'; o.locators = ready.list; o.resolve_ms = ready.ms; ready.used = 1; if (atPress) { o.ahead = `PROTOTYPE: verified as the page was when the press began; the press then changed it (${lastChange})`; pressStats.used++; } }
     // Why nothing was ready, for the record: this is what decides whether the action can still be verified.
     else o.ahead = drift ? `checked ahead, but the target changed since (${drift})` : !pw ? 'the locator engine was not loaded yet' : !SPECULATE ? 'checking ahead is switched off' : checkedOnce.has(el) ? `checked ahead, but the page changed since (${lastChange})` : (hot.pointer === el || hot.focus === el) ? 'the check ahead had not run yet' : 'no pointer or focus signalled this element';
     if (ready) {}
@@ -267,7 +273,26 @@
 
   window.addEventListener('input', e => { const el = origin(e); if (el && el.tagName && isText(el)) dirty.add(el); }, true);
 
-  window.addEventListener('pointerdown', e => { enter = null; intent('pointer', e, true); }, true);
+  // PROTOTYPE (Day 8, scratch copy only, not the product): a check made ahead stands for the actions a press
+  // produces if it was still true when the press began (Playwright resolves a click's locator before it presses):
+  // the click that ends the press, and the change of the field the press takes the focus from.
+  let press = null, released = null;
+  const holds = x => { const c = x && pw && cache.get(x); return c && !differs(c.state, stateOf(x), isText(x) ? 'value' : null) ? c : null; };
+  window.addEventListener('pointerdown', e => {
+    enter = null; released = null; press = null;
+    const t0 = performance.now();
+    if (e.isTrusted && e.button === 0) {
+      const at = origin(e), el = at && at.closest && (at.closest(ACTIONABLE) || at), f = document.activeElement;
+      flush();
+      press = { el, entry: holds(el), ev: el && el.tagName ? JSON.stringify(evidence(el)) : '', field: f && f !== el && f.tagName && isText(f) ? { el: f, entry: holds(f) } : null };
+      pressStats.presses++; if (press.entry) pressStats.held++;
+    }
+    intent_ms = Math.max(intent_ms, performance.now() - t0); // the press's own work, reported as an intent handler's
+    intent('pointer', e, true);
+  }, true);
+  window.addEventListener('pointerup', () => { const p = released = press; press = null; setTimeout(() => { if (released === p) released = null; }, 0); }, true);
+  window.addEventListener('pointercancel', () => { press = released = null; }, true);
+  const pressStats = globalThis.__tfPress = { presses: 0, held: 0, used: 0 };
 
   window.addEventListener('click', e => {
     const at = origin(e);
```

## Addendum, 2026-11-21: the press-start rule, approved and implemented

**Decision.** The project owner approved section 4.6 on 2026-11-21 and supplied A30's wording (DESIGN.md A30, rev 17). Where sections 1 to 12 say that the rule is not implemented or that A30 is unchanged, this addendum supersedes them. Their measurements stand as recorded.

### What was built (`204b54c`)

**The rule** (`crates/tf-capture/src/recorder.js`), as in section 4.4. It differs from the appendix's prototype only in being stricter:

- A fill is verified at the press only if all of these hold:
  - the field's own evidence is unchanged too (the prototype compared evidence for clicks only);
  - its `change` event is trusted;
  - the field no longer has the focus when that event fires.
- A click must be a trusted `click` with `detail` > 0, dispatched before the next task after its pointer-up. The press must be the primary pointer's left button.
- Each check noted at a press serves at most one action.
- A check held by a press is not counted as "unused" when the press's own changes clear the cache.
- There is no switch: the rule is on. The engine runs no more often than before.

**The evidence boundary is reported,** as A30 now requires:

- **Session:** `resolution.when` gains a third value, `at_press_start`, beside `before_action` and `after_action`. The action's `ahead` says what the press changed, e.g. "the press changed the page after the check (attributes on <span> [class])".
- **`traceforge record`:** its summary now reads "locator verified before the action for N, at the start of its press for N, after it for N, unresolved for N".
- **`traceforge-report.json`:** every generated step has `locator_verified`.
- **`traceforge-replay.json`:** every executed, verified, failed or missing action carries the same field.

**What "verified" now means (A30):**

- A locator verified at the start of a press is not a claim that it stayed unique through every change the press caused.
- It is a claim that the target was verified against the page as it was where the replay resolves the target.
- The generated step resolves the target strictly (exactly one element), proves it is the recorded element, then acts on that same element. The press's own changes cannot redirect it.
- Case 2 below is the difference made concrete.

**Compatibility.**

- Section 4.6 point 7 said the session format would not change. Reporting the boundary needed one new value.
- Sessions recorded before this commit read as before.
- A session holding `at_press_start` cannot be read by a TraceForge build older than this commit.
- Generated code is unchanged. Each report gains one field.

### Tests

| Test | Result |
|---|---|
| `cargo test -p tf-capture --test press` (new): the nine cases of section 4.5, plus a script clicking the button from the press's own pointer-up, plus a press with no effect | Written first, it failed on the recorder at `2784bbe` at case 1 (verified after the action, not at the press). It passes with the rule. **Verified at the press:** the ripple (1); the twin the press reveals, unique when the press began (2); the checkbox (8); both the fill and the click when a press ends a fill (9); the press's own click after the script's (10). **Refused:** a target the press renames (3: the queued check then gave "Paying"); a change before the press (4: "Pay" never used, `locator('[id="t"]')` instead); a keyboard click (5); a press released on another button (6); the script's click (10: not taken from the press; a check the resolver made during the press verified it before the action, under the rule before). For a target replaced by the press (7), Chrome dispatched no click. A press with no effect (11) is verified before the action, as before. Slowest capturing handler 0.40 ms; slowest intent handler, the press's work included, 0.50 ms. A29 is asserted for every action |
| Rest of `tf-capture`: resolver, mutation, locators, actions, capture, backpressure, browser, cdp, unit tests | all pass, unchanged |
| `tf-codegen` `t01` | its exact report now includes `"locator_verified": "before_action"` |
| Workflow 1. It now asserts `complete`, `passed`, and that both reports name the steps verified at the press | **4 of 4 runs:** 13 of 13 verified (3 before the action, 10 at the start of their press), `complete`, verify `passed` with the API stopped, 12 of 12 fixtures served, 13 of 13 targets proven, 0 connections to port 3001. Handlers (run 4): capturing 0.30 ms, intent 1.00 ms at most |
| Workflow 2. It now fails if the recording did not end normally | **3 of 4 runs:** 8 of 10 verified (2 before, 6 at the press), as the prototype gave. Steps 5 and 6 are not generated: the search field and the contact row, both "the target was removed before it could be verified", neither a press effect. 4 of 4 targets proven in the generated replay. The diagnostic still `failed`, as on Day 7 (9 of 10 served, 1 missing). 0 connections to port 3001. Handlers: capturing 0.40 to 0.50 ms, intent 0.70 to 0.80 ms at most. **Run 1 stalled**, see below |
| Full workspace suite | **220 passed, 0 failed, 11 ignored** (`cargo test --workspace --no-fail-fast`, after the reference runs, before the commit). Day 8 had 219 tests run; this adds the press test. The A29 timing test that failed once on Day 8 passed |
| Clippy, format | `cargo clippy --workspace --all-targets`: the same 16 warnings as Day 8, one moved from `network.rs:427` to `:428` by the added `Stats` field; none in this change. `cargo fmt --all -- --check`: 923 differences (899 at `2784bbe`): 14 in the new `press.rs` and 1 in `replay.rs`, written in the existing style; 9 because rustfmt reports the unchanged `tests/common/mod.rs` once more for each test file that includes it (7 now, 6 before). `cargo fmt` not run |

**The stalled run.**

- What happened: Chrome stopped answering about a second after the first page load, before any input event, and so before the new code runs. The first `/checkAuth` call was served but never recorded.
- How it ended: the recording ended as `browser_unresponsive` 1,500 s after it started, with 0 actions.
- The test then passed on empty verdicts, which is why it now checks the end reason.
- Context: it was the first workflow-2 run straight after workflow 1. The same stall was seen at sign-in on 2026-11-20, with the recorder before this change.
- **Cause not proven.** Why the end took 1,500 s rather than A21's 15 s was not investigated.

### Still not covered

- **A tap:** the click after a tap can arrive a task after its pointer-up (seen in one of two runs, section 4.2). It is refused and falls back to the rule before. Not tested with touch input.
- **A click on a label's text:** the press lands on the label and the click on its control. That is a mismatched target, so it is refused.
- **Unchanged:** the non-semantic `<li>` and the search field (section 4.7); shadow roots attached after a check (DAY2.md).
- **A13:** page load and per-call overhead with the rule are not measured, because A13 is still BLOCKED (section 7). The rule adds work only to the pointer-down handler.
- **The workflow-2 stall:** not diagnosed.
