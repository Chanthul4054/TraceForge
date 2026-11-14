# TraceForge — Validation Spike Report

Date: 2026-11-14. Machine: Windows 11 Pro 10.0.26300, Rust 1.99.1 (MSVC), Node 24.20, Chrome 157.0.8103.52, Playwright Chromium 153.0.8010.12.

All code is throwaway and lives in `spikes/`. No production code was written.

## Summary

| Spike | Question | Result | Recommendation |
|---|---|---|---|
| 1 | Can Rust launch Chromium on Windows, talk CDP over a pipe, and never leave orphans? | 9 of 9 checks pass | **Go** |
| 2 | Do recorded actions arrive across navigations, and is every secret removed before disk? | 15 of 15 checks pass; 32 unit tests pass, 4 of them prove known gaps | **Go, with three conditions** |
| 3 | Can response bodies be captured reliably and replayed offline, deterministically? | **Original design failed** (66% of bodies). Replacement passes 10 of 10 checks | **Go with the replacement design** |

One architectural assumption failed and was replaced. Two acceptance criteria in `DESIGN.md` need rewording. Details are in each section and collected in "Design changes" at the end.

## How to reproduce

Prerequisites: Rust, Node, Google Chrome installed at the default path (or set `TF_CHROME`).

```bash
cd spikes/replay && npm install
```

```bash
cd spikes && cargo build --release && cargo test --release
```

```bash
./target/release/tf-spikes.exe spike1
```

```bash
./target/release/tf-spikes.exe spike2
```

```bash
./target/release/tf-spikes.exe spike3
```

```bash
./target/release/tf-spikes.exe perf
```

To reproduce the failed original design, prefix `spike3` or `perf` with `TF_BODY=network`.

Each run prints PASS/FAIL lines and writes `spikes/results/<name>.json`. Recorded sessions are in `spikes/out/<name>/session.ndjson` and can be inspected by hand.

The test target is a small app in `spikes/app/`: a static frontend plus a JSON API on `localhost:4417`. It has a login, list/create calls, a polling call every second, a delayed call, 40-request bursts, a redirect, a 204, a 3 MB response, a binary response, two pages, and a same-origin and a cross-origin iframe. Six secrets are seeded in `app/seeds.json` and the app emits them in headers, cookies, bodies, query strings and echoed text.

---

## Spike 1 — Launch, CDP pipe, process management (Windows)

### Implementation

- `src/cdp.rs`. Two anonymous pipes are created with `CreatePipe`. Only the browser's ends are inheritable. Chromium is started with `--remote-debugging-pipe --remote-debugging-io-pipes=<read handle>,<write handle>` and a fresh `--user-data-dir`. No TCP port is opened.
- Messages are NUL-terminated JSON. A reader thread splits them and feeds a channel.
- **Process management:** before spawning anything, the recorder puts *itself* in a Job Object with `KILL_ON_JOB_CLOSE`. Every child inherits the job, so the whole browser tree dies when the recorder dies for any reason. This avoids the race of assigning the browser to a job after it has already spawned children.
- Clean shutdown is `Browser.close`, wait for exit, delete the profile directory.

### Test procedure

`tf-spikes spike1`. Process trees are listed through `Get-CimInstance Win32_Process` before each kill and checked afterwards with `Get-Process`.

### Actual results

| Check | Result |
|---|---|
| Recorder joins kill-on-close job | Pass |
| System Chrome, headless | First CDP reply 330 ms, 11 processes, clean exit 121 ms, 0 left, profile deleted in 24 ms |
| System Chrome, headed | First reply 261 ms, clean exit 162 ms, 0 left |
| Profile path with a space and `é` | First reply 231 ms, clean exit 121 ms |
| Playwright Chromium 153, headless | First reply 685 ms, clean exit 183 ms, 0 left |
| Network events over the pipe | Pass |
| **Chromium killed mid-recording** | Pipe EOF detected in 5 ms. 0 of 11 processes left. Session file intact |
| **Renderer crash** (`chrome://crash`) | `Inspector.targetCrashed` after 106 ms. Browser still answers. New tab usable. Warning record written to the session |
| **Recorder killed with TerminateProcess** | 11 browser processes before, 0 after. Session file readable, 0 torn lines |

### Limitations

- Windows only. The pipe code uses Win32 handles; macOS and Linux need the fd 3/4 variant, which is not validated.
- Two browser builds tested. Edge and older Chrome versions were not.
- A **hung** browser (alive but unresponsive) was not simulated. The only protection is a 20 s call timeout.
- Rust's `std::process::Command` inherits every inheritable handle. Production code should pass an explicit handle list.
- The TCP-port fallback from `DESIGN.md` D3 was not tested because the pipe worked.
- The profile directory is **not** deleted when the recorder is killed (see Spike 2, condition 2).

### Recommendation: **Go**

Pipe transport and job-object cleanup work on Windows. Keep D3 as written and drop the port fallback from the plan.

---

## Spike 2 — Recorder binding and redaction before disk

### Implementation

- `recorder.js` is injected with `Page.addScriptToEvaluateOnNewDocument` and reports through `Runtime.addBinding`. It sends clicks and completed text entries with ranked locator candidates (test id, role and name, label, CSS). For password inputs and fields with sensitive names it sends `secret: true` and **no value**.
- `src/redact.rs`. The store accepts only the type `Redacted`, whose constructor is private to the redactor. There is no code path from a raw CDP event to the file that skips it.
- Rules: `Authorization`, `Cookie`, `Set-Cookie` and any sensitively-named header; sensitive query parameters; sensitive JSON keys at any depth, including JSON embedded in a JSON string; form and multipart fields; URL userinfo; token shapes with no label (JWT, `Bearer …`, GitHub, Stripe, AWS, Slack).
- **Value tracking:** every value removed once is remembered together with its URL-encoded, base64 and JSON-escaped forms, and is then removed wherever it appears: other fields, URL paths, plain text. A final pass runs over each whole serialized record.
- Equal secrets get equal placeholders (`{{secret:3}}`), so replay stays consistent.

### Test procedure

1. `cargo test --release`: 32 unit tests. 28 adversarial cases must not leak. 4 `gap_*` tests assert that a leak **does** happen, so the limits are demonstrated, not assumed.
2. `tf-spikes spike2`: a scripted flow (login, list, link navigation, same-origin iframe, cross-origin iframe, reload, history back) driven with real mouse and keyboard input through CDP. Afterwards every file TraceForge wrote is scanned byte-by-byte for each seeded secret in raw, URL-encoded, base64 and UTF-16 form.
3. To prove the scan is meaningful, the harness also counts how often each secret appeared in the **raw** CDP stream.

### Actual results

| Check | Result |
|---|---|
| Actions across navigation, reload, history back | All delivered, in order |
| Same-origin iframe | Delivered |
| **Cross-origin iframe** | **Not delivered.** The frame is visible as a separate target, so it can be flagged |
| Typed password | Never present in any binding payload |
| Secrets in the raw CDP stream | All 6 present: session cookie 61 times, CSRF 10, token 9, refresh token 3, API key 1, password 1 |
| **Secrets in persisted session data** | **0 hits** across 26 records. 8 distinct values replaced, 35 placeholders on disk |
| Records valid JSON after redaction | 26 of 26 |
| Generated test and fixtures (from Spike 3) | 0 hits |
| Chromium's own profile directory | **2 hits**: token and CSRF value in Session Storage, plaintext, UTF-16 |
| Profile deleted at session end | Yes, in 52 ms |

Adversarial unit cases that pass: bearer and basic auth, multi-cookie headers, multi-line `Set-Cookie`, custom key headers, mixed-case query parameters, nested JSON and arrays, numeric secrets, unlabelled JWT, vendor tokens, form bodies, multipart bodies, JSON inside a JSON string, URL userinfo, `Referer` carrying a token, a secret echoed later in an innocuous field, in a URL path, URL-encoded, base64-encoded, in HTML, a secret containing quotes and backslashes, and a secret learned from a later field of the same record.

### Limitations

Proven gaps (each has a test that demonstrates the leak):

| Gap | Example | Consequence |
|---|---|---|
| G1. Opaque secret that is never labelled | `{"data": "<random token>"}` | Written as-is |
| G2. First sighting unlabelled, labelled later | Token appears in a URL path before the login response names it | The first record is already on disk |
| G3. Transformed secret | Hex-encoded, hashed, or a substring of a larger base64 blob | Written as-is |
| G4. Short secret (< 8 characters) echoed elsewhere | A 4-digit PIN repeated in a message | Replaced where labelled, not hunted elsewhere |

Other limits:

- **Chromium writes secrets to its own profile.** That is outside TraceForge's write path but it is on the user's disk until the profile is deleted. If the recorder is killed, the profile stays behind.
- Over-redaction: every cookie value is replaced, including harmless ones such as `theme=dark`. JSON bodies are re-serialized with sorted keys.
- Not covered: the Windows page file, crash dumps, and anything in recorder memory.
- Cross-origin iframes need per-target attachment. Out of MVP scope; must be flagged, never silent.
- Redaction is keyed on English field names.

### Recommendation: **Go, with three conditions**

1. **Re-scrub at stop.** When a recording stops, rewrite the session once with the full set of learned secrets. This closes G2 for every completed session. Interrupted sessions are re-scrubbed on next start, before they can be opened or exported.
2. **Profile hygiene.** Delete the profile at session end (validated) and delete stale profiles at startup (not yet built).
3. **State the guarantee honestly** in the product: labelled and pattern-shaped secrets are removed before the first write; unlabelled opaque values (G1, G3) are best effort. A user-defined rule list is the remedy and is already in the design.

---

## Spike 3 — Body capture, attribution, deterministic offline replay

### The failed assumption

`DESIGN.md` §5.4 said: fetch the body with `Network.getResponseBody` when `loadingFinished` arrives. Measured on Chrome 157:

| Finding | Evidence |
|---|---|
| Chrome sends **no `loadingFinished`** for a `fetch()` whose body the page never reads | The app's polling call (`fetch('/api/ping')`, body ignored) never completed. First run: server received 514 API requests, recorder persisted 142 |
| Chrome sends **no further events** for requests of a document that was navigated away | 0 of the cancelled requests were recorded in the first run |
| Bodies of responses overtaken by a navigation are evicted | `No resource with given identifier found` |
| Bodies the page did not read cannot be fetched afterwards | `No data found for resource with given identifier` |

After adding finalisation for those cases, every request was recorded (322 of 322), but only **66.3%** of responses had a body (130 ok, 6 deliberately skipped, 69 unavailable of 205). The dangerous subset is "page reads the response, then navigates at once", which is exactly a login followed by a redirect.

### The replacement, implemented and measured

1. **Sweep.** An exchange is finalised when `loadingFinished` arrives, **or** when it has had a response and been silent for 400 ms, **or** when the main frame commits a new document, **or** when the session stops.
2. **Fetch-domain interception.** `Fetch.enable` for XHR and fetch at the response stage. On `Fetch.requestPaused` the recorder copies the body with `Fetch.getResponseBody`, then calls `Fetch.continueRequest`. The page receives the response only after the copy exists, so eviction cannot happen.

### Test procedure

`tf-spikes spike3` runs three parts.

- **A. Stress.** Three rounds of: 40-request burst, redirect + 204 + 3 MB + binary, 20 requests fired immediately before a navigation, a page-2 call, back, 40 requests with a reload in the middle. The server's own request counter is the ground truth.
- **B. Attribution.** Every request in the test app names the button that caused it (`?cause=…`). The harness clicks "slow" (request fires 1.2 s later) and then "load" 200 ms afterwards, then creates an item, then bursts.
- **C. Replay.** Record login → list → create → navigate → echo. Generate `flow.spec.ts` and `flow.fixtures.json` **from the redacted file on disk**. Restart the server with `--static`, so the frontend is served but every `/api/*` call is counted and answered 503. Run the test 10 times in parallel and 10 times serially. Then run once with the frozen clock disabled as a negative control.

### Actual results

**A. Body capture**

| | Original (`TF_BODY=network`) | Replacement (default) |
|---|---|---|
| Server received / recorder persisted | 322 / 322 | 350 / 362 |
| Responses with body, or deliberately skipped | 66.3% of 205 | **100% of 195** (192 ok, 3 binary skipped) |
| Unavailable | 69 | 0 |
| Finalised by the sweep | 6 unread, 53 at navigation | 47 unread, 5 at navigation |
| Cancelled before any response | 114 | 164 |

The recorder persists more than the server received because some requests are cancelled by navigation before they leave the browser. Those are recorded as `cancelled`.

**B. Attribution:** 45 of 46 labelled requests correct (97.8%). 7 polling calls classified as background. The one miss is the delayed request, attributed to the later click, as predicted.

**C. Replay**

| Check | Result |
|---|---|
| Generated | 8 steps, 7 fixtures, 7 response waits, 5 text assertions |
| Seeded secrets in generated files | 0 |
| 10 runs in parallel | **10 passed**, 0 failed, 0 flaky. Median 2.3 s per test |
| 10 runs serial | **10 passed**, 0 failed, 0 flaky. Median 1.34 s, p95 1.35 s |
| API calls reaching the backend during 20 replays | **0** |
| Negative control, clock not frozen | Fails as expected: `bucket 179467260` expected, `…64` received |
| Unusable recording | Generation refuses with a reason; no file written |

What made replay deterministic, each exercised by the flow:

- Server-generated IDs come from fixtures, so the follow-up `GET /api/items/{id}` matches.
- The client-generated UUID and timestamps in request bodies are masked by path, not compared.
- Redacted fields (password, API key) are masked the same way, so a placeholder password still matches.
- The same `GET /api/items` call returns different lists before and after the create; fixtures are replayed in recorded order.
- `page.clock.setFixedTime` is set to each step's recorded time.

**Performance** (30 runs per condition, alternating; localhost server)

| Measure | Baseline | Original mode | Replacement mode |
|---|---|---|---|
| Page load, median | 11.3–11.6 ms | 12.1 ms (+4.3%) | 19.9 ms (+76%, **+8.6 ms**) |
| 40-request burst (2.2 MB), median | 13.8–13.9 ms | 17.4 ms (+26%) | 49.2 ms (+254%, **+0.9 ms per request**) |
| Recorder cost per click | 0.001 ms | 0.011 ms | 0.011 ms |
| 5,000 requests through the pipeline | — | 5.6 s, 887 req/s, 0 lost | 5.7 s, 885 req/s, 0 lost |
| Recorder peak memory | — | 117.7 MB | **64.6 MB** |
| Session file for 5,000 × 2 KB | — | 14.6 MB | 14.6 MB |
| Replay | Recording took 2.7 s; replay 1.34 s per test | | |

### Limitations

- **Interception sits in the page's critical path.** In one stress run a `Fetch.getResponseBody` call for a request whose page had navigated away blocked for the full 20 s call timeout. The spike's client is synchronous, so the whole pipeline stalled for that time. Production must fetch bodies concurrently with a short timeout (about 2 s) and always continue the request.
- Streaming responses (server-sent events, long downloads) would be held until complete. They must be excluded from interception by content type. Not tested.
- The relative overhead is inflated by a localhost server with ~0.3 ms responses. Against a real network, +0.9 ms per request is small. As written, criterion A13 ("page load +10%") **fails** in the replacement mode.
- "Offline" means the backend is off and nothing leaves the machine. The frontend is still served, because it is the code under test. `DESIGN.md` A3 says "network access disabled", which is imprecise.
- Polling is recognised only with four or more samples. In the short replay flow one polling call was attributed to an action, so the generated test waits for it. That is why serial replay takes 1.34 s instead of about 0.5 s. It is correct and deterministic but slower than necessary.
- Time-window attribution cannot handle delayed requests. On this app that is 1 in 46; on apps with debouncing or queued work it will be worse.
- A step's frozen time is the click time. UI that shows a time-derived value computed a few milliseconds later can straddle a boundary. The verification loop would catch this; it did not occur in 20 runs.
- **Evidence is narrow:** one app, written by me to exercise known hard cases, with 8 steps and 7 fixtures. This shows the mechanism works. It does not show the pass rate on real applications. That is what `DESIGN.md` criteria A3–A7 are for.
- The 30-minute soak in A14 was not run; 5,000 requests took 5.7 s. Chromium's own memory was not measured.
- Assertions here are text snapshots taken by the test harness after each step. The product still needs its own way to choose assertions.

### Recommendation: **Go with the replacement design**

The original body-capture design is a no-go. The sweep plus Fetch interception is a go, and its cost (+0.9 ms per API call, +8.6 ms per page load) is acceptable for a recording session. The concurrency requirement above is the main engineering risk carried into day 1.

---

## Failure handling

| Situation | Behaviour | Status |
|---|---|---|
| Chromium process dies or is killed | Pipe closes, detected in 5 ms. Recording ends as `stopped`. Everything already written stays valid | **Tested** |
| Renderer crashes | `Inspector.targetCrashed` in ~100 ms. Warning record written. Browser stays up and a new tab works | **Tested** |
| Recorder is killed | Job object kills the whole browser tree. Session file is readable; at most the record being written is lost | **Tested** (0 torn lines) |
| Recorder is killed: leftover profile | Profile with real cookies and storage stays on disk | **Gap.** Fix: stale-profile cleanup at startup |
| Recording interrupted mid-request | Open exchanges are finalised by the sweep at stop. After a kill they are simply absent; the file ends at the last complete record | Sweep **tested**; recovery of an interrupted session on next start is **not built** |
| Browser hangs without crashing | Call timeout only | **Not tested** |
| Request cannot be correlated with an action | It is classified `page_load`, `background` or `uncorrelated` and still gets a fixture, so replay works. It produces no wait and no assertion | Classification **tested**; UI for manual reassignment is design only |
| Request correlated with the wrong action | Test still passes (the wait is satisfied) but the step is mislabelled | **Observed** once. Mitigation: confidence score and manual reassignment, as designed |
| Response body unavailable | Exchange recorded with `body_state` and a note. It gets no fixture, so a replay that needs it fails loudly as an unmatched request | **Tested** in original mode |
| Fixture generation fails | Generator returns an error with the reason and writes nothing: no API exchange with a body, no navigation or actions, or a step without a usable locator | **Tested** for the first case |
| Unmatched request during replay | Aborted, listed, and the test fails on `expect(unmatched).toEqual([])`. It never reaches a backend | Mechanism **tested** by the 0-backend-hits check |
| Generated test does not pass | Verification reports the failing step and error; the test is not delivered as working | Demonstrated by the negative control |

---

## Design changes proposed for `DESIGN.md`

| # | Change | Reason |
|---|---|---|
| 1 | Body capture uses Fetch-domain interception at the response stage, not `Network.getResponseBody` after `loadingFinished` | Original gets 66% of bodies and misses the login-then-redirect case |
| 2 | Exchanges are finalised by `loadingFinished`, 400 ms of silence after a response, main-frame navigation, or session stop | Chrome does not report completion for unread bodies or abandoned documents |
| 3 | Body copies run concurrently with a ~2 s timeout; `text/event-stream` and downloads are not intercepted | One 20 s stall observed |
| 4 | The recorder joins a kill-on-close job object at startup | Race-free cleanup, validated |
| 5 | Drop the TCP-port fallback (D3) | Pipe works on Windows |
| 6 | Re-scrub the session at stop, and on next start for interrupted sessions | Closes gap G2 |
| 7 | Delete the browser profile at stop and stale profiles at startup | Chromium stores tokens in plaintext |
| 8 | Reword A13 to absolute numbers: at most +10 ms per page load and +2 ms per API call | Relative figures are meaningless on localhost |
| 9 | Reword A3: "backend unreachable and no request leaves the machine" | The frontend must be served |
| 10 | Background detection must not need four samples; use the initiator and timer origin as well | Short recordings mislabel polling |

Roadmap effect: changes 1–3 add roughly half a day to day 1. The OpenAPI stretch goal should be considered cut. Nothing else in the seven-day plan moves.
