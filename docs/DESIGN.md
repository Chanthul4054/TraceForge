# TraceForge — Research, Product Spec, Architecture, Roadmap

Status: **revision 2, approved 2026-11-15.** Spike evidence is preserved in [SPIKES.md](SPIKES.md). Parts changed by the spikes or by the approval are marked *(rev 2)*.

Scope *(rev 2)*: the verified hermetic test is the only MVP priority. API documentation is cut. The MVP targets Windows 11 with Google Chrome; macOS, Linux and Edge are out of scope.

*(rev 15, 2026-11-19)* **Day 7: product validation, reliability and release readiness** (DAY7.md). A13: BLOCKED, stays OPEN; the Day 1 commit's own harness gives a no-recorder page load of 18.6 to 19.0 ms (control limit 11 ms, Day 1 9.7), so no acceptance run; a methodology review is proposed (the added time scales with the machine's state). Reference application: workflow 1 reproduced exactly (4 of 13, 12 of 12 by hand, 4 runs); a second workflow (payment with search) gives 2 of 10, and with its unresolved steps written by hand 9 of 10 served and the replay **fails**, correctly: the page searched twice while typing, the recorder holds one fill. No generated replay of an independent app has passed; cross-origin replay is not validated. Unresolved locators: 15 of 17 from Material UI's press effect (option A), 2 new causes. Usability: each step that was not generated now carries the recorded element and value as a comment; instructions in the generated project, output location and typing in parts deferred. Reliability: no wrong-result defect; the end-of-replay check is now tested as shipped. Release: internal use, not yet beta.

*(rev 16, 2026-11-20)* **Day 8: secrets in failure artefacts, generated-project usability, locator and typing research** (DAY8.md). Playwright's snapshot of a failed page wrote a supplied `TF_SECRET_STEP_n` value to `test-results/`, the HTML report and verify's temporary folder; it is now switched off while a secret is supplied (Playwright's own `PLAYWRIGHT_NO_COPY_PROMPT`), and verify adds `--trace off` (§5.7, §6.1). Unmitigated and documented: traces a developer turns on, assertions a person writes on the field. Generated projects get a README and a `.gitignore`. Locators: A30 **unchanged**; a rule using the check that still held when the press began (Playwright resolves before it presses) was demonstrated outside the tree only (workflow 1: 13 of 13 verified, replay passed; workflow 2: 8 of 10) and is proposed for decision. Typing that triggers searches: deferred with evidence. A13: BLOCKED (machine not prepared), stays OPEN.

*(rev 17, 2026-11-21)* **A30 reworded and the press-start rule implemented** (approved by the project owner, who supplied the wording; `204b54c`; DAY8.md, addendum). A check that remains valid at pointer-down may verify the click that ends that press and the `change` of the text field the press blurs, if the target's evidence is unchanged at the interaction boundary, the press is trusted and on the recorded target, the click completes on the same target in the same task, and nothing changed before the press began; keyboard, scripted, mismatched-target and other unproven interactions keep the rule before. The boundary is reported: `resolution.when` gains `at_press_start` (a session format addition: older builds cannot read sessions that hold it), the record summary counts it, and the generation and replay reports give `locator_verified` per step. Reference application: workflow 1 13 of 13 verified (10 at the press), `complete`, replay `passed` with the API stopped, 4 of 4 runs; workflow 2 8 of 10 (6 at the press), 3 of 4 runs, the fourth stalled before any input (Chrome unresponsive, cause not proven). Handlers at most 1.00 ms (A29). A13 still BLOCKED, OPEN.

*(rev 18, 2026-11-23)* **A30's press boundary (O3) implemented and accepted with an A29 exception** (project owner's decision, accepted on 2026-11-23; wording approved in [the proposal](proposals/press-time-locator-checks.md), section 6). For the actions a trusted press produces, only evidence established before the press began may verify them: a check made before pointer-down that still holds (`before_action`), or a check that held at pointer-down under A30's press-start conditions (`at_press_start`). A check made after pointer-down never verifies them. Without either, the queue may verify the action (`after_action`) only if no change was seen between pointer-down and that check; otherwise it is `unresolved`, with the reason "the press changed the page, and no check from before it verifies this action". No session-format change. Synthetic pages: 24 verified locators wrong on the page before the press with the recorder at `30f6772`, 0 with O3; 27 results that were right are now `unresolved`, by the rule as worded. Reference workflows: 460 of 460 actions as in Phase A. A29 OPEN, with an exception for this change: four overruns in Phase B (2.30, 2.10, 2.10 ms, and a displayed 2.00 ms that fails the test rule), cause not established, none in a 120-run controlled comparison of HEAD and O3 (run while an unrelated Chrome workload was active), comparable overruns before O3; threshold, method and enforcing tests unchanged. Evidence: [Phase B](validation/press-boundary-phase-b-2026-11-22.md), [A29 investigation](validation/phase-b-a29-investigation-2026-11-23.md). A13 not run, unchanged.

*(rev 19, 2026-11-23)* **Press-produced actions keep A30's definition; V8 run** (project owner's decision on open question 1 of [the proposal](proposals/press-time-locator-checks.md)). A press produces only the click that ends it on the pressed element, in the same task, and the `change` of the text field it blurs. A click that Chrome sends elsewhere, such as to the element holding both after a press released on another element, keeps the rule before. Accepted as a known limitation: such a click can be verified after the action on the page the press changed. When the press hides a look-alike, the locator verified matches two elements on the page a replay resolves it on; a gap test in `boundary.rs` keeps this on record. V8 (double clicks, presses released elsewhere, touch presses cancelled, native drags): every other action true of the page a replay resolves it on, in 10 of 10 runs. No recorder change.

*(rev 20, 2026-11-23)* **A press released on a sibling keeps the press boundary** (project owner's decision; supersedes rev 19's decision and known limitation, which stay above as history, with the gap test at `bed3b8f`). When the pointer goes down on one element and comes up on a sibling, Chrome dispatches the click to their nearest common ancestor. That trusted click is produced by the same press and falls under A30's press boundary. It is recognised by the pointer sequence: where the pointer went down, where it came up, and the click's own target, in the same task as the pointer-up. Timing is not used. A check noted at pointer-down for the pressed element never verifies the ancestor. A `pointercancel` ends the press, and a later keyboard click stays independent of it. In `recorder.js`: the pointer-down and pointer-up targets are kept with the press, and the press-start entry serves only the element it was noted for. No session-format change; the reason text is O3's. Reproduced first: the rev 19 gap test, made to require `unresolved`, failed on the unchanged recorder (fast and held 50 ms), with a locator Playwright finds matching two groups on the page before the press. With the change, V8 (now including that case): 10 of 10 runs. A sibling release on an unchanged page is still verified after the action, and one whose press changes the page (a look-alike hidden, or a ripple) is `unresolved`. A29, O4 and the reason text are unchanged.

*(rev 14, 2026-11-19)* **Replay process safety: a job object per replay** (WINDOWS-JOB-OBJECT.md; approved by the project owner). `traceforge verify` no longer uses `taskkill /T`. node is created suspended, put in a kill-on-close job of its own (nested in the CLI's job, which is unchanged; breakaway not allowed), checked, then resumed. A time-out ends that job and waits until every member has exited; a stop that cannot be confirmed is a failure; an assignment that fails blocks the replay, with no fallback. Tests A to H pass, including a process that names a replay process as its parent: not in the job, survives (`taskkill /T`, as a control, ends it). Start-up unchanged, stop faster. DAY6.md section 5 is left as written.

*(rev 13, 2026-11-18)* **Day 6: stability, validation and release readiness** (DAY6.md). Reference application: reproduced (three recordings identical, the build byte-identical), 4 of 13 verified as before; with its 9 unresolved steps written by hand the generated fixtures serve 12 of 12 across origins with the API stopped, so request matching works and the gap is the locators alone. A13: still OPEN; the Day 1 commit itself now fails as the current code does, so the machine changed, not the recorder. Process tree: tested three ways; whether `taskkill /T` follows a recycled parent id is untested; a job-object proposal awaits approval. Viewport: useful but deferrable. Attribution: no sound improvement; ambiguity kept. Three report-accuracy fixes. Final suite 204 passed, 0 failed, 9 ignored.

*(rev 12, 2026-11-18)* **DAY 5: CLOSED — WITH OUTSTANDING VALIDATION ITEMS.** Implementation and stability work closed at `f9451f6`; not every Day 5 acceptance criterion is met. Carried forward as open: the second reference application (4 of 13, accepted under option A, not validated end to end), cross-origin replay (not validated), A13 (open, baseline and thresholds unchanged), the unexplained replay teardown failure and the `taskkill /T` concern (no job-object change without review and approval), sign-in attribution, viewport size, two one-off failures. See DAY5.md, top.

*(rev 11, 2026-11-18)* **Locator decision: option A, final.** The limitation is accepted: where the page changes the pressed element, actions stay `unresolved`; a missing locator is preferred to a wrong one. A30 is unchanged. Re-confirm on change is rejected and its code removed (`6da1ade`; measurements kept in DAY5.md and the ledger). The second reference application stays at 4 of 13 verified locators; cross-origin replay is not validated. A13 stays open. See DAY5.md, "Day 5 closure".

*(rev 10, 2026-11-17)* **Re-confirm on change: stage 1 measured, budget not met.** Budget set before measuring: every re-check batch under 2 ms, the maximum, on 50, 300 and 3,000 look-alike rows. Measured: 3,000 rows 26 ms median and 42 ms max per batch for structure-only selectors; 300 rows 2.00 ms max. Stage 2 not implemented; the re-check exists behind a test switch, default off. A30 unchanged. See DAY5.md, "Stage 1: result".

*(rev 9, 2026-11-17)* **Open decision.** On a React and Material UI application the rule "any page change voids every locator check" (A30) leaves 4 of 13 actions verified. Proposed: re-check the pointer's and the focus's element right after each change, same engine, same rule. Not implemented; see DAY5.md, architecture review.

*(rev 8, 2026-11-16)* **What replay is.** The user supplies the frontend build or a running frontend server; TraceForge does not record frontend files. Replay means: user-provided frontend, recorded API fixtures, original backend unavailable, backend isolation checked independently. Where this document says "hermetic" it means that and no more; it is not completely hermetic replay.

Competitor facts come from my own knowledge plus a short web check on 2026-11-14 (mostly vendor docs and third-party write-ups). Items I could not confirm are marked *(unverified)*.

---

## 1. Verdict in one page

**The pitch as written is four products.** Each one already has a free or well-funded incumbent:

| Promised output | Who already does it | Why "we also do it" loses |
|---|---|---|
| Playwright tests from recording | Playwright `codegen` (free, first-party), Chrome DevTools Recorder, Playwright's planner/generator/healer agents | Recording clicks is a commodity. First-party codegen has the best locators. |
| API docs from traffic | mitmproxy2swagger, mitm2openapi (Rust), Postman/Akita, HAR-to-OpenAPI converters | One session gives one sample per endpoint. That is a guess, not documentation. |
| Reusable mocks | Playwright `routeFromHAR`, Mockoon, WireMock, MSW, Requestly | HAR replay is one line of Playwright. |
| Reproducible workflows | Playwright trace, Replay.io, Meticulous | Vague. Needs a definition before it can be built. |

**What nobody does well, locally and open source:** treat the UI actions and the network traffic as *one* recording and produce outputs that agree with each other. Today a developer runs `codegen` for the clicks, records a HAR for the network, hand-edits the HAR because dynamic values break matching and it contains secrets, and then debugs the flaky result. That glue work is the product.

**The differentiated MVP — "verified hermetic tests":**

> Record a flow once. TraceForge gives you a Playwright test plus the network fixtures it needs, with secrets removed, dynamic values normalised, and each API call attached to the click that caused it. **It does not hand you the test until it has replayed it green, offline, several times.**

Three things make this different from a clone:

1. **Action ↔ request causality.** Every request is attributed to the user action that triggered it. That powers meaningful waits and assertions (`click Save → expect POST /orders 201`), instead of `waitForTimeout`.
2. **Normalised, redacted fixtures.** Path IDs, timestamps, nonces and tokens are templated at capture time. This is exactly where `routeFromHAR` breaks: it matches POST bodies strictly and stores secrets verbatim.
3. **Verification before delivery.** The generator's output is run. A test that does not pass 5/5 against its own fixtures is reported as failing with the reason, not delivered as if it worked.

*(rev 2)* API documentation is cut. A standalone mock server is post-MVP.

---

## 2. Competitor analysis

### 2.1 Browser recorders → tests

| Tool | Strength | Weakness TraceForge can use |
|---|---|---|
| **Playwright codegen** | Best locator generation, free, maintained by the framework owner | Ignores network entirely. No fixtures, no API assertions, no waits tied to requests. Output is a raw transcript. |
| **Chrome DevTools Recorder** | Built into Chrome, exportable JSON | Playwright export is via third-party extensions. No network pairing. |
| **Playwright agents** (planner / generator / healer, shipped around v1.56) | Explores the app and writes tests with an LLM | Needs an LLM and a coding-agent host. Non-deterministic, needs review, sends page content to a model provider. Not local-first. |
| **Cypress Studio, Selenium IDE, Katalon Recorder** | Mature, familiar | Locked to their own runner. Brittle selectors. No network layer. |
| **Mabl, testRigor, QA Wolf, Octomind, Momentic** | Managed, self-healing | Closed, cloud, per-seat pricing. Tests live on the vendor's platform. |

### 2.2 Session record and replay

| Tool | Strength | Weakness |
|---|---|---|
| **Meticulous** | Closest idea: records sessions with network, replays with backend stubbed, visual diff per PR | Closed SaaS. Recorder is a snippet inside your app and misses requests when app code caches `fetch` early (their own docs say so). Output is a visual diff on their platform, not a test you own. |
| **Replay.io** | Deterministic time-travel debugging | A debugger, not a test or mock generator. Custom browser runtime. |
| **Playwright trace viewer** | Excellent post-mortem of a test run | Read-only. Does not produce tests, mocks or docs. |

### 2.3 Traffic → API tests, mocks, docs

| Tool | Strength | Weakness |
|---|---|---|
| **Keploy** (Apache-2.0, eBPF) | Records backend traffic into API tests and dependency mocks | Server side only. No browser, no UI actions. Linux-centric capture. |
| **mitmproxy2swagger / mitm2openapi** | HAR or mitmproxy flow → OpenAPI | Manual two-step curation. No link to UI flows. Proxy capture needs a trusted CA. |
| **Postman (Interceptor, Akita), Insomnia, Bruno** | API client ecosystems | Capture is a side feature. Cloud accounts in Postman. No UI-test output. |
| **`routeFromHAR`** | One line, built in | Strict body matching, static responses, secrets stored verbatim, service-worker requests bypass it. Teams build their own normalisation layer on top. |
| **Mockoon, WireMock, MSW, Prism** | Good mock servers | You write or import the mocks. They do not observe a browser. |
| **HTTP Toolkit, Proxyman, Charles** | Inspect and rewrite traffic | Debugging tools. No generated artefacts. Proxy needs a CA certificate. |

### 2.4 The gaps, ranked by how much they hurt

1. **Nothing joins UI actions to network calls.** Recorders ignore the network. Traffic tools ignore the UI.
2. **Recorded network fixtures rot immediately.** Dynamic IDs, timestamps and CSRF tokens break matching. Everyone hand-rolls normalisation.
3. **Recordings leak secrets.** HAR files contain cookies and bearer tokens and get committed to git.
4. **Generated tests are never checked.** Tools emit code and leave. The user finds out it is flaky in CI.
5. **Local-first options are thin.** The good correlation products (Meticulous, Mabl) are closed cloud services.
6. **Proxy-based capture is a privacy and setup tax.** Installing a root CA is a non-starter in many companies.

---

## 3. Assumptions I am challenging

| Assumption in the brief | Problem | Decision |
|---|---|---|
| Four outputs in a seven-day MVP | Four shallow features, none better than the free incumbent | One primary output (verified hermetic test). Fixtures ship because the test needs them. API documentation is cut *(rev 2)*. |
| "API documentation" from recordings | A sample of one cannot tell optional from required, or an enum from a string | Call it an **observed contract**. Aggregate across sessions per project. Mark confidence per field. Never present it as authoritative. |
| "Reusable mocks" is a feature | HAR replay exists | The value is the normalisation and redaction, not the replay. Export fixtures in a documented format. A standalone mock server is post-MVP. |
| "Reproducible browser workflows" | Undefined | Define it as the **session bundle**: a portable, redacted, versioned file that replays in TraceForge. Its real use is bug reports: QA attaches a bundle, a developer replays it offline. |
| Recording the user's everyday browser | Captures personal cookies and tabs | MVP launches a **dedicated, empty Chromium profile**. An extension for the user's own browser is later work. |
| Rust backend end to end | The in-page recorder must be JavaScript. The verifier must run Playwright (Node) | Accept it. Rust owns capture, storage, analysis, generation. A small TS recorder script and a Node subprocess are unavoidable. |
| Works on any site | Canvas apps, cross-origin iframes, OAuth popups, WebSockets, service workers all fight recording | MVP supports single-tab, same-origin-frame, fetch/XHR apps. Everything else is detected and reported, never silently wrong. |
| No AI needed / AI is the product | Both extremes are wrong | Core is deterministic and offline. An optional LLM step (naming steps, suggesting assertions) is a clean later add-on because the core already produces structured data. |

**Target user for the MVP:** a frontend or full-stack developer on a small team with a web app, little or no E2E coverage, and no wish to maintain a staging backend for tests. Not QA departments, not enterprises.

---

## 4. Product specification (MVP)

### 4.1 User journey

1. `traceforge record https://localhost:3000` — launches an isolated Chromium window and opens the TraceForge UI in the default browser.
2. The user performs the flow. The UI shows a live timeline: actions, each with the requests it caused.
3. Stop. TraceForge analyses the session: attribution, noise filtering, templating, redaction report.
4. The user reviews: deletes noise steps, picks a different locator from the candidates, adds assertions by clicking a response field or a visible text.
5. `Generate`. TraceForge writes `flow.spec.ts` + `flow.fixtures.json` + a tiny `traceforge-routes.ts` helper, then runs it 5 times against the fixtures.
6. The user gets the files plus a verification report. Failures point to the step and the unmatched request.

Everything in steps 1–6 also works from the CLI with no UI (`record`, `analyze`, `generate`, `verify`, `export`).

### 4.2 In scope

- Capture: clicks, text input, select, check/uncheck, key presses (Enter, Escape, Tab), navigations, file-free forms.
- Network: fetch/XHR with headers, bodies (text and JSON), timing, initiator. Static assets recorded as metadata only.
- Redaction at ingest with a built-in rule set and a visible report.
- Action ↔ request attribution with a confidence score.
- URL templating (`/users/123` → `/users/{id}`), volatile-field detection in bodies.
- Playwright test generation (TypeScript, `@playwright/test`).
- Fixture generation and the route helper.
- Verification loop.
- Session bundle export/import.
- Platform: Windows 11 with Google Chrome.

### 4.3 Explicitly out of scope for seven days

API documentation (OpenAPI), macOS and Linux, Microsoft Edge, Firefox/WebKit capture, browser extension, WebSocket/SSE replay (captured and shown, not replayed), cross-origin iframes, multi-tab and popups, file upload/download, drag and drop, canvas, service-worker-served requests, GraphQL-aware matching, standalone mock server, cloud sync, accounts, LLM features, visual diffing.

Each unsupported thing must be **detected and flagged on the timeline**. Silently producing a wrong test is the worst failure this product can have.

---

## 5. Architecture

### 5.1 Major decisions

| # | Decision | Chosen | Rejected and why |
|---|---|---|---|
| D1 | Capture mechanism | **Chrome DevTools Protocol** from a Rust process that launches Chromium with a fresh profile | *MITM proxy*: needs a root CA, sees no DOM events. *Extension (MV3)*: store review, `chrome.debugger` banner, harder to test; add later as a second capture source. *In-app snippet (Meticulous style)*: misses early requests, requires changing the app. |
| D2 | DOM event capture | Recorder script injected with `Page.addScriptToEvaluateOnNewDocument`, reporting through `Runtime.addBinding` | Page-to-daemon HTTP/WebSocket: blocked by the app's CSP and visible to the app. |
| D3 | CDP transport *(rev 2)* | `--remote-debugging-pipe` with inherited handles. Validated on Windows. No TCP port and no fallback | Any debugging port: another local process could drive the browser. |
| D4 | Product shape | **One binary**: CLI + local HTTP server with the React UI embedded | Tauri desktop app: adds packaging, signing and webview quirks to a 7-day plan. A Tauri shell can wrap the same server later with no core change. |
| D5 | Storage | *(rev 4)* Days 2–4: **append-only session files** behind `trait SessionStore` (§5.4a). Day 5, when the UI needs to list, query and edit sessions: **SQLite** (WAL) for the event log and projections + **content-addressed blob files** (BLAKE3, zstd) for bodies | Bodies inside SQLite: large rows, slow vacuum. Flat JSON files: no queries. A server database: not local-first. |
| D6 | Source of truth | **Append-only event log.** Actions, exchanges and endpoints are projections, rebuilt by a versioned analyser | Storing only derived data: every analyser improvement would need re-recording. |
| D7 | Redaction timing | **Before the first disk write**, in the capture pipeline | Redact on export: secrets sit on disk, and one forgotten code path leaks them. |
| D8 | Fixture replay | Generated `page.route` handlers driven by our fixture file | `routeFromHAR`: strict body matching, no templating, no sequencing. HAR export still offered for interop. |
| D9 | Locators | Own candidate generator in the recorder (role+name, test id, label, placeholder, text, CSS last), then **validated by the verifier** | Vendoring Playwright's internal injected script: best quality but an unstable internal API. Revisit if our locator quality misses the target. |
| D10 | UI ↔ daemon types | Rust types are the source; TypeScript generated with `ts-rs` | Hand-written duplicate types: drift. OpenAPI for an internal API: more ceremony than needed. |
| D11 | Verifier | Spawn `npx playwright test --reporter=json` in a temp project | Driving replay ourselves over CDP: we would be rewriting Playwright. The output is a Playwright test, so Playwright must judge it. |
| D12 | Licence | Apache-2.0 core, documented bundle format | Copyleft: hurts adoption inside companies. |
| D13 | Body capture *(rev 2)* | **Fetch-domain interception** of XHR/fetch at the response stage. The body is copied while the response is paused; the page receives it only afterwards | `Network.getResponseBody` after `loadingFinished`: measured at 66% of bodies, and it loses the login-then-redirect case (SPIKES.md, spike 3). |
| D14 | Exchange finalisation *(rev 2)* | An exchange is closed by `loadingFinished`, by 400 ms of silence after a response, by a main-frame navigation, or by session stop. Each records *how* it was closed | Waiting for `loadingFinished` only: Chrome never sends it for unread bodies or abandoned documents. |
| D15 | Body copying *(rev 2)* | Concurrent tasks, **30 s timeout per body** *(rev 3, approved 2026-11-15; was 2 s)*, cancelled on navigation and on stop. Measured: Chrome hands a paused response to the page only when its body is complete, so the timeout bounds the recorder's wait and does not change what the page sees; at 2 s every slow endpoint lost its body. Also passed through untouched: `application/x-ndjson`, `application/stream+json`, `application/jsonl`, `multipart/x-mixed-replace`, and anything sent as an attachment. The paused request is **always** continued, whether the copy succeeded or not. Streaming responses (`text/event-stream`, downloads) are continued at once and never copied | Serial copying in the event loop: one stalled body blocked the spike recorder for 20 s. |
| D16 | Process and profile hygiene *(rev 2)* | The recorder joins a kill-on-close job object before spawning anything. Each browser profile holds an exclusively locked file for the life of the recorder. At startup every profile whose lock is free is deleted | Assigning the browser to a job after spawn (race). Deleting profiles only on clean stop (leaves cookies on disk after a crash). |
| D17 | Redaction layers *(rev 2)* | (1) Labelled and pattern rules before the first write. (2) **Unknown high-entropy values are redacted by default**, labelled or not. (3) **Final scrub**: before a session is finalised or exported, the whole session is rewritten with every secret learned during it. Sessions that ended without the final scrub are quarantined: not exportable and not usable for generation until re-sanitized | Rules only: leaves unlabelled tokens and first sightings on disk (SPIKES.md gaps G1, G2). |
| D18 | Attribution result *(rev 2)* | Every request carries one explicit outcome: `action` (id, confidence, basis), `ambiguous` (candidate actions with scores), `background`, `page_load` or `unattributed`. Only `action` at or above the confidence threshold may produce a wait or an assertion. Two plausible actions means `ambiguous`, never a guess | A single action id plus a score: a wrong guess looks the same as a right one. |
| D19 | Fixture gaps *(rev 3)* | An API response the page received but whose body is not in the session (timeout, stream, download, binary, too large) is a **replay blocker**: listed with its reason by `tf_analyze::replay_blockers` and printed by `record`. The generator must refuse or mark the test incomplete. WebSocket use is recorded as a warning; WebSocket traffic is not recorded | Emitting a test that fails at replay with an unexplained unmatched request, or one that passes only because the request was never asserted. |

### 5.2 System overview

```
┌─────────────────────────── traceforge (single Rust binary) ───────────────────────────┐
│                                                                                       │
│  tf-cli ──► tf-server (axum: REST + WebSocket, serves embedded React UI)              │
│                 │                                                                     │
│                 ▼                                                                     │
│  tf-capture ──► tf-redact ──► tf-store  ◄── tf-analyze ◄── tf-codegen ◄── tf-verify   │
│   (CDP)          (rules)      (SQLite +      (attribution,   (playwright,   (spawns   │
│     │                          blobs)         templating,     fixtures)     Playwright)│
│     │                                         keys)                             │     │
└─────┼───────────────────────────────────────────────────────────────────────────┼─────┘
      │ CDP (pipe)                                                                │ subprocess
      ▼                                                                           ▼
  Chromium (fresh profile)                                              node + @playwright/test
   └─ recorder.js (injected, TS)                                         (user's machine)
```

Everything shares `tf-model`. Dependencies point one way: `model ← redact ← capture`, `model ← store`, `model ← analyze ← codegen ← verify`, and `server`/`cli` on top. `analyze` and `codegen` do **no I/O**: they take model values and return model values or strings. That is what makes them testable with golden files and reusable in a future cloud service or WASM build.

### 5.3 Rust workspace

| Crate | Responsibility | Key types / notes |
|---|---|---|
| `tf-model` | All data types, schema version, serde | `Session`, `Event`, `Action`, `Exchange`, `Endpoint`, `Locator`, `Fixture`. No logic beyond validation. |
| `tf-redact` | Rule engine: header, cookie, query, JSON-key and pattern rules | `Redactor::apply(&mut RawExchange) -> RedactionReport`. Pure. Replaces values with stable placeholders (`{{secret:authorization#1}}`) so equal secrets stay equal. |
| `tf-capture` | Browser launch, CDP session, event normalisation, body fetching, backpressure | `trait CaptureSource { fn events(self) -> impl Stream<Item = RawEvent> }`. CDP is the first implementation; extension and HAR import are later ones. |
| `tf-store` | *(rev 4)* `trait SessionStore` and `SessionSink`, the `Session` value consumers read, the file backend, and the contract test every backend must pass. SQLite backend, blob store and bundle export/import from Day 5 | `trait SessionStore`. Local implementation now; a remote one is the commercial sync seam. |
| `tf-analyze` | Attribution, noise classification, URL templating, volatile-field detection, explicit attribution outcomes | Pure. Versioned: `ANALYZER_VERSION` is stored with projections. |
| `tf-codegen` | `trait Generator { fn generate(&AnalyzedSession, &Options) -> Vec<OutputFile> }` | Modules: `playwright`, `fixtures`. All string escaping goes through one audited function. |
| `tf-verify` | Temp project scaffolding, Playwright subprocess, JSON report parsing, mapping failures back to steps | Timeouts; each replay in a job object of its own, ended as a whole *(rev 14, `job.rs`)*. |
| `tf-server` | axum REST + WebSocket, auth token, Origin/Host checks, embedded UI assets | Thin. No business logic. |
| `tf-cli` | `clap` commands, the binary | `record`, `analyze`, `generate`, `verify`, `export`, `import`, `serve`. |

Plus one non-Rust package: `recorder/` (TypeScript, bundled to a single IIFE with esbuild, embedded with `include_str!`).

Main dependencies: `tokio`, `axum`, `rusqlite` (bundled), `serde`/`serde_json`, `blake3`, `zstd`, `clap`, `ts-rs`, `insta` and `proptest` for tests, `chromiumoxide_cdp` for typed CDP messages (transport and session logic are ours, behind `CaptureSource`).

### 5.4 Capture pipeline

```
CDP events ─► normaliser ─► bounded channel (10k) ─► redactor ─► batch writer (SQLite txn / 50ms)
                 │                                                    │
                 └─ body fetch pool (8 concurrent) ─► redactor ─► blob store
                                                                      │
                                                     broadcast ─► WebSocket ─► UI
```

- CDP domains: `Page`, `Runtime`, `Network`, `Fetch` (body capture, D13), `Target` (to see and flag popups, workers and cross-origin frames).
- Bodies *(rev 2, D13–D15)*: on `Fetch.requestPaused` at the response stage a task is spawned that copies the body with `Fetch.getResponseBody` and then continues the request. The task has a 30 s timeout *(rev 3)* and is cancelled when its document navigates away or the session stops; in every outcome the request is continued. Skipped without copying: binary content types, bodies whose `Content-Length` exceeds the cap (default 2 MB), and streaming responses. Every exchange records a body state (`captured`, `skipped_binary`, `skipped_streaming`, `too_large`, `unavailable(reason)`, `none`), never an empty body standing in for a missing one.
- Finalisation *(rev 2, D14)*: an exchange is persisted once, when it is closed, with a completion value: `finished`, `failed`, `unread_by_page`, `cut_off_by_navigation`, `cancelled_before_response`, `open_at_session_end` or `redirect`.
- Hung browser *(rev 2)*: every CDP call has a timeout. If the browser stops answering for 10 s the session is ended as `browser_unresponsive`, the browser is killed, and everything already written stays valid.
- Timestamps: CDP monotonic time for ordering, wall clock once per session for display.
- Backpressure: if the channel fills, body fetching is dropped first (flagged per exchange), events never.

### 5.4a Storage interface and the path to SQLite *(rev 4)*

Implemented in `crates/tf-store`. Three rules, enforced by `tf_store::contract::check`:

1. **The unit of storage is a sealed record**: the JSON text of one `Record` after redaction (`Redacted`). A backend stores and returns that text. It never serialises a record and never sees an unredacted one, so the session format is the same whatever the backend.
2. **A session is usable only once finalised.** Before that it is quarantined and `load` refuses it. `recover` produces a usable session flagged `recovered_session`; `discard` deletes it.
3. **Consumers read a `Session`** (id and records in order) from `SessionStore::load`. The generator, verifier and UI never open files or tables.

| Operation | File backend (now) | SQLite backend (Day 5) |
|---|---|---|
| `create` / `append` | `session.partial.ndjson`, one write per record | `INSERT INTO records(session_id, seq, json)`; session row in state `partial` |
| `rescrub_if_due` | Rewrite the partial file, atomic rename | `UPDATE records SET json = ...` for rows that contain the secret, one transaction |
| `finalize` | Two streaming passes, then atomic rename to `session.ndjson` | One transaction: update rows, set state `final` |
| Quarantine | Partial file without a final file | State `partial` |
| `recover` / `discard` | Rebuild and rename / delete the recorder's files | Same steps in a transaction / `DELETE` |
| `load` | Read the final file | `SELECT json ... ORDER BY seq` |

Migration steps on Day 5, in order: implement `SessionStore` for the SQLite backend; run `contract::check` against it (same function, no changes); import each finalised file session through `load` → `create`/`append`/`finalize`; switch the one line in `record` that constructs the store; keep the file backend as the export format. Bodies move to blob files only if measurements on Day 5 call for it.

What was deliberately not built: no generic query layer, no async trait, no connection pooling, no schema versioning beyond `SCHEMA_VERSION` in the first record. They are added with the backend that needs them.

### 5.5 In-page recorder (TypeScript)

- Listens in the capture phase on `document` for `click`, `input`, `change`, `keydown`, `submit`.
- Coalesces typing into one `fill` per field. Never sends the value of `type=password` inputs or fields matching the redaction key list; sends a placeholder.
- For each target computes ranked locator candidates and checks each is unique in the document at that moment.
- Sends `{actionId, type, candidates, frame, url, monotonicTime}` through the binding. No DOM snapshot in the MVP.
- Detects and flags: shadow DOM (supported if open), cross-origin frames, canvas targets, drag gestures.
- Must not throw into the page and must not be observable beyond one non-enumerable binding.

### 5.6 Analysis

**Attribution (action → requests).** *(rev 2, D18)* Each fetch/XHR request gets exactly one outcome.

| Outcome | When |
|---|---|
| `action` (high confidence) | The browser reported the request between that action's "dispatch began" and "dispatch ended" messages on its ordered event stream. No clocks are involved (a clock-based version could not separate a field's change event from the click that follows it in the same millisecond). If the page never reports the end of a dispatch, the evidence is discarded. Basis: `sync` |
| `action` (medium) | It starts while, or within 100 ms after, another request already attributed to exactly one action completes (an awaited chain). Redirect hops and preflights inherit their parent. Basis: `chain` |
| `action` (low) | Exactly one action lies in the 10 s window and neither rule above applies. Basis: `window`. Below the assertion threshold |
| `ambiguous` | Two or more actions are plausible: rapid successive clicks, or a delayed request with several actions in the window. All candidates are stored with scores |
| `background` | Polling: same endpoint at a regular interval, or initiated from a timer with no action nearby |
| `page_load` | Started during document load with no preceding action in that document |
| `unattributed` | None of the above |

Only `action` at or above the confidence threshold (0.8) produces a `waitForResponse` or an assertion. Every other outcome still gets a fixture, so replay works, and is shown in the UI as needing review. The user can assign an ambiguous request by hand; that is stored as a user edit, not as analysis.

**Noise classification.** Analytics and telemetry hosts (built-in list plus user list), static assets, polling. Noise is not mocked strictly: the route helper answers it with a recorded or empty response and never fails the test on it.

**URL templating.** A path segment that is a redaction placeholder matches any segment *(rev 2)*. Segment is a parameter if it is numeric, UUID, ULID, long hex, or varies across sibling URLs with the same shape. Works across all sessions in a project, so it improves with more recordings.

**Volatile fields.** Request-body fields that look like timestamps, UUIDs, nonces, or that echo a value from an earlier response (the ID returned by `POST /orders` appearing in the next `GET /orders/{id}`) are marked. Echoed values become **captures**: the fixture binds them, so replay stays consistent.

**Fixture matching key.** `method + host + path_template + sorted non-volatile query + hash(body minus volatile fields)`. Multiple recorded responses for one key replay **in sequence**, the last one repeating. This handles "list, create, list again" which static HAR replay gets wrong.

*(rev 2)* Schema inference is cut together with API documentation.

### 5.7 Generated output

```
flow-name/
  flow-name.spec.ts          # readable steps, test.step() per action, API expectations
  flow-name.fixtures.json    # normalised, redacted exchanges
  traceforge-routes.ts       # ~100 lines, no dependency, checked into the user's repo
  .env.example               # names of redacted secrets, if the live mode needs them
```

*(rev 6)* **As built on Day 3** (`crates/tf-codegen`, details in DAY3.md): `flow.spec.ts`, `flow.fixtures.json`, `traceforge-routes.ts`, `playwright.config.ts`, `package.json`, `traceforge-report.json`. Differences from the list below, all open: no live mode and no `.env.example`; the clock is not frozen; a step waits on the recorded answer being served (`tf.served(id)`), not on `waitForResponse`; locators are executed as the engine's selector through `page.locator(<string literal>)` so that no recorded text is ever code; matching is exact apart from redaction placeholders and JSON spelling (no templating).

*(rev 7)* **As built on Day 4** (DAY4.md): a step is one `tf.step(...)` line: the helper resolves the locator to one element, compares it with the recorded DOM evidence, acts on that same element, then waits at most 10 s for each recorded answer. Fixtures carry `volatile` (request parts that are the clock, with the evidence) and `required` (false for background polling). Matching is by method, path, each query parameter and the JSON body structure; a call made more often than recorded is refused (this replaces "the last one repeats" below, which now holds only for background polling); two different recorded calls that both fit are refused as ambiguous. The replay result is a separate file, `traceforge-replay.json`, written by `traceforge verify`. The application's own files are not recorded: replay needs a server for them.

*(rev 16)* **As built on Day 8** (DAY8.md): the project also holds `README.md` (how to run this project, what was not generated, secrets) and `.gitignore` (`node_modules/`, `test-results/`, `playwright-report/`, `blob-report/`, `playwright/.cache/`, `traceforge-replay.json`); a README or `.gitignore` a person wrote is kept on regeneration. While any `TF_SECRET_STEP_n` is supplied, `playwright.config.ts` sets `PLAYWRIGHT_NO_COPY_PROMPT=1`, so a failure writes no page snapshot (it listed every field's value); `traceforge verify` sets the same and runs `--trace off`.

- Each action becomes a `test.step`. An action with attributed requests is wrapped as `Promise.all([page.waitForResponse(matcher), action])`. No fixed sleeps, ever.
- Two run modes from the same test: `TF_MODE=mock` (default, hermetic) and `TF_MODE=live` (real backend, fixtures unused, secrets from env).
- Clock is frozen with `page.clock` to the recording time in mock mode.
- A request with no matching fixture **fails the test** with the method, URL and nearest fixture key. It never falls through to the network.
- Recorded strings reach the generated code only through `JSON.stringify`-equivalent escaping. A page that puts `'); process.exit(); ('` in a button label must produce a harmless string literal.

### 5.8 Data model

```sql
projects (id TEXT PK, name, origin, created_at, settings JSON);

sessions (id TEXT PK,            -- ULID
          project_id FK, name, started_at, ended_at,
          status,                 -- recording | stopped | analyzed | failed | quarantined (ended without final scrub)
          schema_version INT, analyzer_version INT,
          browser JSON, redaction_profile JSON, flags JSON);

events   (session_id FK, seq INT, mono_ns INT, kind TEXT, payload JSON,
          PRIMARY KEY (session_id, seq));          -- append-only, source of truth

-- projections, rebuildable from events
actions  (id TEXT PK, session_id FK, seq INT, kind, url, frame_path,
          locators JSON, chosen_locator INT, value_ref, flags JSON,
          user_edit JSON);                         -- edits kept apart from capture

exchanges(id TEXT PK, session_id FK, seq INT, action_id FK NULL,
          attribution JSON,                        -- action{id,confidence,basis} | ambiguous{candidates} | background | page_load | unattributed
          completion, class,                       -- class: api | asset | noise
          method, url, endpoint_id FK NULL, status INT,
          req_headers JSON, res_headers JSON,
          req_body BLOB_HASH NULL, res_body BLOB_HASH NULL,
          body_state, mime, started_ns, duration_ns, redactions JSON);

endpoints(id TEXT PK, project_id FK, method, host, path_template,
          samples INT, volatile JSON);

blobs    (hash TEXT PK, size INT, stored_size INT, mime, refcount INT);
```

Blob files live at `blobs/ab/cdef…` under the data directory (`%APPDATA%/traceforge`, `~/.local/share/traceforge`, `~/Library/Application Support/traceforge`).

**Session bundle (`.tfrec`):** a zip containing `manifest.json` (format version, analyzer version, redaction report), `events.ndjson`, and `blobs/`. Import re-runs redaction with the importer's rules and rebuilds projections. The format is documented and versioned from day one: it is the contract for interop and for any future hosted service.

User edits are stored as overlays (`user_edit`), not by mutating captured data, so re-analysis never destroys the user's work.

### 5.9 Communication protocols

| Link | Protocol | Notes |
|---|---|---|
| UI → daemon | REST/JSON over HTTP on `127.0.0.1:<random>` | `POST /sessions`, `POST /sessions/:id/stop`, `GET /sessions/:id/timeline?after=seq`, `PATCH /actions/:id`, `POST /sessions/:id/generate`, `POST /sessions/:id/verify`, `GET /blobs/:hash`, `GET /projects/:id/endpoints`. |
| daemon → UI | WebSocket `/ws?session=…` | Messages: `event`, `projection_patch`, `analysis_progress`, `verify_progress`, `warning`. Each carries `seq`; the client resumes with `after=seq`, so reconnects lose nothing. |
| daemon ↔ Chromium | CDP over pipe | Commands with timeouts; a dead browser ends the session cleanly as `stopped`. |
| recorder → daemon | `Runtime.bindingCalled`, JSON payload, schema-validated | Payload size capped; malformed input dropped and counted. |
| daemon → verifier | Subprocess, JSON reporter on stdout | Hard timeout; the replay's job object is ended, never a parent-id tree *(rev 14)*. |

Auth for the local API: a random token generated per launch, delivered to the UI in the launch URL fragment and sent as a header. The server rejects requests whose `Host` is not `127.0.0.1`/`localhost` and whose `Origin` is not its own. This blocks DNS rebinding and drive-by requests from websites the user has open.

### 5.10 React front end

Stack: React + TypeScript + Vite, TanStack Query (REST), one small store for the WebSocket stream (Zustand), TanStack Virtual for the timeline, CodeMirror 6 for read-only code. Types imported from the `ts-rs` output.

| Component | Purpose |
|---|---|
| `AppShell` | Layout, routing, connection status, global warnings |
| `ProjectSidebar` / `SessionList` | Projects and their sessions, status badges |
| `RecordBar` | URL input, start/stop, elapsed time, live counters |
| `Timeline` | Virtualised list of `ActionRow`s, each expandable to its `ExchangeRow`s; separate lane for background and noise |
| `ActionRow` / `ActionEditor` | Step name, locator picker (candidates with uniqueness badge), delete, flags |
| `ExchangeInspector` | Request/response tabs, headers, JSON tree, redaction markers, attribution confidence, re-assign to another action |
| `AssertionPicker` | Click a JSON field or a status to add an expectation |
| `RedactionReport` | What was removed, by which rule; add a rule and re-apply |
| `OutputPanel` | Generated files, copy/save, `VerifyReport` with per-run results and failing step |
| `SettingsDialog` | Redaction rules, ignored hosts, size caps, browser path |

State rule: the server owns all data. The UI holds only view state (selection, expansion, filters). Edits go to the server and return as `projection_patch`.

---

## 6. Risks

### 6.1 Security and privacy

| Risk | Mitigation |
|---|---|
| Secrets written to disk or exported | Redaction before the first write (D7). Password inputs never leave the page. Bundles re-redacted on import. Automated test: seed known secrets, grep the entire data directory and every output for them — must find zero. |
| Redaction misses an unknown secret format | Default rules are broad (auth headers, all cookies, JWT shape, common key names, high-entropy query values). The report shows what was *kept* for auth-like fields. Documented as best effort, never as a guarantee. |
| Local API reachable from a malicious web page | Loopback bind, per-launch token, Host and Origin checks, no CORS headers. |
| CDP endpoint hijack | Pipe transport; fallback is a random loopback port with `--remote-allow-origins` restricted. |
| Code injection through recorded strings | Single escaping function for all generated code, property-tested and fuzzed; generated files parsed in tests. |
| Hostile recorder messages (the page controls its own JS context) | Binding payloads are untrusted: schema-validated, size-capped, never used as paths or commands. |
| Malicious `.tfrec` bundle | Zip-slip check on paths, size and entry-count limits, blobs verified against their hash. |
| Recording the user's real accounts | Fresh profile per project by default, clearly labelled window, profile deletable in one click. |
| Unlabelled secret with no recognisable shape *(rev 2)* | High-entropy values are redacted by default (D17). Low-entropy unlabelled secrets (a passphrase in a free-text field) remain a documented limit; user rules are the remedy. |
| Secret seen before it is first labelled *(rev 2)* | Final scrub before finalisation and export (D17). A crashed session is quarantined. |
| Browser profile holds real cookies and tokens *(rev 2)* | Deleted at stop; stale profiles deleted at startup using lock files (D16). |
| A stalled body copy freezes the page or the recorder *(rev 2)* | Concurrent copies, 30 s timeout, always continue (D15). |
| A generated test silently lacks a fixture *(rev 3)* | D19: every API response the page received without a recorded body is a named replay blocker; generation must refuse or flag, never skip. |
| A secret supplied at replay written to disk by a failing run *(rev 16)* | The failed-page snapshot is not taken while a `TF_SECRET_STEP_n` is supplied; verify also turns traces off. **Not covered:** traces a developer turns on, assertions a person writes on the field, screenshots and videos (untested), verify's temporary folder if verify is killed. The generated README says so. |
| Telemetry | None in the open-source build. No network calls except to the recorded site and a user-triggered browser download. |

### 6.2 Performance

| Risk | Mitigation |
|---|---|
| Heavy pages emit thousands of events per second | Bounded channel, batched SQLite transactions, bodies fetched by a limited pool. |
| Large bodies exhaust memory | Size cap, skip by content type, compress to disk, never hold more than the pool's worth in memory. |
| Recorder slows the page | Passive capture-phase listeners, locator work deferred with `requestIdleCallback` but completed before the next action is emitted. Budget: < 2 ms per action. |
| UI freezes on long sessions | Virtualised timeline, paginated REST, WebSocket patches batched per animation frame. |
| Analysis is quadratic | Attribution is a single sorted sweep. Templating groups by segment count. Target: 5,000 exchanges analysed in under 2 s. |

### 6.3 Product and technical

| Risk | Likelihood | Response |
|---|---|---|
| Attribution accuracy too low on real apps | Medium | Confidence scores, manual re-assignment in the UI, low-confidence links never become assertions. Measured against hand-labelled flows. |
| Our locators are worse than Playwright codegen | Medium | Verifier catches non-unique or stale locators. Fallback plan: vendor Playwright's generator (D9). |
| `getResponseBody` fails after navigation | Known CDP behaviour | Recorded as unavailable and flagged. If the rate is high in the spike, switch to `Fetch` domain interception for API-class requests only. |
| Pipe transport does not work from Rust on Windows | Unknown | Day-1 spike. Fallback already defined. |
| Playwright ships network-aware codegen | Possible | Our durable assets are normalisation, redaction, the bundle format and verification. Keep output plain Playwright so we complement rather than compete. |
| Seven days is not enough | Likely for the stretch items | Cut list in §7.3, agreed in advance. |

---

## 7. Implementation roadmap

### 7.1 Spikes: done

The three validation spikes ran on 2026-11-14. Procedures, results and limits are in [SPIKES.md](SPIKES.md). Spike code stays in `spikes/` as evidence and as the test app; it is not part of the product.

### 7.1a Day 1 increments *(rev 2)*

Each increment is built and tested on its own. An increment is not done until its evidence is recorded in §10.

| # | Increment | Evidence |
|---|---|---|
| 1 | `tf-model`: event model, explicit attribution outcomes | Round-trip tests; ambiguous and low-confidence results are not assertable |
| 2 | `tf-redact`: spike rules, high-entropy rule, final scrub, typed write gate | Adversarial unit tests, including tests that demonstrate the remaining gaps |
| 3 | `tf-capture` browser: pipe launch, job object, locked profiles, stale-profile cleanup | Launch and clean-close test; crash-recovery test with a killed recorder process |
| 4 | `tf-capture` CDP client: async, per-call timeout, cancellation | Hung-browser test using a suspended Chrome process |
| 5 | `tf-capture` network: finalisation, concurrent body copy with timeout, streaming exclusion | Stalled-body test; streaming test; completeness against the server request counter |
| 6 | `traceforge record`: redact, write, finalise | Seeded-secret scan; kill test; both performance budgets on the spike baseline |

### 7.2 Seven days

| Day | Deliverable | Exit test |
|---|---|---|
| 1 | *(rev 2)* The six increments in §7.1a: `tf-model`, `tf-redact`, `tf-capture`, CLI `record` | Every API request the test server received is recorded; A9, A13, A21–A24 measured |
| 2 | *(rev 4)* Locators through the Playwright engine; select, checkbox, radio, Enter, link actions; quarantine recovery and deletion; bounded queues with backpressure; `tf-store` interface over the append-only files (SQLite moved to Day 5) | Every recorded locator resolves in real Playwright; killed recorder is recoverable; nothing lost under full queues; A25 |
| 3 | *(rev 6)* `tf-codegen`: Playwright project, fixtures and route helper from a session; CLI `generate`; every blocker explicit (`step_blockers`, `replay_blockers`). Attribution was done on Day 1. **Moved to Day 4, not built:** URL templating, volatile fields, captures, noise classes | Generated files accepted by Playwright's loader; no blocker silently ignored; A28 generator half |
| 4 | *(rev 7, done)* `tf-verify` and CLI `verify`: run the generated test with the backend gone and report `passed` / `failed` / `incomplete` / `blocked`. Clock values in requests classified from evidence; structural matching; target checks at replay. **Not built:** path templating, captures, nonce detection, five runs per verify, the reference applications | A real recording replays offline and is verified, with zero requests on two independent backend counters (DAY4.md). The roadmap's "5 reference flows 5/5" is NOT met: results are from the spike test app |
| 5 | *(rev 12, closed with outstanding validation items, 2026-11-18)* Second reference application; replay request policy; SQLite backend behind `contract::check`; A13 runs. **Not met, carried forward:** the reference application is built, run and recorded but not validated: 4 of 13 actions get a verified locator, accepted under option A (DAY5.md); cross-origin replay not validated; the CLI still records to files; A13 not accepted. `tf-server` and the React UI moved to Day 6 | See DAY5.md. The policy is evidenced (19 ways out, 0 API requests) with one unexplained failure of the isolation check in 14 runs |
| 6 | *(rev 13: used instead for stability, validation and release readiness, user brief 2026-11-18; see DAY6.md. The work below is not scheduled)* Editing (`ActionEditor`, re-assign, `AssertionPicker`), `OutputPanel` + `VerifyReport`, `RedactionReport`, bundle export/import | Edit → regenerate → verify loop works; exported bundle imports on a second machine |
| 7 | *(rev 15: used instead for product validation, reliability and release readiness, user brief 2026-11-19; see DAY7.md. Of the work below, A13 verification was blocked by its control and the `Network.streamResourceContent` investigation, Windows binary and README were not done)* Hardening: acceptance suite, 30-minute soak (A14), final A13 verification, **isolated `Network.streamResourceContent` investigation (§7.2a)**, unsupported-feature flags, Windows binary, README | All §8 criteria measured and recorded, pass or fail |
| 8 | *(rev 16: user brief 2026-11-20; see DAY8.md. rev 17: the press-start rule approved and implemented 2026-11-21)* Secrets in failure artefacts; generated README, `.gitignore`, clearer failures; research on the press effect and on typing that triggers requests; A13 if the machine is prepared | Leak demonstrated and prevented by a regression test; A13 BLOCKED (not prepared) |

### 7.2a Day 7 investigation: `Network.streamResourceContent` *(rev 4)*

Isolated spike under `spikes/`, not in the production crates. The existing Fetch interception is not changed before or for this investigation.

Compare the experimental approach against Fetch interception, same machine, same test app, same harness:

| Dimension | Measure |
|---|---|
| Performance | A13 page-load and per-call figures: warmed, cold, and under load |
| Body completeness | Regression tests for the 66% failure; server counter against recorded bodies |
| Streaming behaviour | R5, R6 and a stream with an unlisted content type (the known limit) |
| Navigation handling | R9; bodies of responses read just before navigation |
| Memory | 30-minute soak, 100 MB download (R8) |
| Reliability | R1–R10 and the capture suite repeated 10 times; hung-browser test |

Replacement rule: the existing implementation stays unless the alternative shows a measurable improvement **and** no functional or reliability regression on any row above.

### 7.3 Cut list, in order

1. `AssertionPicker` (keep auto-generated status assertions only).
2. Bundle import (keep export).
3. Locator editing in the UI (keep CLI output and the review flags).

Never cut: redaction, verification, unsupported-feature flags, explicit ambiguity, body-copy timeouts, profile cleanup.

### 7.4 After the MVP

| Phase | Items |
|---|---|
| v0.2 | OpenAPI across sessions, standalone mock server (`traceforge mock`), GraphQL-aware keys, WebSocket replay through `routeWebSocket`, HAR import as a `CaptureSource` |
| v0.3 | Browser extension capture source, multi-tab, cross-origin frames, Tauri shell, macOS, Linux, Edge |
| v0.4 | Contract drift: diff the observed contract against a declared OpenAPI file or an earlier recording, as a CI command |

### 7.5 Commercial extension points (no core rewrite)

| Future paid feature | Seam that already exists |
|---|---|
| Team sync and shared session library | `SessionStore` trait + versioned bundle format |
| Hosted verification and flake analytics | `tf-verify` report format; `analyze`/`codegen` are pure and can run server-side |
| Contract drift monitoring in CI | Endpoint projections with schemas and confidence |
| Bug-report bundles from customers (web SDK) | `CaptureSource` trait + import-time redaction |
| LLM step naming and assertion suggestions | Structured `AnalyzedSession` in, `user_edit` overlays out |
| SSO, audit, policy-managed redaction rules | Redaction profile is data stored per session |
| Other outputs (Cypress, k6, Postman collections) | `Generator` trait |

Open-core line: capture, analysis, generation, verification and the bundle format stay open. Paid features are collaboration, hosting and governance.

---

## 8. Acceptance criteria

Reference set: three open-source apps run locally from pinned commits (a todo SPA, a RealWorld "Conduit" implementation with auth and CRUD, a dashboard with pagination and polling), five scripted flows in total, each with a hand-labelled ground truth.

| # | Area | Criterion | How measured |
|---|---|---|---|
| A1 | Capture completeness | ≥ 99% of fetch/XHR exchanges vs a DevTools HAR of the same scripted flow | Automated diff |
| A2 | Body capture | ≥ 98% of API-class response bodies stored; every miss flagged | Count `body_state` |
| A3 | Hermetic pass rate *(rev 2)* | 5/5 flows pass **10 consecutive runs** in mock mode with the backend unreachable; the backend request counter stays at 0 and no request leaves the machine | Playwright `--repeat-each=10` against a frontend-only server |
| A4 | No hand edits | ≥ 4 of 5 flows pass A3 with zero edits to generated files | CI |
| A5 | Live mode | ≥ 4 of 5 flows pass against the freshly seeded real backend | CI |
| A6 | Locator quality | ≥ 80% of steps use role, label or test-id locators; 0 XPath | Static count over generated tests |
| A7 | Attribution | ≥ 90% precision and ≥ 85% recall vs ground truth | Script |
| A8 | Templating | ≥ 95% of endpoints templated correctly | Vs ground truth |
| A9 | Redaction | 0 occurrences of 30 seeded secrets in the data directory, bundles and generated files | Byte-level grep in CI |
| A10 | Code safety | 100% of generated files parse; injection corpus (200 hostile strings) yields only inert literals | Parser + property test |
| A11 | No sleeps | 0 `waitForTimeout` in generated code | grep |
| A12 | Honest failure | Each of 6 unsupported features (WebSocket, cross-origin frame, popup, upload, canvas, service worker) produces a visible flag in a fixture page test | Integration test |
| A13 | Recorder overhead *(rev 2)* | **At most +10 ms** median page load and **at most +2 ms** per API call, against the same baseline and conditions as SPIKES.md (spike app on localhost, same machine, 30 alternating runs); the action-handler clause that stood here failed on Day 2 and was replaced by A29 and A30 *(rev 5)*. *(rev 4)* **Accepted only when 10 consecutive invocations on an idle machine all pass**; a passing median of one invocation is not acceptance. Every result states whether it is warmed (the budget figure), cold (first load of a fresh browser, reported) or contended (CPU load over 15% or competing work; reported, never used as acceptance). **Status: OPEN, marginal** — 7 of 8 idle invocations passed at `9b05183` (tag `perf-baseline-day1`), outlier +10.4 ms | `perf` harness, baseline and capture alternated |
| A14 | Recorder resources *(rev 2)* | **30-minute recording** with continuous traffic: < 250 MB working set, no growth trend after warm-up, zero requests lost against the server counter | Soak test, memory sampled every 30 s |
| A15 | Analysis speed | 5,000-exchange session analysed in < 2 s | Benchmark |
| A16 | UI responsiveness | 10,000 timeline rows: scroll frames < 16 ms p95, row expand < 100 ms | Browser performance trace |
| A17 | Local API security | Requests without token, with foreign Origin, or with foreign Host all rejected | Integration tests |
| A18 | Crash safety | Killing the daemon mid-recording loses < 100 ms of events and the session opens afterwards | Test |
| A19 | Time to first test | New user goes from install to a green generated test in < 5 minutes on the todo app | Manual, 3 people |
| A20 | Offline | The whole record → verify loop works with no internet access once the browser is installed | Manual |
| A21 | Hung browser *(rev 2)* | With the Chrome process suspended, the recorder ends the session as `browser_unresponsive` within 15 s, kills the browser, leaves a valid session and no orphan process | Integration test (process suspended through the OS) |
| A22 | Slow and stalled bodies *(rev 3)* | The ten regression tests R1–R10 pass: fast JSON captured exactly; slow response inside 30 s captured whole; response over 30 s and response that never completes marked `unavailable(timeout)` at 30 s and listed as replay blockers; SSE and NDJSON passed through with under 50 ms delay; WebSocket flagged; 100 MB download not buffered; navigation during a copy not held up and the copy cancelled; 20 concurrent requests unaffected by a stalled one. **Known limit, asserted by R2:** the page receives a copied response only when its body is complete | `cargo test -p tf-capture --test capture -- r0 r1` |
| A29 | Synchronous event capture *(rev 5)* | Every recorder event handler finishes within **2 ms**: the handler that captures an action (action, target identity, DOM evidence, event order) and the handlers that only note intent. Measured per action and reported as a maximum, never as a median. No locator engine call inside any handler. *(rev 18)* **Status: OPEN, with an exception for A30's press boundary (O3), accepted by the project owner on 2026-11-23.** Phase B recorded four overruns: 2.30, 2.10 and 2.10 ms, and a displayed 2.00 ms that fails the test rule (`ms < 2.0`). Comparable overruns occurred before O3 (2.10 ms capturing on 2026-11-20; 3.10 and 2.60 ms intent on 2026-11-22). No cause was established, and no regression in mean capturing-handler time was detected on the reference workflow, in a comparison run while an unrelated Chrome workload was active. The 2 ms threshold, the measurement method and the enforcing tests are unchanged ([A29 investigation](validation/phase-b-a29-investigation-2026-11-23.md)) | Per-action `capture_ms` in the session; asserted for every action in the locator, action and resolver tests |
| A30 | Asynchronous locator resolution *(rev 5; validity reworded rev 17; press boundary rev 18; sibling release rev 20, superseding rev 19)* | Generated and verified by the Playwright engine outside the handlers. *(rev 17)* **Validity.** A locator may be verified using evidence established before an interaction, provided that evidence remains valid at the boundary where the trusted interaction begins. A locator is `verified` if the page did not change between the check and the action (`before_action`; `after_action` when checked from the queue after it). For pointer-initiated interactions, a check that remains valid at pointer-down may verify the click produced by that press, and the `change` of a text field that loses focus as a result of that press (`at_press_start`), subject to these conditions: the target's recorded identity evidence remains unchanged at the interaction boundary; the press is trusted and corresponds to the recorded target; the click is completed on the same target within the same interaction task; no invalidating change occurred before the press began. Keyboard, scripted, mismatched-target and otherwise unproven interactions remain subject to the rule above (page unchanged between the check and the action). *(rev 18)* **Press boundary.** For actions a trusted press produces (the click that ends the press, and the `change` of a text field that the press blurs), only evidence established before the press began may verify them: a check made before pointer-down that still holds when the action is reported (`before_action`); or a check that held at pointer-down, under the existing press-start conditions (`at_press_start`). A check made after pointer-down never verifies them. If neither exists, the action is checked from the queue after it (`after_action`) only if no change was seen between pointer-down and that check; otherwise it is `unresolved`, with the reason. *(rev 20, superseding rev 19's known limitation)* **A press released on another element.** When the pointer goes down on one element and comes up on another, Chrome dispatches the click to their nearest common ancestor. That trusted click, in the same task as the pointer-up, is produced by the same press: the press boundary above applies to it, not the rule for mismatched targets. It is associated by that pointer sequence (where the pointer went down, where it came up, and the click's own target), never by timing. A check noted at pointer-down for the pressed element never verifies the ancestor; if no change was seen since pointer-down, the queue may verify the ancestor itself (`after_action`). A `pointercancel` ends the press, and a later keyboard click remains independent of it. Otherwise the action is `unresolved` with the reason (page changed, navigated, target removed, queue full, recording ended). Verification is never inferred from arbitrary timing, relaxed uniqueness checks, ignored structural changes or guessed selectors, and never checked against another element. The session (`resolution.when`), the generation report and the replay report (`locator_verified`) record the evidence boundary per action. A locator verified at the beginning of a press is not a claim that it remained unique throughout every subsequent DOM mutation caused by the interaction; it is a claim that the target was verified against the page state at the point the replay engine resolves the interaction target (the generated step resolves it, proves it is the recorded element, then acts on that element; DAY8.md 4.2). Resolution time and queue wait are recorded per action; over **50 ms** raises `locator_slow`; unresolved raises `locator_unverified`. No action is left pending in a finalised session. **This criterion measures and reports the cost; it does not bound it** | Resolver, mutation and press tests (`cargo test -p tf-capture --test press`); *(rev 18)* the press-boundary tests (`cargo test -p tf-capture --test boundary`); per-action `resolution` in the session |
| A28 | No silent fixture gaps *(rev 3)* | Every API response the page received whose body is not recorded is reported by `replay_blockers` with a reason, shown by `record`, and makes test generation refuse or flag (generation itself is Day 4) | Unit test now; generator test on Day 4 |
| A23 | Streaming responses *(rev 2)* | A `text/event-stream` response is delivered to the page without added delay per event (< 50 ms), is recorded as `skipped_streaming`, and does not block finalisation of other exchanges | Integration test with an SSE endpoint |
| A24 | Crash-recovery profile cleanup *(rev 2)* | After the recorder is killed, the next start removes its browser profile; profiles of a running recorder are untouched | Integration test: kill a recorder process, start cleanup, check both |
| A25 | Final scrub *(rev 2)* | A secret first seen unlabelled and labelled later is absent from the finalised session and from every export; an unfinalised session cannot be exported | Unit and integration tests |
| A26 | Rapid successive clicks *(rev 2)* | For click pairs 20, 50, 100, 250 and 500 ms apart, each firing immediate and delayed requests: **zero** requests attributed with assertable confidence to the wrong click; uncertain ones are `ambiguous` with both candidates | Labelled integration tests |
| A27 | Unknown secrets *(rev 2)* | Unlabelled random tokens of 20+ characters in bodies, headers, query strings and URL paths are absent from disk | Unit tests plus the seeded-secret scan with unlabelled seeds |

A criterion that fails on day 7 is reported as failed in the release notes. It is not relaxed after the fact.

## 9. Testing strategy

| Layer | What | Tools |
|---|---|---|
| Unit | Redaction rules, templating, volatile detection, schema merge, fixture keys, escaping | `cargo test`, `proptest` |
| Golden | Checked-in `.tfrec` bundles → analysis and generated files must match snapshots byte for byte | `insta` |
| Property / fuzz | Escaper (output always parses to the same string), redactor (seeded secret never survives), bundle importer (hostile zips) | `proptest`, `cargo-fuzz` on the importer |
| Recorder | Locator candidates and event coalescing on fixture HTML pages | Playwright component-style tests against the recorder bundle |
| Integration | Daemon + headless Chromium against the reference apps, driven by scripted CDP input | `cargo test --features e2e` |
| End to end | record → analyze → generate → verify, criteria A1–A12 and A21–A27 | Windows |
| UI | Component tests for timeline and editors; one Playwright smoke test of the whole UI | Vitest, Playwright |
| Performance | A13–A16 as benchmarks with thresholds | `criterion`, soak script |
| Security | A9, A10, A17 as permanent CI gates | — |

Determinism rule: generators take no clock and no random source. Same bundle and same options give the same bytes. That is what makes golden tests and reproducible bug reports possible.

---

## 10. Decisions and evidence

### 10.1 Decisions taken

| Date | Decision |
|---|---|
| 2026-11-14 | Narrowed MVP approved: verified hermetic tests. Spikes before production code. |
| 2026-11-15 | The ten design changes from SPIKES.md approved (now D3, D13–D18, A3, A13). |
| 2026-11-15 | All three security gaps to be addressed: final scrub, crash-recovery profile cleanup, conservative handling of unknown values. |
| 2026-11-15 | Body copying must be concurrent, bounded, cancellable. Attribution must keep uncertainty explicit. |
| 2026-11-15 | API documentation stays cut. macOS, Linux and Edge are outside the MVP. Budgets: +10 ms page load, +2 ms per API call. |
| 2026-11-15 | Day 1 accepted; Day 2 approved. A13 stays **open and marginal**, budgets unchanged. `9b05183` (tag `perf-baseline-day1`) is the performance baseline. Capture architecture is not to be changed for the measurement before Day 7. `Network.streamResourceContent` investigation scheduled for Day 7 (§7.2a). Performance results must separate cold, warmed and contended runs; no acceptance on a median alone. |
| 2026-11-15 | Day 2 scope approved: locators through the Playwright engine, wider action coverage, quarantine recovery, bounded queues with backpressure. SQLite deferred to Day 5; sessions stay append-only files behind a storage interface. Day 3 does not start before the Day 2 report is reviewed. |
| 2026-11-15 | Locators are generated and checked by Playwright's own in-page selector engine (vendored from `playwright-core` 1.65.1, Apache-2.0, `crates/tf-capture/vendor/`), loaded after page load into an isolated JavaScript world. An action without a locator the engine resolved to exactly its element is flagged `locator_unverified`; nothing is guessed. |
| 2026-11-15 | Queues: every queue in the recorder is bounded (browser events 8,192; captured events 1,024; body results 256; response body text held at once 128 MB). A full queue makes the stage before it wait, back to the paused response in the browser; nothing is dropped. The only thing given up is a body that finds no room within the 30 s copy limit: recorded `unavailable(recorder overloaded)`, listed as a replay blocker. Falling behind is written into the session as `recorder_overloaded`. |
| 2026-11-15 | Day 2 acceptance decision: event capture is separated from locator resolution. The failed "< 2 ms per action handler" clause is replaced by A29 (synchronous capture within 2 ms) and A30 (asynchronous resolution, measured, warned above 50 ms, explicit `unresolved`). Approximate locators are not to return; the Playwright engine stays the authority. A13 stays open. Day 3 waits for review. |
| 2026-11-16 | Day 3 is the generator (user brief), not the analysis features the roadmap had there. Templating, volatile fields, captures and noise classes are not built and move to Day 4, to be driven by what replay shows. Live mode, frozen clock and `.env.example` (5.7) left open. |
| 2026-11-16 | A recovered session generates nothing unless `--allow-recovered` is given; the result is then `untrusted`, never `complete`. |
| 2026-11-16 | Day 4: a request value is volatile only on evidence that it is the clock of its own request (13 or 10 digits, within 5 s before and 1 s after the request, not handed out by an earlier response). Nothing else is wildcarded. |
| 2026-11-16 | Day 4: replay never chooses between fixtures and never repeats an answer for a call recorded fewer times; both are failures. Redirects answered to API calls stay unreplayed (Playwright cannot intercept the second request, so a fulfilled 302 would reach a real server). |
| 2026-11-16 | Day 4: replay status is one of `passed`, `failed`, `incomplete`, `blocked`, `not_run`; `replay_verified: true` exists only in the replay report of a `passed` run. A recovered session is at most `incomplete`. |
| 2026-11-16 | Day 5 (user): the initial release requires the user to supply the frontend. No automatic frontend recording. Replay is not to be described as completely hermetic. |
| 2026-11-16 | Day 5: during replay only GET requests for the application's own files reach the base URL, never under a path the recording shows used by API calls, and never through an unchecked redirect. EventSource, beacons, WebSockets and other windows are refused. Interception is on the browser context, not the page. |
| 2026-11-16 | Day 5: finalisation and recovery logic is shared by the storage backends (`tf-store/src/steps.rs`); a backend only stores, replaces and publishes sealed records. SQLite schema changes go through numbered migrations (`user_version`). |
| 2026-11-18 | Replay process safety (project owner): each replay runs in a kill-on-close job object of its own, nested in the outer job, breakaway disallowed; node is resumed only after it is confirmed in the job; time-outs end the job; no `taskkill /T`, no parent-id traversal, no fallback; a stop that cannot be confirmed is an explicit failure. Implemented 2026-11-19 (WINDOWS-JOB-OBJECT.md). |
| 2026-11-20 | Day 8: a supplied secret is kept out of Playwright's failure artefacts by prevention (the snapshot is not taken, verify takes no trace), not by redacting files afterwards. Locator verification (A30) is unchanged pending a decision on the press-start rule (DAY8.md §4.6). |
| 2026-11-21 | A30 reworded (project owner's wording, DESIGN.md §8): a locator may be verified with evidence established before an interaction if that evidence remains valid where the trusted interaction begins; for a pointer press, at pointer-down, for the click that ends the press and the change of the field it blurs, under the conditions stated in A30. The report distinguishes the boundary (`at_press_start`). Never from timing, relaxed uniqueness, ignored structural changes or guessed selectors. Implemented the same day (DAY8.md, addendum). |
| 2026-11-23 | Phase B O3 accepted with an A29 exception (project owner): "Accept Phase B O3 with an A29 exception. A29 remains open. Its 2 ms threshold, measurement method, and enforcing tests stay in force." A30 gains the press boundary (§8, rev 18): a press-produced action is verified only by a check made before pointer-down that still holds, or by A30's press-start entry; a check made after pointer-down never verifies it; the queue may verify it only if no change was seen between pointer-down and the queue check; otherwise it is `unresolved`. The four Phase B overruns stand as recorded, including the displayed 2.00 ms that fails the test rule; comparable overruns occurred before O3; no cause was established; no regression in mean capturing-handler time was detected on the reference workflow; the unrelated Chrome workload stayed active during the comparison. Reports: [Phase B](validation/press-boundary-phase-b-2026-11-22.md), [A29 investigation](validation/phase-b-a29-investigation-2026-11-23.md). |
| 2026-11-23 | Open question 1 of the press-time proposal (project owner): press-produced actions keep A30's definition, the click that ends the press on the pressed element in the same task and the `change` of the field the press blurs. A click Chrome sends elsewhere after a press released on another element keeps the rule before. That it can then be verified on the page the press changed is accepted as a known limitation (A30, rev 19), kept on record by a gap test. The recorder is unchanged. |
| 2026-11-23 | Supersedes the decision above (project owner): "A trusted click produced by the same pointer press falls under A30 when the pointer goes down on one sibling, comes up on another, and Chrome dispatches the click to their common ancestor. Associate the click using evidence from that pointer sequence. Timing alone is insufficient. A pointercancel ends the association, and a subsequent keyboard click stays independent." Implemented in `recorder.js` (A30, rev 20). The rev 19 decision, its gap test and measurements stay as history (`bed3b8f`). |

### 10.2 Evidence ledger

A security, reliability or performance requirement is **not done** until it has a row here with a command anyone can run and the observed result. "Implemented" without a row means untested.

| Date | Requirement | Command | Result |
|---|---|---|---|
| 2026-11-15 | D18: ambiguous and low-confidence attributions cannot produce a wait or assertion (model level) | `cargo test -p tf-model` | 5 passed |
| 2026-11-15 | D17 layer 1: labelled and pattern redaction, value tracking | `cargo test -p tf-redact` | 45 passed (includes the rows below) |
| 2026-11-15 | A27 / D17 layer 2: unlabelled high-entropy values in bodies, headers, query strings and URL paths | `cargo test -p tf-redact opaque` | 7 passed |
| 2026-11-15 | A25 (unit part) / D17 layer 3: final scrub removes a secret written before it was labelled | `cargo test -p tf-redact finalize` | 1 passed |
| 2026-11-15 | Remaining redaction gaps are demonstrated, not assumed | `cargo test -p tf-redact gap_` | 5 passed: low-entropy unlabelled secret; same before finalise; short secret echoed; unlabelled token under 20 characters; digit-free random token (measured rate, see below). The earlier hex-encoded-copy gap is closed |
| 2026-11-15 | D3: Chrome 157 launches over a pipe, answers CDP, closes cleanly, profile deleted | `cargo test -p tf-capture --test browser launches` | passed; first reply 232 ms |
| 2026-11-15 | D16: dropping a running browser kills it and deletes its profile | `cargo test -p tf-capture --test browser dropping` | passed |
| 2026-11-15 | **A24**: recorder killed with TerminateProcess; orphan browser gone; next start removes its profile; a running recorder's profile untouched | `cargo test -p tf-capture --test browser recorder_killed -- --nocapture` | passed; orphan browser gone after 439 ms |
| 2026-11-15 | Increment 4, D3: async CDP client over the pipe; 200 concurrent calls resolve; replies matched to their calls | `cargo test -p tf-capture --test cdp` | 7 passed |
| 2026-11-15 | A21 (client half): a call to a suspended Chrome returns `Timeout` at its deadline, leaves no pending entry, and the client works again after resume | `cargo test -p tf-capture --test cdp hung_browser -- --nocapture` | passed; returned after 1002 ms with a 1 s timeout |
| 2026-11-15 | Cancelled call leaves nothing behind; killed browser fails waiting calls immediately and ends the event stream | `cargo test -p tf-capture --test cdp -- cancelled killed` | passed; waiting call released 1259 ms after kill |
| 2026-11-15 | Increment 5, D18 rules: sync dispatch, awaited chain, ambiguity, polling, page load, manual kept | `cargo test -p tf-analyze` | 13 passed |
| 2026-11-15 | Capture suite is stable under parallel load (found and fixed: inherited pipe handle hid browser exit; clock-based dispatch evidence was ambiguous for same-millisecond events) | `for i in 1..10: cargo test -p tf-capture --test capture` | 10 runs, 10/10 tests each |
| 2026-11-15 | Regression 1 for the 66% failure: body the page never reads is captured and the exchange is closed | `cargo test -p tf-capture --test capture regression_body -- --nocapture` | passed; 3 polling calls, all captured |
| 2026-11-15 | Regression 2: response read, then immediate navigation (login then redirect) | `cargo test -p tf-capture --test capture regression_response -- --nocapture` | passed; 20/20 bodies captured |
| 2026-11-15 | Regression 3: bursts cut off by navigation and reload; every request recorded; bodies for everything the page received | `cargo test -p tf-capture --test capture regression_every -- --nocapture` | passed; server received 305, recorded 315; 151/151 = 100% of responses the page received (original design: 66%); 161 cut off before the page got a response |
| 2026-11-15 | *(superseded by R1–R10 below; test renamed)* A22 with the 2 s limit: stalled body does not delay other exchanges | — | passed at the time; other requests at most 4.9 ms; reported after 2014 ms |
| 2026-11-15 | *(superseded; now asserted by R2 and R3)* Known limit: the page receives a copied response only when its body is complete | — | headers reached the page after 3515 ms for a body that completed at 3500 ms |
| 2026-11-15 | **A23**: `text/event-stream` passed straight through, never copied, capture continues afterwards | `cargo test -p tf-capture --test capture streaming -- --nocapture` | passed; 5 events, worst delivery delay 2 ms |
| 2026-11-15 | **A21 (capture half)**: suspended Chrome ends the capture as `browser_unresponsive`, browser killed, earlier events kept | `cargo test -p tf-capture --test capture hung -- --nocapture` | passed; ended after 10011 ms |
| 2026-11-15 | **A26**: click pairs 20/50/100/250/500 ms apart, 5 trials each, immediate and 150 ms delayed requests | `cargo test -p tf-capture --test capture rapid -- --nocapture` | passed; 100 requests, 0 confidently wrong; immediate 50/50 confidently correct; delayed 50/50 ambiguous with the true cause among the candidates |
| 2026-11-15 | Actions recorded with dispatch window; typed password never leaves the page; ambiguity preserved on a login/create flow | `cargo test -p tf-capture --test capture login_flow -- --nocapture` | passed |
| 2026-11-15 | Increment 6: finalisation attributes, re-seals every record, publishes atomically; torn last line tolerated; unfinalised or corrupt sessions refused | `cargo test -p tf-cli --lib` | 3 passed |
| 2026-11-15 | **A9** through the production writer: six seeded secrets pass through the browser; none on disk while recording or after | `cargo test -p tf-cli --test record recorded_session -- --nocapture` | passed; 26 records, 10 distinct values replaced, 38 placeholders, 0 hits during (25 lines scanned), 0 hits after |
| 2026-11-15 | **A25** integration: unlabelled secret is in the partial file while recording and absent from the finalised session; unfinalised session cannot be loaded | `cargo test -p tf-cli --test record final_scrub -- --nocapture` | passed |
| 2026-11-15 | **A21** end to end: frozen Chrome; recording ends by itself with a valid session, browser killed, profile deleted | `cargo test -p tf-cli --test record hung -- --nocapture` | passed; ended 10.17 s after the freeze |
| 2026-11-15 | **A24** through the binary: recorder killed; no orphan browser; session quarantined; next start removes the profile and reports the quarantined session | `cargo test -p tf-cli --test record killed -- --nocapture` | passed |
| 2026-11-15 | Ambiguous attributions survive finalisation into the session file | `cargo test -p tf-cli --test record recorded_session` and `cargo test -p tf-cli --lib finalize` | passed |
| 2026-11-15 | **A13** budgets, production pipeline, spike conditions (one browser at a time, blocks alternated, 30 runs each, release build) | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | passed 3 of 3 runs; page load +8.4 / +8.7 / +7.8 ms (budget 10); +0.34 / +0.33 / +0.31 ms per API call (budget 2) |
| 2026-11-15 | A13 caveat: with a second browser running on the same machine the page-load figure was +12.6 to +13.7 ms. Fetch interception alone accounts for it (+0.0 ms with `Fetch.enable` skipped; all other recorder features together +0.7 ms) | measured with temporary instrumentation, since removed | budget exceeded under contention |
| 2026-11-15 | Rev 3 decision: body-copy limit 30 s; streaming types, downloads and WebSockets passed through and marked; A28 no silent fixture gaps | — | approved by the user |
| 2026-11-15 | **A22 R1**: fast JSON captured exactly | `cargo test -p tf-capture --test capture r01 -- --nocapture` | passed; page had the full response after 19.8 ms |
| 2026-11-15 | **A22 R2**: slow response inside the limit captured whole; known limit asserted | `cargo test -p tf-capture --test capture r02 -- --nocapture` | passed; body complete at 3500 ms, page received it at 3513 ms, `captured`; unrelated request meanwhile 5.7 ms |
| 2026-11-15 | **A22 R3**: response over the limit marked unavailable and listed as a replay blocker | `cargo test -p tf-capture --test capture r03 -- --nocapture` | passed; reported after 30.0 s; `unavailable(timeout)` |
| 2026-11-15 | **A22 R4**: response that never completes is bounded | `cargo test -p tf-capture --test capture r04 -- --nocapture` | passed; reported after 30.0 s; 0 calls left waiting |
| 2026-11-15 | **A22 R5 / A23**: SSE passed through, never copied | `cargo test -p tf-capture --test capture r05 -- --nocapture` | passed; 5 events, worst delivery delay 6 ms |
| 2026-11-15 | **A22 R6**: NDJSON passed through | `cargo test -p tf-capture --test capture r06 -- --nocapture` | passed; 5 lines in 5 chunks, worst delay 8 ms; `skipped_streaming` |
| 2026-11-15 | **A22 R7**: WebSocket works in the page and is flagged as not recorded | `cargo test -p tf-capture --test capture r07 -- --nocapture` | passed |
| 2026-11-15 | **A22 R8**: 100 MB download not buffered | `cargo test -p tf-capture --test capture r08 -- --nocapture` | passed; first bytes after 14 ms, done after 1525 ms; recorder peak memory grew 0.0 MB; `skipped_download` |
| 2026-11-15 | **A22 R9**: navigation during an active copy | `cargo test -p tf-capture --test capture r09 -- --nocapture` | passed; navigation took 93 ms; copy cancelled; 0 calls left waiting |
| 2026-11-15 | **A22 R10**: 20 concurrent requests beside a stalled one | `cargo test -p tf-capture --test capture r10 -- --nocapture` | passed; 20 requests in 36 ms, slowest 34 ms |
| 2026-11-15 | **A28** (reporting half): unrecorded bodies the page received are replay blockers with a reason | `cargo test -p tf-analyze blocker` | passed (part of 14) |
| 2026-11-15 | A27: mixed hex strings and UUIDs always treated as random tokens; hex copy of a known secret caught | `cargo test -p tf-redact hex` | passed; 0 of 12,000 leaked |
| 2026-11-15 | **Documented limitation, measured**: unlabelled random base62 tokens with no digit are not all redacted | `cargo test -p tf-redact gap_random -- --nocapture` | passed (asserts the gap); 20 chars 2.68%, 24 chars 1.40%, 32 chars 0.36% |
| 2026-11-15 | **A14 run 1: FAILED** | `cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture` | 72,037 of 72,040 bodies; finalisation 399.9 s; peak 66.6 MB. Causes: body result arriving before its request was announced was dropped; per-secret search in redaction |
| 2026-11-15 | Fix for run 1: early body results kept; orphan results discarded after 60 s | `cargo test -p tf-capture --lib` | 8 passed |
| 2026-11-15 | Fix for run 1: one matcher for all known secrets, batched rebuild; nested secrets; 3,000 known secrets; 5,000 new tokens in one body | `cargo test -p tf-redact` | 51 passed |
| 2026-11-15 | **A14 run 2** (after fixes) | same soak command | passed; 72,040 of 72,040 bodies; 77,448 records, 0 unparsable; recorder 9.0 → 12.4 MB while recording (middle third avg 11.4, last third 12.1; 1,801 secrets remembered); peak 67.1 MB at finalisation; finalisation 13.5 s; 0 copy timeouts |
| 2026-11-15 | **A14 run 3** (final code) | same soak command | passed with the machine busy (a game running); 72,040 of 72,040 bodies; 77,448 records, 0 unparsable; middle third avg 12.0 MB, last third 12.8 MB; peak 68.2 MB at finalisation; finalisation 11.5 s; 0 copy timeouts |
| 2026-11-15 | A13 after the rev 3 changes and soak fixes, idle machine | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | passed; page load +8.8 ms; +0.39 ms per call |
| 2026-11-15 | **A13 on the final code, busy machine (a game running, CPU 28–45%, baseline 15 ms instead of 10 ms): page load FAILED 4 of 4** | same | page load +11.8 / +15.7 / +14.2 / +14.1 ms; per call +0.68 / +0.83 / +0.71 / +0.65 ms (within budget). Final code not yet measured on an idle machine |
| 2026-11-15 | **A13 on the final code (`71f1e57`), idle machine (CPU 0–6%, baseline 9.7–9.8 ms), 8 runs: page load passed 7, FAILED 1** | same | page load +10.4 (failed, first run) / +8.6 / +9.2 / +9.9 / +8.8 / +9.2 / +9.2 / +8.8 ms, median +9.2; per call +0.38 to +0.53 ms. Margin under 1 ms: not a robust pass |
| 2026-11-15 | Budget test now reports warmed, cold and machine load separately (rev 4) | same | 3 idle invocations (CPU 4–8%, 13 other chrome.exe): warmed page load +9.3 / +9.0 / +9.0 ms, p95 added +10.1 / +4.9 / +7.3 ms; per call +0.45 / +0.43 / +0.42 ms; cold first load: **invocation 1 has no valid cold figure** (it compared the baseline browser's first load with a recording browser that had already loaded the page; printed -60.8 ms, discarded, test corrected before invocations 2 and 3); invocation 2 +15.4 ms, invocation 3 +1.7 ms (2 browser launches each, too noisy to conclude). A13 remains OPEN until 10 consecutive valid idle invocations pass |
| 2026-11-15 | Full workspace suite on the final code | `cargo test --workspace` | 113 passed, 0 failed, 3 ignored (the two perf tests and one helper) |

| 2026-11-15 | **Day 2 increment 1**: locators generated and resolved in the page by Playwright's selector engine; 10 fixtures (test id, duplicate text, duplicate labels, click on a child, aria-label, duplicate links, open and closed shadow roots, generated ids) | `cargo test -p tf-capture --test locators locators_are -- --nocapture` | passed; every action has a verified preferred locator; no fixture flagged |
| 2026-11-15 | Independent check: every recorded locator (17, as code and as selector) resolved by the real Playwright library 1.65.1 in a separate browser to exactly one element, the target | same test (runs `tests/check-locators.mjs`) | 17 of 17 ok |
| 2026-11-15 | Action before the engine is loaded gets no locator and is flagged, never guessed | `cargo test -p tf-capture --test locators action_before` | passed |
| 2026-11-15 | Only verified locators are offered for generation; a locator quoting a secret is redacted and becomes unverified | `cargo test -p tf-model only_a_verified` and `cargo test -p tf-redact locator_quoting` | passed |
| 2026-11-15 | Recorder now runs in an isolated world (the page cannot call its binding); attribution evidence unchanged | `cargo test -p tf-capture --test capture -- login_flow rapid --nocapture` | passed; 100 requests, 0 confidently wrong |
| 2026-11-15 | *(superseded by A29/A30, rev 5)* **A13 clause "< 2 ms per action handler": FAILED with the Playwright engine.** Locator generation runs inside the click handler | `cargo test -p tf-capture --test locators -- --nocapture` | small fixtures: up to 5.5 ms; tables of look-alike rows: 50 rows 10.2 ms, 300 rows 35.2 ms, 3,000 rows 369 ms. Decision needed (see DAY2.md) |
| 2026-11-15 | A13 budgets after increment 1 (monitoring) | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | 2 valid idle invocations: page load +9.2 / +9.7 ms, per call +0.42 / +0.46 ms; 1 contended invocation (CPU 20%) +9.9 ms, not counted. No clear change from the baseline (+8.6 to +10.4). A13 remains OPEN |
| 2026-11-15 | Full workspace suite after increment 1 | `cargo test --workspace` | 118 passed, 0 failed |

| 2026-11-15 | **Day 2 increment 2**: select, check, uncheck, radio, Enter-to-submit (with and without a submit button), submit by click: each recorded once, in replay order, with a verified locator | `cargo test -p tf-capture --test actions each_action -- --nocapture` | passed; 9 actions in order: Select, Check, Uncheck, Check, Fill, Press, Click, Fill, Press |
| 2026-11-15 | Dispatch evidence for the new kinds: requests issued in click, change and submit handlers are attributed to the action that caused them (continuations recognised by element, `submitter` or held Enter, never by time) | same test | 9 of 9 requests attributed `Sync` to the right action |
| 2026-11-15 | Navigation by link: one click, then the navigation | `cargo test -p tf-capture --test actions link -- --nocapture` | passed |
| 2026-11-15 | Interactions that are not recorded (multi-select, file upload) are flagged `unsupported_feature`, nothing half-recorded | `cargo test -p tf-capture --test actions interactions` | passed |
| 2026-11-15 | A submit made later by a script is not credited to an earlier click with sync evidence | `cargo test -p tf-capture --test actions later_submit -- --nocapture` | passed; attributed `Window` 0.5, below the assertable threshold |
| 2026-11-15 | Stability of increments 1 and 2 | `cargo test -p tf-capture --test actions --test locators`, 8 times | 8 of 8 runs, 7 of 7 tests each |
| 2026-11-15 | Full workspace suite after increment 2 | `cargo test --workspace` | 122 passed, 0 failed |

| 2026-11-15 | **Day 2 increment 3**: a secret named after it was written in the clear is scrubbed from the partial file while still recording (rewrites spaced by ten times their own cost) | `cargo test -p tf-cli --lib rescrub` and `cargo test -p tf-cli --lib rewrites` | passed |
| 2026-11-15 | The same through the browser: unlabelled secret on disk, then named, then absent from the partial file before the recording ends | `cargo test -p tf-cli --test record final_scrub -- --nocapture` | passed |
| 2026-11-15 | `recover`: interrupted recording rebuilt with a fresh two-pass redaction, torn last line dropped, attribution applied, flagged `recovered_session`, ended `interrupted` | `cargo test -p tf-cli --lib recover_rebuilds` | passed |
| 2026-11-15 | **Limit, demonstrated:** a recorder killed between naming a secret and scrubbing the file leaves a clear copy that recovery cannot find (the dead recorder's memory is gone). This is why recovered sessions are flagged | `cargo test -p tf-cli --lib gap_recovery` | passed (asserts the gap) |
| 2026-11-15 | `discard` deletes only an interrupted recording and only the recorder's own files; refuses finished sessions and other directories | `cargo test -p tf-cli --lib discard` | passed |
| 2026-11-15 | Through the binary: recorder killed, `traceforge recover` yields a loadable flagged session with the recorded traffic, seeded-secret scan of the data directory finds nothing, `discard` refuses a finished session | `cargo test -p tf-cli --test record killed -- --nocapture` | passed; 0 hits |
| 2026-11-15 | Redactor raises a rewrite only for secrets learned from a name or shape, once | `cargo test -p tf-redact backlog` | passed |
| 2026-11-15 | Full workspace suite after increment 3 | `cargo test --workspace` | 128 passed, 0 failed |

| 2026-11-15 | **Day 2 increment 4, bursty traffic**: 10 bursts of 40 requests through an event queue of 16 and an output queue of 2, consumer 1 ms per event | `cargo test -p tf-capture --test backpressure bursts -- --nocapture` | passed; server sent 400, recorded with body 400; the capture waited 383 times, 2.8 s in total |
| 2026-11-15 | **Full queues**: consumer stopped for 4 s with 200 requests in flight, then resumed | `cargo test -p tf-capture --test backpressure full_queues -- --nocapture` | passed; 200 of 200 recorded with body; the page's requests took 4.7 s (they waited, none failed); session ended `stopped`, not `browser_unresponsive`; `recorder_overloaded` warning written |
| 2026-11-15 | **Large response bodies**: 40 x 1.5 MB (60 MB) at once against a 4 MB body budget | `cargo test -p tf-capture --test backpressure large_bodies -- --nocapture` (alone) | passed; 40 of 40 recorded whole; 39 copies waited for room; recorder peak memory grew 6.9 MB |
| 2026-11-15 | **Explicit overflow**: consumer stuck longer than a copy may wait for room | `cargo test -p tf-capture --test backpressure body_that -- --nocapture` | passed; the page received the body after 30.0 s; recorded `unavailable(recorder overloaded: no room to hold the body)`; replay blocker reported; warning counts 1 body not held |
| 2026-11-15 | **Cancellation during active recording**: stop with 400 requests in flight and a slow consumer | `cargo test -p tf-capture --test backpressure cancellation -- --nocapture` | passed; server received 400, recorded 400 (23 with body, 377 with an explicit state); end marker last; no call left waiting; shutdown 3.8 s |
| 2026-11-15 | **Graceful shutdown with pending events**: stop while the consumer is stuck on a full backlog | `cargo test -p tf-capture --test backpressure graceful -- --nocapture` | passed; 102 pending events delivered after the stop; 100 of 100 bodies; exactly one end marker, last |
| 2026-11-15 | **Slow disk writes** through the production writer (4 ms per record, output queue of 4) | `cargo test -p tf-cli --test record slow_disk -- --nocapture` | passed; server sent 320, session has 320 with body; the writer made the capture wait 320 times, 4.1 s in total; recorder peak memory grew 15.4 MB |
| 2026-11-15 | Body budget is held from copy to written record and returned on drop; unclaimed bodies return it | `cargo test -p tf-capture --lib body_budget` | passed |
| 2026-11-15 | Stability of the backpressure suite (found and fixed on the way: a test called into the page while the pipe was deliberately not being read; shutdown waited on a pipe reader blocked by a full queue; two reservation schemes that deadlocked or let bodies pile up outside the budget) | `cargo test -p tf-capture --test backpressure`, 6 times | 6 of 6 runs, 6 of 6 tests |
| 2026-11-15 | **Sustained high volume**, 2-minute pilot on the bounded pipeline (the 30-minute run is recorded with the Day 2 report) | `TF_SOAK_SECS=120 cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture` | passed; 4,840 of 4,840 bodies; 10.6 to 11.4 MB while recording |
| 2026-11-15 | A13 budgets after increment 4 (monitoring) | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | 3 idle invocations: page load +9.5 / +9.0 / +9.2 ms; per call +0.44 / +0.42 / +0.43 ms. A13 remains OPEN |
| 2026-11-15 | Full workspace suite after increment 4 | `cargo test --workspace` | 136 passed, 0 failed |

| 2026-11-15 | **Storage interface** (`tf-store`): the file backend passes the storage contract: quarantine until finalised, records returned in order and attributed, late-named secret scrubbed while recording and at finalisation, recover (flagged), discard, ids that are not plain names refused | `cargo test -p tf-store contract` | passed |
| 2026-11-15 | Session file tests after the move into `tf-store`; the recorder now reaches storage through `SessionStore` | `cargo test -p tf-store` and `cargo test -p tf-cli` | 9 passed; 6 passed |
| 2026-11-15 | Full workspace suite after the storage step | `cargo test --workspace` | 137 passed, 0 failed |

| 2026-11-15 | **A14 / sustained high volume on the final Day 2 code** (bounded queues, locator engine, storage interface), idle machine | `cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture` | passed; 72,040 of 72,040 bodies; 77,448 records, 0 unparsable; working set middle third avg 15.2 MB, last third 15.9 MB (Day 1: 12.0 / 12.8); peak 71.3 MB at finalisation; finalisation 5.4 s; 0 copy timeouts |

| 2026-11-15 | **A29, small pages, duplicate labels, nested buttons, dynamic ids** (pointer rests, then click or type): capturing handler per action, and resolution outside it | `cargo test -p tf-capture --test locators locators_are -- --nocapture` | passed; 10 of 10 verified before the action; capturing handler 0.1 to 0.6 ms, intent handlers at most 0.4 ms; resolution 0.5 to 6.6 ms; 17 of 17 locators confirmed by the real Playwright library |
| 2026-11-15 | **A29 / A30, look-alike rows**: 50, 300, 3,000 rows, once pointed-then-clicked and once by a script with nothing checked ahead | `cargo test -p tf-capture --test locators look_alike -- --nocapture` | passed; capturing handler 0.1 to 0.6 ms at every size; resolution: 50 rows 10.4 ms before / 3.2 ms after (queued 23.4 ms); 300 rows 20.0 / 10.5 ms (queued 9.7 ms); **3,000 rows 374.1 / 122.3 ms, both reported as `locator_slow`**; each locator is its own row's |
| 2026-11-15 | **A30, rapid consecutive clicks**: 20 real clicks with no pause, alternating two buttons whose handlers change the page | `cargo test -p tf-capture --test resolver rapid -- --nocapture` | passed; 20 actions in order; 13 verified before, 7 unresolved (11 / 9 in another run); no action carries the other button's locator; capturing handler at most 0.6 ms |
| 2026-11-15 | **A30, navigation immediately after a click** | `cargo test -p tf-capture --test resolver navigation -- --nocapture` | passed; pointed click: verified before, then navigation; scripted click: verified after in 5.5 ms (the check won the race in this run; when it loses the action is `unresolved`, asserted either way); order of actions and navigations kept |
| 2026-11-15 | **A30, DOM mutation immediately after a click** (handler renames the button) | `cargo test -p tf-capture --test resolver dom_mutation -- --nocapture` | passed; scripted click: `unresolved (the page changed before the target could be verified)`, reported in the session; pointed click: verified before, with the name the button had when clicked (`Save`), not what it became |
| 2026-11-15 | **A30, target removal before verification** | `cargo test -p tf-capture --test resolver target_removed -- --nocapture` | passed; `unresolved (the target was removed before it could be verified)`; the captured evidence still names what was clicked |
| 2026-11-15 | **A30, high volume while the resolver is busy**: 30 scripted clicks in one task on a 300-row table, a real click meanwhile, then 100 clicks in one task | `cargo test -p tf-capture --test resolver high_volume -- --nocapture` | passed; 30 of 30 verified after, in order, each its own row; engine time 312 ms in total; wait in the queue 3 ms for the first, 375 ms for the last; the real click's input waited 0.4 ms and its locator 286 ms; of 100 at once: 11 already verified, 64 queued and verified, 25 refused `too many actions were waiting for a locator` and reported |
| 2026-11-15 | **A30, cancellation and shutdown with pending locator work** (10 actions on a 3,000-row table, stop at once) | `cargo test -p tf-capture --test resolver cancellation -- --nocapture` | passed; stopped in 174 ms; 10 actions in order, all settled `the recording ended before the target could be verified`; end marker last |
| 2026-11-15 | No action is pending in a finalised session; results that arrive after the action are merged at finalisation; a locator that quoted a secret becomes unresolved | `cargo test -p tf-store finalisation_settles`, `cargo test -p tf-redact locator_quoting`, `cargo test -p tf-cli --test record recorded_session -- --nocapture` | passed; login flow at machine speed: 4 verified before, 4 after, 0 unresolved |
| 2026-11-15 | Stability of the locator, action and resolver suites | `cargo test -p tf-capture --test resolver --test locators --test actions`, 5 times | 5 of 5 runs, 13 of 13 tests |
| 2026-11-15 | A13 budgets after the resolver change (monitoring) and a 2-minute soak | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture`; `TF_SOAK_SECS=120 ... soak` | 3 idle invocations: page load +9.1 / +9.0 / +8.9 ms; per call +0.39 / +0.40 / +0.40 ms; soak 4,840 of 4,840 bodies, 10.5 to 11.4 MB. A13 remains OPEN (ten consecutive idle invocations not yet run) |
| 2026-11-15 | Full workspace suite after the resolver change | `cargo test --workspace` | 144 passed, 0 failed |

| 2026-11-15 | Rapid-interaction root cause and speed matrix (follow-up 1) | `cargo test -p tf-capture --test investigate -- --ignored --nocapture --test-threads=1` | Unresolved actions: check ahead lost the race to a click 1 ms after pointer-down, then the page changed; queue never saturated. Idle: 19 of 20 at zero pauses, 20 of 20 with any pause of 20 ms or more; no check ahead 0 of 20 in all 8 rows. 24 busy threads: 79 of 80. Scripted clicks on a reactive page 0 of 20, each with its cause |
| 2026-11-15 | Human-paced pointer clicks all verified; scripted and no-check-ahead all explicit | `cargo test -p tf-capture --test resolver pointer_clicks` | 20 of 20 before the action; 0 of 20 and 20 warnings in each of the other two configurations |
| 2026-11-15 | Property, style and shadow-root changes invalidate a locator; two boundaries pinned | `cargo test -p tf-capture --test mutation` | 6 of 6: value, checked, sheet and rule counts, inline style, any open shadow root, host attributes detected; in-rule declaration edit and late-attached shadow root NOT detected (gap tests) |
| 2026-11-15 | Visibility read inside a handler breaks A29 | `cargo test -p tf-capture --test resolver` with `checkVisibility` in the handler | 10.60 ms and 2.00 ms handlers on a 300-row page; read removed, suite back under 2 ms |
| 2026-11-15 | Keyboard select anomaly explained | `cargo test -p tf-capture --test actions keyboard_select` | `focus()` in an unfocused window fires no focusin; with real focus the select is verified before the action. Both sequences asserted |
| 2026-11-15 | Queue saturation: nothing lost, oldest first, bounded memory | `cargo test -p tf-capture --test resolver high_volume memory_held`; `cargo test -p tf-analyze every_step` | 131 clicks = 131 settled actions; refused ones all later than queued ones; 600 elements clicked, 256 remembered; `step_blockers` lists every action without a verified locator |
| 2026-11-15 | Cost of checking ahead | `investigate` as above, `speculative_resolution_cost` | Rest 40 ms: 6 to 23 checks, 2 to 19 unused, 119 to 279 ms; no rest: 23 checks, 19 unused at every dwell; 3 of 3 verified with, 0 of 3 without. Input held up at most 2.6 ms |
| 2026-11-15 | A13 budgets after the follow-up (monitoring) | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture`, 3 times, CPU 0 to 10% | Page load +9.8 / +9.6 / +9.3 ms; per call +0.44 / +0.43 / +0.42 ms. A13 remains OPEN |
| 2026-11-15 | Full workspace suite after the follow-up | `cargo test --workspace` | 154 passed, 0 failed |

| 2026-11-16 | Generator: 15 required cases, exhaustive blocker check, hostile text, malformed sessions | `cargo test -p tf-codegen` | 19 of 19. `no_blocker_is_ever_silently_ignored`: 64 sessions, 192 blockers, each in the report once, each stops the test at its place, none generated or waited on |
| 2026-11-16 | Generated projects are accepted by Playwright's loader (not run) | same; `playwright test --list` on 13 generated projects with Playwright 1.65.1 | 13 of 13 list 1 test in 1 file. No browser replay was run |
| 2026-11-16 | Generated route helper answers as recorded | same; `drive-routes.mjs` runs the generated helper on its generated fixtures | Repeated calls answered in recorded order, last repeats; unrecorded and unavailable calls failed and listed; redacted parts wildcarded, everything else exact; other origins blocked |
| 2026-11-16 | A28 generator half: an unrecorded body is never replaced | `cargo test -p tf-codegen t10 no_blocker` | Each of 5 body states, a redirect and a lost body: no `response` in the fixture, listed in the report, call fails on replay |
| 2026-11-16 | `generate` through the binary from a real recording and from the store | `cargo test -p tf-cli --test generate` | 2 of 2. 6 recorded actions = 6 steps in order; login wait attached to the sign-in click; 0 of 6 seeded secrets in any generated file (raw, URL-encoded, base64); cross-origin frame makes the result `incomplete`; quarantined refused by the store; recovered blocked, `untrusted` with the flag; regenerated bytes identical |
| 2026-11-16 | A10, partial: hostile recorded text stays in string literals | `cargo test -p tf-codegen hostile` | 9 hostile strings in 7 positions: code structure unchanged, 5 loaded by Playwright. The 200-string corpus of A10 is not built |
| 2026-11-16 | Generation time | `cargo test -p tf-codegen --release large -- --nocapture` | 500 actions and 5,000 exchanges, 14.4 MB of output: 18 ms release, 250 ms debug. Real session through the binary: 18 ms |
| 2026-11-16 | Full workspace suite after Day 3 | `cargo test --workspace` | 175 passed, 0 failed |

| 2026-11-16 | Day 3 limitation reproduced: generated test from a real recording, replayed against a file server | manual run of the Day 3 project (`4ac5a78`) with `playwright test` | Hung 30 s at step 4, "Test timeout of 30000ms exceeded", no reason given; cause: `_=Date.now()` against an exact URL pattern, and a wait with no limit |
| 2026-11-16 | Volatile classification: only the clock of the request itself | `cargo test -p tf-analyze volatile` | passed: cache-buster 1 ms before its request, seconds, JSON number and string; not a 13-digit id, yesterday's time, a name used twice, or a value an earlier response handed out |
| 2026-11-16 | Matching: the ten cases (timestamps, meaningful parameters, methods, bodies, repeats, ordering, missing, additional, redacted, ambiguous) | `cargo test -p tf-codegen t16` | passed: 23 calls through the generated helper, each answered or refused as expected; diagnostics name the difference and do not repeat made-up values |
| 2026-11-16 | Replay verdict: 16 single defects each remove `passed` and state a reason | `cargo test -p tf-verify` | 3 passed |
| 2026-11-16 | **A3 (spike app only): a real recording replays with the backend gone** | `cargo test -p tf-cli --test replay reference_flow -- --nocapture` | passed: `passed`, 7 of 7 steps with proven targets, 6 of 6 recorded calls answered once; trap on the backend's old port 0 connections; file server 0 `/api/` calls; page showed the recorded answers in order (file server would answer 503); cookie held the redacted fixture value; 7 replays in a row passed |
| 2026-11-16 | Replay fails loudly when recording and page disagree, without reaching a server | same test | 7 tampered projects: no classification, meaningful parameter, missing response, ambiguous pair, other body, one call fewer, failure with a supplied secret: each `failed` for its own reason; both counters still 0 |
| 2026-11-16 | A9 for replay output | same test | 0 of 6 seeded secrets (raw, URL-encoded, base64) in the project, the replay report or the printed output; a secret supplied through `TF_SECRET_STEP_2` in none of them, passing or failing |
| 2026-11-16 | Replay catches page changes since the recording, including Day 2's two gaps | `cargo test -p tf-cli --test replay page_changes -- --nocapture` | passed: duplicate in DOM, CSS declaration edit revealing a duplicate, late shadow root: `locator_ambiguous`; other element, changed text: `locator_mismatch`; removed, navigated away: `locator_missing`; target replaced every 15 ms: `locator_detached` 4 of 4; unrelated continuous change and a shadow root attached during the click: `passed` |
| 2026-11-16 | Unrecorded bodies and a redirect never pass; cross-origin frame keeps the result `incomplete` | `cargo test -p tf-cli --test replay -- unrecorded a_recording` | passed; 0 calls reached a server |
| 2026-11-16 | Recovered session: blocked without permission, at most `incomplete` with it | `cargo test -p tf-cli --test replay recovered` | passed |
| 2026-11-16 | Bounded waits and shutdown | `cargo test -p tf-cli --test replay waits -- --nocapture` | passed: unmet wait reported at its 1.2 s limit as "the page never made it"; a stuck replay with a 6 s limit stopped after 6.4 s, 10 processes started, 0 left; nothing serving the application: `blocked` |
| 2026-11-16 | Replay cost | reference test output; `cargo test -p tf-codegen --release large -- --nocapture` | generation 18 ms; replay startup 907 to 1,055 ms, execution 244 to 290 ms, total 1,339 to 1,491 ms (5 runs, CPU 2%); 1,000 calls matched against 5,000 fixtures in 327 ms. Replay memory not measured |
| 2026-11-16 | Stability of the replay suite | `cargo test -p tf-cli --test replay`, 4 times | 4 of 4 runs, 6 of 6 tests |
| 2026-11-16 | Full workspace suite after Day 4 | `cargo test --workspace` | 186 passed, 0 failed, 7 ignored |

| 2026-11-16 | **Second reference application: NOT evidenced** | `cypress-io/cypress-realworld-app` at `0729f68` cloned to `reference/rwa`, installed with scripts disabled | Build refused twice by the session's permission system; nothing built, run or recorded |
| 2026-11-16 | Replay request policy: 19 ways out of a replay | `cargo test -p tf-cli --test replay api_traffic -- --nocapture` | passed: image, script, stylesheet, frame, navigation, EventSource, beacon, form POST, WebSocket, worker, other window, other origin, two redirects, polling through teardown, service worker: each refused and reported; new files and a redirect to a file allowed and listed; the file server received 0 `/api/` requests in every case |
| 2026-11-16 | **Isolation check failed once, unexplained** | `cargo test --workspace --no-fail-fast` | `reference_flow_replays_offline_and_is_verified` failed at `replay.rs:278` (a backend counter was not 0); message lost. 13 later runs passed. Polling through teardown ruled out (0 in 4 runs). Both counters now record what hit them |
| 2026-11-16 | SQLite backend meets the storage contract | `cargo test -p tf-store` | 19 passed, 1 ignored: `contract::check` on both backends; same session from both; file session copied in and out; scrubbed secret absent from the database bytes; writer killed with `abort()` then recovered with all 500 records; migrations (newer database refused untouched, failed migration rolled back); 4 writers and a reader; 5,000 records |
| 2026-11-16 | The backend does not show in generated files | `cargo test -p tf-codegen the_storage_backend` | passed: byte-identical project from the file and the SQLite session |
| 2026-11-16 | SQLite against files, 2 KB records | `cargo test -p tf-store --release storage_cost -- --ignored --nocapture` | 10,000 records: append 142 ms file / 1,939 ms SQLite; finalise 448 / 1,417 ms; load 130 / 254 ms; 23.8 / 46.8 MB. 50,000: append 0.7 / 11.4 s; finalise 2.5 / 8.3 s. Machine slow that day (next row) |
| 2026-11-16 | **A13: FAILED 5 of 5, runs not valid** | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | CPU 0 to 2%, but baseline page load 20.0 to 22.5 ms (Day 1: 9.7); added +16.7 / +20.5 / +19.2 / +18.3 / +18.3 ms; per call +0.95 to +1.21 ms. The tagged baseline commit `9b05183`, run the same hour: +18.3 / +15.2 / +16.8 ms, failed 3 of 3. Recorder code unchanged since Day 3. The machine is about twice as slow as on Day 1, cause not found. A13 remains OPEN |
| 2026-11-16 | Full workspace suite after Day 5 | `cargo test --workspace --no-fail-fast` | Final run 196 passed, 1 failed, 8 ignored; an earlier run 195 passed, 2 failed. Failed: the unexplained isolation check (earlier run only), and `tf-redact one_body_with_thousands_of_new_tokens_is_fast` (both runs) at 6.2 to 6.6 s against 5 s on the slowed machine (code unchanged) |
| 2026-11-17 | **Second reference application: recorded, NOT validated** | `cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture` (5 plain or diagnostic runs) | `cypress-realworld-app` at `0729f68`: 13 actions recorded; 4 of 13 verified locators (3 before `80cf265`); replay `incomplete`, 0 of 12 fixtures served; 0 connections to port 3001 and 0 non-file requests to the frontend server in every run |
| 2026-11-17 | Why locators fail on the reference app | `TF_DIAG=1` on the same test, 4 runs | In 13 of 13 actions the target was the same node, in the page and unique at the action. 10 checks made ahead were voided by Material UI's press effect inside the pressed element (span inserted at mouse-down, class changed at mouse-up); the check after the action succeeded once. No target was replaced before its action |
| 2026-11-17 | **Experiment, not committed:** re-confirm on change | working-copy change to `recorder.js`, reverted; 3 runs | 13 of 13 verified, 13 generated, 12 of 12 fixtures served, replay `passed` 3 of 3 with the API stopped, both counters 0; 57 change batches per run, largest 2.2 to 2.3 ms on the page's thread. Awaits approval (DAY5.md, architecture review) |
| 2026-11-17 | Labelled short ids are not secrets; secrets behind labels still are | `cargo test -p tf-redact labelled_short gap_a_short random_base64url` | passed; base64url 24 chars 1.54% not redacted (1.28% have no digit), 32 and 43 chars unchanged |
| 2026-11-17 | CORS credentials flag survives redaction | `cargo test -p tf-redact cors_` | passed; before the fix the recorded sign-in response was refused by the browser at replay |
| 2026-11-17 | Recorder profile: password manager off, nothing else | `cargo test -p tf-capture --test browser the_throwaway` | passed: three settings in the throwaway profile only, kept by Chrome, no weakening flag, Safe Browsing not off |
| 2026-11-17 | Form submissions carry no dispatch evidence on the reference app | `TF_DIAG=1`, submit and request lines | the page stops `submit` before it returns to `window` (2 of 2 forms); sign-in request issued about 20 ms later; attribution `ambiguous`, kept |
| 2026-11-17 | Full workspace suite | `cargo test --workspace --no-fail-fast` | 200 passed, 1 failed (`tf-redact one_body_with_thousands_of_new_tokens_is_fast`, 7.5 s against 5 s, unchanged code path), 9 ignored |
| 2026-11-17 | Stage 1 budget for re-confirm on change, written and committed (`fa73efd`) before measuring | DAY5.md, "Stage 1: budget" | every batch under 2 ms, maximum not median, structure-only selectors, 50 / 300 / 3,000 look-alike rows, pressed-button and redrawn-table situations |
| 2026-11-17 | **Stage 1: re-confirm cost, structure-only selectors** (two runs) | `cargo test -p tf-capture --test reconfirm -- --ignored --nocapture --test-threads 1` | **budget not met.** 50 rows: max 0.7 ms. 300 rows: max 2.00 ms (both runs). 3,000 rows: median 26.0 to 26.7 ms, max 35.7 to 42.1 ms when pressed; 10.6 to 11.0 / 22.7 to 24.2 ms when the table is redrawn. Every re-check held; the click after 20 presses verified before the action with its own row's locator. Stage 2 not implemented |
| 2026-11-17 | Stage 1: re-confirm cost, role selectors (information for stage 3) | same command | 50 rows median 2.6 ms; 300 rows 14.7 to 18.8 ms; 3,000 rows 715 to 725 ms median, up to 835 ms |
| 2026-11-17 | Re-confirm switch off changes nothing | `cargo test -p tf-capture --no-fail-fast` | 65 passed, 0 failed, 7 ignored (2 are the stage 1 measurements) |
| 2026-11-17 | Full workspace suite after stage 1 | `cargo test --workspace --no-fail-fast` | 200 passed, 2 failed, 11 ignored. Failed: `tf-redact one_body_with_thousands_of_new_tokens_is_fast` (known, unchanged code path) and **`tf-cli waits_are_bounded_and_a_stuck_replay_is_stopped_with_its_processes`: one process of the stopped replay still alive 500 ms later (pid 3672, which process not recorded). Unexplained.** The same test alone passed 3 of 3. The replay stage runs no recorder code |
| 2026-11-18 | Locator decision: option A (user); re-confirm code removed | `git diff 74dc6c6 6da1ade -- crates/` | empty: `recorder.js` as before the experiment; `cargo test -p tf-capture` 65 passed, 0 failed, 5 ignored |
| 2026-11-18 | **Redaction timing test: cause found and fixed** | profiling test (temporary), then `cargo test -p tf-redact` | cloning 10 regexes per string cost 5.56 to 5.77 s of a 5.74 to 6.75 s body (a clone starts with empty search caches); shared regexes (`fa70fda`): body 0.66 to 0.75 s, test 0.71 to 0.74 s against 5 s (limit unchanged); 6,351-line corpus byte-identical before and after; 57 of 57 tests pass |
| 2026-11-18 | Teardown test: process identity | `cargo test -p tf-cli --test replay waits_are_bounded -- --nocapture` | the test named processes by id only; now id and creation time, with role; normal end (11 processes seen), timeout stop (10) and `traceforge` killed from outside (10): 0 left 500 ms after, alone and in 3 workspace runs and 5 runs of the replay file. The failure of 2026-11-17 not reproduced; cause not established |
| 2026-11-18 | **Ambiguous-fixture case failed under load: test defect, fixed** | workspace run 2; replay file run 5 | the test assumed 10 fixtures (twin id 11); a recording that caught one more background poll had 11 (twin 12), the replay correctly said "1, 12", the test expected "1, 11". Fixed in `279bce1`. Possibly the "isolation failure" of 2026-11-16 (same line number once the d02f2d1 lines are counted); not provable |
| 2026-11-18 | A13, 5 release invocations after a restart | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` | **failed 5 of 5**: page load +10.6, +11.4, +12.4, +12.8, +12.2 ms (budget 10); per call +0.80 to +0.92 ms (budget 2); baseline page load 19.2 to 21.6 ms against 9.7 on Day 1. Not valid acceptance runs; A13 stays OPEN |
| 2026-11-18 | Reference application at `279bce1` | `cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture` | 13 actions, 4 verified and generated, 12 fixtures, 0 served, 0 connections to port 3001, 0 non-file requests; `incomplete` (session `1795012470173-30880`) |
| 2026-11-18 | Full workspace suite, final | `cargo test --workspace --no-fail-fast` | **202 passed, 0 failed, 9 ignored** (two earlier runs the same day: 202/0/9, and 201/1/9 from the ambiguous-fixture defect) |
| 2026-11-18 | **Day 5 closed as an engineering milestone, with outstanding validation items** (user decision) | `git status`, `git log -1` | clean at `f9451f6`; carried forward: A to E in DAY5.md (reference application, cross-origin replay, A13, teardown failure and `taskkill /T`, other limitations). No criterion marked met that was not |
| 2026-11-18 | Day 6 baseline suite at `46f50f9` | `cargo test --workspace --no-fail-fast` | 201 passed, 1 failed, 9 ignored: the ambiguous-fixture test assumed the sign-in fixture is id 1 (a poll recorded first made it 2); fixed in `a55eaff` |
| 2026-11-18 | Reference application reproduced | `vite build` to a temporary directory; `cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`, 3 runs | build byte-identical (`index.html`, JS, CSS); 3 recordings identical: actions 1, 6, 7, 13 verified, 9 unresolved with reasons; 13 API log lines = 1 readiness probe + 12 page requests = 12 fixtures, all with bodies |
| 2026-11-18 | **Reference application: why 0 fixtures are served** | the same, with the diagnostic replay (`23bf08a`) | generated test stops at step 2 (no verified locator): 0 of 12; with the 9 unresolved steps written by hand: **12 of 12 served**, 0 unexpected, 4 of 4 generated targets proven (2 runs). 0 connections to port 3001, 0 non-file requests, in all 6 replays |
| 2026-11-18 | False "other origin" warning for the API's origin (CORS preflight) | `cargo test -p tf-codegen --test generate t17` | fixed (`458963a`); the test fails without the fix |
| 2026-11-18 | Blocked other-origin requests counted two ways (1 and 11) | `cargo test -p tf-verify` | fixed (`cfe94a5`): count of all requests, distinct addresses beside |
| 2026-11-18 | **A13: Day 1 commit against current code, alternated, mains, Turbo** | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` in a worktree of `9b05183` and here, 4 pairs | Day 1 commit +12.8 to +17.5 ms; current +13.3 to +14.3 ms; no-recorder page load 19.3 to 22.4 ms (Day 1: 9.7); per call +0.85 to +1.06 ms. Not a recorder regression; the machine changed; cause not found; no acceptance attempt. A13 OPEN |
| 2026-11-18 | A13 conditions | power status, `powercfg`, CIM counters | morning on battery with "Silent" (yesterday's runs did not record power); afternoon mains, "Turbo"; Chrome 158 since 08:35; CPU 0 to 3%, disk idle, GPU idle, about 13 GB free |
| 2026-11-18 | Stale parent ids on this machine | CIM process listing | 16 processes (including `explorer.exe`) name a parent id that has ended or belongs to a later process (13 ids). Direct `taskkill /T` test not achieved: no id reuse in 1,000 attempts. Whether `taskkill /T` checks creation times: unknown |
| 2026-11-18 | Viewport | headless `--dump-dom`; Playwright against the reference app | recorder 758×482, replay default 1280×720; reference side menu identical at both, absent at 500×700 (600 px breakpoint) |
| 2026-11-18 | Full workspace suite, Day 6 final | `cargo test --workspace --no-fail-fast` | **204 passed, 0 failed, 9 ignored** (at `23bf08a`) |
| 2026-11-19 | Replay lifecycle before the job object | `cargo test -p tf-cli --test replay replay_process_lifecycle_cost -- --ignored --nocapture` at `8316d6b`, 2 runs | start-up median 2191 / 2198 ms, shutdown 335 / 354 ms, time limit to `verify` returning 364 / 363 ms; handles flat; 4 to 5 MB; 0 left |
| 2026-11-19 | **Job's active count drops before exit** | temporary probe in `tf-verify/tests/job.rs`, not committed | `ActiveProcesses` 0 and the member list empty about 0.3 ms after `TerminateJobObject`; the processes' handles signaled 10 to 12 ms later. So `Job::stop` also waits on each member's handle |
| 2026-11-19 | Start-up cost of the job | temporary probe, not committed, 6 runs each | `node -e 0`: plain 74 to 76 ms; in a job 159 ms with a system-wide Toolhelp thread lookup (81 ms of it), 74 ms with a snapshot of the runner alone (lookup 0.2 ms, committed). Browser launch inside the job as outside (335 / 335 ms) |
| 2026-11-19 | **Containment tests A to H, module level** | `cargo test -p tf-verify`, 6 runs (1 with `--test-threads=1`; the last two after the final changes and at `60b5e4c`'s state) | 9 of 9 each time. Three-level tree all in the job, ended in 10 ms; Playwright: node and 8 `chrome.exe` in the job, none outside; breakaway refused (error 5), and from inside node's own job started but still in the replay job; refused assignment: never ran, handles 89 → 90 over 20; refused resume: never ran; 20 runs median 9 ms, handles 89 → 89; holder killed: tree and suspended runner gone in 12 ms |
| 2026-11-19 | **Stale or spoofed parent (test F)** | same | a process created with `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` naming the replay process (created after it): not in the job, still running after the job was ended and after it was closed; the replay process ended with `0xDEAD`. Control: `taskkill /T` on a dummy ended the process that only named it as parent. Whether `taskkill /T` checks creation times: still unknown, no longer relevant |
| 2026-11-19 | Closing the job alone ends its processes | `cargo test -p tf-verify --test job closing_the_job -- --exact --nocapture`, 3 runs | a three-level tree, its job's only handle closed without the job being ended: all gone within 9 to 13 ms (`bed2f60`) |
| 2026-11-19 | CLI teardown with the job object | `cargo test -p tf-cli --test replay waits_are_bounded -- --exact --nocapture`, 3 runs | normal end 10 to 13 processes, 0 left; time-out: job ended, none left after 89 to 96 ms, reported; `traceforge` killed: 10 processes, 0 left |
| 2026-11-19 | Replay lifecycle with the job object | as before the change, 2 runs | start-up median 2199 / 2180 ms, shutdown 346 / 372 ms, time limit to `verify` returning 148 / 159 ms; handles 167 flat; 4 MB; 0 left |
| 2026-11-19 | Full workspace suite with the job object | `cargo test --workspace --no-fail-fast` | **214 passed, 0 failed, 10 ignored** at `22708bf` (+9 job tests, +1 unit test; the extra ignored one is the lifecycle measurement of `8316d6b`); **215 passed, 0 failed, 10 ignored** at `bed2f60` (+ the job-close test). Clippy: no new warnings |
| 2026-11-19 | **A13 control: Day 1 commit, its own harness, 3 invocations** | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` in a worktree of `9b05183` (removed after) | no-recorder page load 18.6 / 18.6 / 19.0 ms (control limit 11, Day 1 9.7); added +14.3 / +15.2 / +14.7 ms; per call +0.86 / +0.83 / +0.93 ms. On battery, "Silent", CPU 0 to 2%. **Control failed: no acceptance attempt; A13 OPEN** |
| 2026-11-19 | A13 environment history | event logs, Windows Update history, uninstall keys | Day 1 ran inside one boot (11-14 20:20 to 11-16 10:19); every slow figure is after it. No OS update in between; NVIDIA FrameView and ASUS IOMap kernel services installed around it; cause not determined |
| 2026-11-19 | Reference workflow 1, 4 runs | `cargo test -p tf-cli --test replay independent_reference_application -- --ignored --nocapture` | as Day 6: 13 actions, 4 verified, 12 fixtures with bodies, 7 ambiguous; generated `incomplete`, 0 served; by hand 12 of 12; 0 connections to 3001. Action 2's reason varies between runs |
| 2026-11-19 | **Reference workflow 2 (payment with search), 3 runs** | `cargo test -p tf-cli --test replay independent_reference_payment -- --ignored --nocapture` | 10 actions, 2 verified, 10 fixtures with bodies, 8 ambiguous; generated `incomplete`, 0 served; by hand 9 of 10 served and `failed`: `GET /users/search?q=Da` never made (the page searched twice while typing; one fill recorded). 0 connections to 3001 |
| 2026-11-19 | Why locators stay unresolved, both workflows | the recorder's `ahead` notes in the sessions | 17 unresolved: 15 Material UI press effect or style injection (Day 5 root cause), 1 the field's own value attribute while typing, 1 a clickable `<li>` with no role (no check ahead attempted) |
| 2026-11-19 | Generated project run outside TraceForge | frontend served by hand; `node …/@playwright/test/cli.js test` | runs; fails at the first step not generated with TraceForge's message; writes `test-results/` into the project |
| 2026-11-19 | Full workspace suite, Day 7 | `cargo test --workspace --no-fail-fast` | **217 passed, 0 failed, 11 ignored** at `e0e6e5e` |
| 2026-11-19 | Recorded evidence on steps not generated; end-of-replay check as shipped | `cargo test -p tf-codegen` | 24 passed; t18 fails without the comment's escaping, t19 fails if `finish` stops reporting unmade calls (both checked) |
| 2026-11-20 | **Secrets in failure artefacts, before and after the fix** (synthetic secret; 4 failure scenarios × plain, trace, html and verify-like runs) | scratch driver, then `cargo test -p tf-cli --test replay a_supplied_secret_is_in_no_failure_artefact` | before: the secret in `error-context.md`, the HTML report's copy and `trace.zip` after the entry, never before it; printed only by a person's assertion. After: none in the snapshot surfaces; traces a developer turns on and assertions on the field still hold it. Test passes; fails with the config guard or verify's switch removed (both checked) |
| 2026-11-20 | Generated README and `.gitignore`; clearer failures | `cargo test -p tf-codegen`, `cargo test -p tf-cli --test generate`, `--test replay reference_flow` | pass; the README followed as written on a generated project; the missing-response case fails without the new message (checked) |
| 2026-11-20 | Press effect on the reference application, both workflows (product recorder) | `TF_DIAG=1 cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture` (each alone) | 4 of 13 and 2 of 10 verified, as Day 7. From the check to pointer-down nothing changes for 10 of 13 presses (3: the previous ripple removed, re-checked); every ripple, blur and style change is after pointer-down |
| 2026-11-20 | Playwright's resolution moment; descendant-only changes | `node spikes/day8/counter.js`, Playwright 1.65.1, Chrome | a click resolves before it presses (a twin revealed by the press: clicked the original; twin before the press: strict mode violation). Textless descendant changes alter match counts 1→2, 1→0, 1→2, 1→2 (`:has()`, sibling combinator, `img alt`, `aria-label`) |
| 2026-11-20 | **Press-start rule, prototype outside the tree** (scratch copy of `bedfda7`, recorder identical to `0ef4462`, own build folder) | the same commands in the copy; 9 adversarial pages | workflow 1: 13 of 13 verified, `complete`, verify `passed` with the API stopped, 13 of 13 targets proven, 0 connections to 3001 (2 runs); workflow 2: 8 of 10. Refused as required: change before the press, keyboard click, release elsewhere, target renamed by the press; intent handler at most 0.8 ms. Not in the product |
| 2026-11-20 | Search typing timeline; async call stacks | `TF_DIAG=1` workflow 2; `node spikes/day8/asyncstack.js` | each search 206–220 ms after its input, from a timer, outside every dispatch; with async call stacks Chrome names "setTimeout in `onSearchInput`" for the search and "setInterval" for a poll. Cost not measured |
| 2026-11-20 | A13 preconditions (read only) | boot time, power plan, process list | AC, Turbo; last boot 2026-11-19 18:23; Armoury Crate, PowerToys, NVIDIA Overlay, Radeon Software, Rainmeter running. Not prepared: no control run |
| 2026-11-20 | Full workspace suite, Day 8 | `cargo test --workspace --no-fail-fast` | **218 passed, 1 failed, 11 ignored** at `2f7a0fe`; the failure is A29's 2 ms limit in `rapid_consecutive_clicks…` (2.10 ms, first action), code unchanged since Day 5; 8 of 8 reruns pass (0.40 to 1.30 ms); cause not proven; threshold unchanged |
| 2026-11-21 | **A30 press boundary: adversarial pages** (11 cases: the nine of DAY8.md 4.5, a script clicking from the press's own pointer-up, a press with no effect) | `cargo test -p tf-capture --test press -- --nocapture` | written first: failed on the recorder at `2784bbe` (case 1 verified after the action). With the rule: passes; verified at the press for the ripple, the twin the press reveals (unique when the press began), the checkbox and both actions of a fill ended by a press; refused for a target the press renames, a change before the press (the locator "Pay" never used), a keyboard click, a press released elsewhere, the scripted click; a target replaced by the press got no click from Chrome. Capturing handler at most 0.40 ms, intent handler with the press's work 0.50 ms |
| 2026-11-21 | **A30 press boundary: reference application, both workflows** | `cargo test -p tf-cli --test replay <name> -- --ignored --nocapture --exact`, `<name>` `independent_reference_application` or `independent_reference_payment_flow` (one at a time, 4 runs each) | workflow 1, 4 of 4: 13 of 13 verified (3 before, 10 at the press), `complete`, verify `passed` with the API stopped, 12 of 12 served, 13 of 13 targets proven, 0 connections to port 3001. Workflow 2, 3 of 4: 8 of 10 (2 before, 6 at the press), search field and contact row unresolved (target removed), 4 of 4 targets proven, diagnostic `failed` as Day 7. Run 1 of workflow 2 (straight after workflow 1): Chrome stopped answering a second after the first page load, before any input; `browser_unresponsive` after 1,500 s, 0 actions; cause not proven. Handlers: capturing 0.30 to 0.50 ms, intent 0.70 to 1.00 ms |
| 2026-11-21 | Full workspace suite, press boundary | `cargo test --workspace --no-fail-fast`; `cargo clippy --workspace --all-targets`; `cargo fmt --all -- --check` | **220 passed, 0 failed, 11 ignored**; clippy: the 16 warnings known before, none in this change; fmt: 923 differences (899 at `2784bbe`), 24 from the new test file and the shared test module it includes, 1 in `replay.rs` |
| 2026-11-22 | **A30 press boundary (O3): synthetic pages** (V2–V6 and the boundary cases, each under four press lengths; every verified locator checked with Playwright on the page before the press) | `cargo test -p tf-capture --test boundary -- --nocapture` | with the recorder at `30f6772`: 24 verified locators wrong on the page before the press. With O3: 0 wrong, 80 verified; 5 of 5 tests passed in 7 runs in a row with the final code; 27 results that were right on `30f6772` are now `unresolved`, by the rule as worded. `press.rs` both variants passed; `mutation.rs` 10 of 10. Earlier runs during the change hit A29 twice (the A29 row below) ([Phase B](validation/press-boundary-phase-b-2026-11-22.md), sections 4 and 5) |
| 2026-11-22 | **A30 press boundary (O3): reference application, both workflows, against Phase A** | `cargo test -p tf-cli --test replay <name> -- --ignored --nocapture --exact`, fast and with `TF_PRESS_HOLD_MS=50` (40 recordings, one at a time) | 460 of 460 actions as in Phase A (100 `before_action`, 320 `at_press_start`, 40 `unresolved`), 0 differences, none of the 420 verified lost; 0 connections to port 3001 ([Phase B](validation/press-boundary-phase-b-2026-11-22.md), sections 6 and 7) |
| 2026-11-22 | Full workspace suite, O3 | `cargo test --workspace --no-fail-fast` (twice); `cargo clippy --workspace --all-targets`; `cargo fmt --all -- --check` | run 1: 230 passed, 1 failed (`deadlines.rs`, which presses nothing; passed 9 times since; cause not established), 13 ignored; run 2: **231 passed, 0 failed, 13 ignored**; clippy: the 16 known warnings; fmt: 1,000 differences (969 at `30f6772`), the 31 more in test code ([Phase B](validation/press-boundary-phase-b-2026-11-22.md), section 8) |
| 2026-11-23 | **A29 with O3: controlled comparison** (HEAD's recorder alternated with O3's, predeclared counts, one test process at a time) | `cargo test -p tf-cli --test replay independent_reference_application -- --ignored --nocapture --exact` (60 runs, 30 per recorder, fast and `TF_PRESS_HOLD_MS=50`) and `cargo test -p tf-capture --test boundary -- --nocapture` (60 runs, 30 per recorder), each with the recorder built in turn | **A29 OPEN, exception accepted by the project owner.** Neither recorder reached 2 ms. Reference: no capturing handler over 1 ms (at most 0.6 ms with HEAD, 0.8 ms with O3); an intent handler reached 1.2 ms once with each. O3 minus HEAD, mean capturing time: +0.007 ms (95% −0.007 to +0.023). Zero overruns in 390 O3 actions across 30 runs: the nominal one-sided 95% bound of 0.77% assumes independent actions, which grouping within runs does not give; it cannot exclude Phase B's 0.43%. Phase B's four overruns (2.00 to 2.30 ms) stand; cause not established; an unrelated Chrome workload was active throughout ([A29 investigation](validation/phase-b-a29-investigation-2026-11-23.md)) |
| 2026-11-23 | **A30 press boundary, V8**: presses that do not end in one click on the pressed element. Double clicks (fast, each press held 50 ms, and 150 ms apart), presses released on a sibling (fast and held 50 ms), touch presses cancelled, a native drag; every verified locator checked with Playwright on the page a replay resolves it on | `cargo test -p tf-capture --test boundary presses_that_do_not_end_in_one_click -- --nocapture` (10 runs) | **passed 10 of 10**: 24 actions per run, every one as expected and true of the page a replay resolves it on. Double clicks: each click judged by its own press (after a renaming mousedown, the second click verified on the page the first press made, or `unresolved`). Touch presses cancelled, and native drags (Chrome sends `pointercancel` when the drag starts): a later action ended by the keyboard keeps the rule before, never the cancelled press's check. Handlers at most 0.50 ms capturing, 0.70 ms intent. All 7 tests of the file passed together |
| 2026-11-23 | **Gap, accepted (A30, rev 19)**: a press released on a sibling whose mousedown hides a look-alike of the group the click lands on | `cargo test -p tf-capture --test boundary gap_a_press_released_elsewhere_is_verified_on_the_page_the_press_changed -- --nocapture` (10 runs) | passed 10 of 10, as the gap it records: verified `after_action` with `getByRole('group', { name: 'Payment' })`, fast and held 50 ms, a locator Playwright finds matching two groups on the page before the press. As a V8 case, before the decision, it failed 20 of 20 (10 runs, both press lengths). If this test fails, the gap is closed |
| 2026-11-23 | **A30 sibling release, reproduced before the change (rev 20)**: the rev 19 gap test made to require `unresolved` when the press hides the second `Payment` group, run on the recorder at `bed3b8f` | `cargo test -p tf-capture --test boundary -- --exact a_press_released_on_a_sibling_keeps_the_press_boundary --nocapture` | **failed**, as expected, fast and held 50 ms: both verified `after_action` with `getByRole('group', { name: 'Payment' })`, which Playwright finds matching 2 groups on the page before the press. The test was then folded into V8, where the same case is "drag released on a sibling, the press hides a look-alike": run with the recorder at `bed3b8f`, it fails the same way |
| 2026-11-23 | **A30 sibling release (rev 20), V8 with the change** | `cargo test -p tf-capture --test boundary -- --exact presses_that_do_not_end_in_one_click --nocapture` (10 runs); the five other `boundary.rs` tests and `cargo test -p tf-capture --test press -- --nocapture` once each | **V8 passed 10 of 10**: 28 actions per run, every verified locator found alone on the page a replay resolves it on. Released on a sibling, fast and held 50 ms: page unchanged, `after_action` with `getByRole('group', { name: 'Payment' })`, 20 of 20; the press hides a look-alike, `unresolved` (O3's reason), 20 of 20; a ripple only, `unresolved`, 20 of 20. A touch press cancelled, then a keyboard click: `before_action`, independent of the touch, 10 of 10. Handlers at most 0.80 ms capturing and 0.80 ms intent; in the first run after the change, before these 10, an intent handler took 1.50 ms. The other five boundary tests passed. `press.rs` passed both variants; its case 6 (released on another button, with a ripple) is now `unresolved`, not verified at the press, as asserted |

**Not yet evidenced** (not done): A13 page load with a robust margin (7 of 8 idle runs pass, median +9.2 ms); A1 and A2 on reference applications; A18 event-loss bound; A3 and A4 on the five reference flows (Day 4 evidence is the spike test app, one replay per verify); A5–A8, A10–A12, A15–A17, A19, A20 (later days).

<!-- ledger rows -->
