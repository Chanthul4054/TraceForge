# TraceForge — Day 4 Completion Report

Date: 2026-11-16. Scope: verified offline replay.

**A generated Playwright test now replays a real recording with the backend gone, and TraceForge says `passed` only from evidence.** The real recording of the test app (sign in, load, add an item, load again) was generated, the backend was stopped, and the replay ran in a real browser: 7 of 7 steps, 6 of 6 recorded calls answered from fixtures, 0 requests on either backend counter.

Full suite: 186 passed, 0 failed, 7 ignored. A13 stays OPEN and untouched. Day 5 not started.

**Read this first:** "offline" here means the application's API is gone. The application's own files (HTML, scripts) are not recorded, so replay still needs something to serve them. The tests use a file server with no API.

## Commits

| Commit | Content |
|---|---|
| `242057a` | Clock values classified from evidence; structural request matching; ambiguity and extra calls refused; bounded waits; target checks |
| `e02b822` | Test driver fix |
| `89336ec` | `tf-verify` and `traceforge verify` |
| `27b6625` | Offline replay of a real recording, verified; tampered-fixture cases |
| `e4dbb1a` | Changed frontends, redirects, recovered sessions, timeouts and process shutdown |
| `85bb314` | Matching cost on a large session; one clearer diagnostic |
| (this report) | DAY4.md, DESIGN.md rev 7, ledger |

## Investigation: the cache-busting timestamp

- **Reproduced first.** Day 3's project from a real recording, replayed against a file server: the test hung for 30 s at step 4 and ended with "Test timeout of 30000ms exceeded". Day 3 predicted a loud failure; it was a silent hang, because `tf.served(id)` had no time limit.
- **Root cause.** `spikes/app/public/app.js:14` builds `/api/items?cause=${cause}&_=${Date.now()}`. The server never reads `_`. In the recording the value was 1 ms earlier than the request's own start time. It is the clock.
- **Why the old matcher failed.** It turned the whole URL into one exact pattern.
- **Is it meaningful?** No: the server ignores it, and it differs on every call. `cause` beside it is meaningful and stays exact.
- **Repeated calls.** Two calls that differ only in the clock value are the same call recorded twice; they are answered in recorded order.

## Architecture and flow

```
traceforge generate <session-dir>          unchanged entry point
  tf_analyze::volatile                     NEW  which request parts are the clock, with the evidence
  tf_codegen::generate                     fixtures carry `volatile` and `required`; one line per step
traceforge verify <project-dir>            NEW
  tf_verify::verify
    refuse                                 no project, recovered without permission, wrong Playwright version,
                                           nothing serving the application
    run Playwright                         node <modules>/@playwright/test/cli.js test --reporter=json
                                           hard time limit; on expiry the whole process tree is killed
    read the helper's log                  every step, request, document and problem, written as it happens
    judge (pure)                           generation report + log + Playwright's verdict -> status
    write traceforge-replay.json           separate from traceforge-report.json
```

New crate `tf-verify` (DESIGN.md named it). `judge` does no I/O and is unit-tested. Playwright is never downloaded: it must be installed in the project or passed with `--playwright`.

The log is written line by line while the test runs, so it survives a timeout or a killed process.

## URL templating and volatile fields

Built: one class, the clock. Not built: path templating (`/users/123` → `/users/{id}`), nonces, captures.

A query parameter value or a JSON body number is volatile only if all of these hold:

1. It is 13 digits (milliseconds) or 10 digits (seconds).
2. It lies between 5 s before and 1 s after its own request's recorded start.
3. No earlier response contained it. If one did, it is data the page echoes, and replay reproduces it exactly.
4. For query parameters: the name occurs once in the URL.

The fixture keeps the recorded request whole and adds, per volatile part, the place, the name, the recorded value and the reason. The report lists them under `volatile_fields`.

At replay a volatile part must be present and clock-shaped. Its value is not compared.

**Captures were not needed.** The `add` flow gets an id from `POST /api/items` and uses it in `GET /api/items/{id}`. Replay serves the recorded response, so the page asks for the recorded id.

## Fixture matching

A call is the recorded one when all of these agree:

| Part | Rule |
|---|---|
| Method | Equal |
| Path | Equal; a redaction placeholder matches one path segment |
| Query | Same parameter names, any order; each value equal; a placeholder matches one value; a volatile value must be clock-shaped |
| Content type | Equal when the recorded call had a body |
| Body | JSON compared by structure; a placeholder matches any value; volatile fields as above. Other bodies as text |

- **Missing or extra query parameters:** no match.
- **Same call recorded N times:** answered N times, in recorded order.
- **Made more often than recorded:** refused and reported. *Changed from Day 3*, which repeated the last answer. Only background polling still repeats.
- **Two different recorded calls both fit** (they differ only where the recording was redacted): neither is served; reported as `ambiguous`.
- **No recorded answer:** failed, with the nearest recorded calls and the first difference for each.
- **Never passed on:** every fetch/XHR call is answered or refused. WebSockets are closed and reported. Non-GET requests that are not fetch/XHR (form posts) are refused and reported; generation now marks such a recording incomplete.
- **Headers** other than content type are stored, not matched.

`tf.served(id)` now waits at most 10 s (`TF_STEP_TIMEOUT_MS`). On expiry it says either "the page never made it" or "the page made the call but it did not match", with the difference.

**Redirects:** not replayed. Playwright does not let a route handler see the second request of a redirect, so fulfilling a 302 would send the follow-up to a real server. The reference flows do not need it. A redirect answered to an API call makes generation `incomplete` and is refused on replay.

## Offline verification and how isolation was proven

Setup in every integration test:

1. Record against the real test app (`server.js`, port A) with the real recorder.
2. Stop that server.
3. Start a listener on port A that counts every TCP connection (the trap).
4. Start `server.js --static` on port B: it serves the files and answers every `/api/` call with 503, counting them.
5. Run `traceforge verify --base http://localhost:B`.

Results for the reference flow:

| Evidence | Result |
|---|---|
| Backend calls during the recording | 9 or more |
| Connections to the backend's old port during replay | 0 |
| `/api/` calls received by the file server | 0 |
| Same two counters after seven failing replays with tampered fixtures | 0 and 0 |
| Application files fetched from the file server | `GET /`, `GET /app.js` |

Evidence that the fixtures were what the page used, independent of the replay's own log: a copy of the generated test with four added text checks passed. The page showed `2 items: Alpha, Beta` after the first load and `3 items: Alpha, Beta, Gamma` after the second (same endpoint, answers in recorded order). The file server would have answered 503. The page's cookie was `theme={{secret:5}}`: the redacted fixture value, which no backend sends.

What is blocked: every fetch/XHR call without a recorded answer, every request to another origin, WebSockets, service workers.
What is allowed out: GET requests for documents, scripts and other non-fetch resources on the base URL. They are listed in the report.

## Locator verification at replay

Each step resolves its locator to one element handle, compares that element with the DOM evidence recorded for the action (tag, eight attributes, text, position), and acts on the same handle. Nothing is looked up twice. No other locator is tried.

One recording, replayed against changed pages:

| Change since recording | Status | Reported as |
|---|---|---|
| None | passed | |
| A second matching element added | failed | `locator_ambiguous`: now matches 2 elements |
| Target replaced by another element with the same name | failed | `locator_mismatch`: attribute id and position differ |
| **CSS declaration edited in an existing rule, revealing a hidden duplicate** (Day 2 gap 1) | failed | `locator_ambiguous` |
| **Shadow root with a second match attached after recording** (Day 2 gap 2) | failed | `locator_ambiguous` |
| Shadow root attached after the target was proven, during the click | passed | The proven element was clicked |
| Target removed | failed | `locator_missing` |
| Target's text changed | failed | `locator_mismatch`: text differs |
| Page navigates away before the first action | failed | `locator_missing`; the other document is on record |
| Page changes continuously, not the target | passed | |
| Target itself replaced every 15 ms | failed, 4 of 4 | `locator_detached` |

The recorder's rules were not changed. The two Day 2 gaps remain in the recorder (its gap tests still pass); replay catches both cases.

## Assertions and what a pass means

The four kinds are reported separately in `checks`:

| Kind | What is checked |
|---|---|
| Interaction replay | Every recorded action executed, in order |
| Network fixture verification | Every required recorded call was made by the page, matched, and answered once |
| Recorded-state verification | Each target is the recorded element; the documents loaded are the recorded ones, in order |
| Application assertions | **None.** The recording holds no DOM snapshots and no assertions chosen by a person |

A pass means the recorded interaction and traffic were reproduced. It does not mean the application is correct.

Not added, on purpose: a value check after `fill` (a page may clear the field itself), response-body checks in the page (the body comes from the fixture).

## Noise classification

Only what replay needed: a call attributed `background` (polling, from Day 1's analysis) is not required. Replay may make it any number of times or not at all.

Limit: polling is recognised from three samples. A recording shorter than that holds the poll as an ordinary required call, and a replay with different timing can fail on it.

## Status and report

| Status | Meaning | Exit |
|---|---|---|
| `passed` | Ran to the end; every check held; nothing was uncheckable | 0 |
| `failed` | Something checked was wrong | 1 |
| `incomplete` | Nothing checked was wrong; something could not be checked | 3 |
| `blocked` | Could not start | 1 |
| `not_run` | Generated, not replayed (printed by `generate`; no replay report exists) | |

`judge` is tested with 16 single changes to a passing replay; each removes `passed` and leaves a stated reason.

`traceforge-replay.json` holds: session, trust, generator and Playwright versions, status, `replay_verified`, executed / verified / failed / missing actions, expected and matched requests, served and missing fixtures, unexpected requests, external requests, locator failures, timeouts, documents, warnings, failures, gaps, evidence, the four checks, timings.

`replay_verified: true` is written only there and only for `passed`. The spec file still says `replayVerified: false`; it is never edited. Regenerating deletes the replay report.

## Security and recovered sessions

- Seeded-secret scan (raw, URL-encoded, base64) of the generated project, the replay report and the printed output after real replays: 0 hits. The recording used includes the login response and the echo response, which carry five of the six seeds.
- A value supplied through `TF_SECRET_STEP_n` is removed from the replay report. Playwright's failure artefacts (page snapshots show field values) are written to a temporary directory and deleted. Checked on a passing and a failing replay.
- Diagnostics show parameter names; values the replayed page made up are elided, except in a named difference against an unredacted recorded value.
- A recovered session: `verify` refuses without `--allow-recovered`. With it, the result is at most `incomplete`. Tested with a replay in which nothing else was wrong.
- No redaction rule was changed. Nothing is sent to any external service.

## Performance

Idle machine (CPU 2%), debug build of the CLI.

| Measure | Result |
|---|---|
| Generation, real session, through the binary | 18 ms |
| Generation, 500 actions and 5,000 exchanges (release) | 19 ms |
| Replay startup (process start to first helper line), 5 runs | 907 to 1,055 ms |
| Replay execution (7 steps, 6 calls), 5 runs | 244 to 290 ms |
| `verify` total, 5 runs | 1,339 to 1,491 ms |
| Matching 1,000 calls against 5,000 fixtures (Node, no browser) | 327 ms, 0.33 ms per call |
| Step wait that can never be met, limit 1.2 s | Reported in under 25 s including browser start |
| Stuck replay with a 6 s limit | Stopped after 6.4 s; 10 processes started, 0 left |

Not measured: memory of the replay, and a large session in a real browser.

Day 1 and Day 2 measurements were not rerun or changed. A13: still 7 of 8 idle runs, ten consecutive not run.

## Tests

`cargo test --workspace`: **186 passed, 0 failed, 7 ignored.** Replay suite alone, 4 consecutive runs: 6 of 6 each (28 consecutive passing replays of the unchanged reference project).

| # | Required test | Where |
|---|---|---|
| 1, 2 | Simple and multi-action replay | `reference_flow_replays_offline_and_is_verified`; panel `unchanged` |
| 3, 4 | Backend stopped; zero requests reach it | same; trap and file-server counters |
| 5 | Cache-buster changes | same; and `no-volatile` shows the old failure, bounded |
| 6 | Meaningful parameter | `meaningful-param`; `t16` |
| 7 | Identical endpoint calls | page text after each load; `one-list-fewer`; `t08`, `t16` |
| 8 | Missing recorded response | `missing-response`; `unrecorded_responses_and_redirects_never_pass` |
| 9 | Unexpected request | panel `unrecorded-call` |
| 10 | Ambiguous match | `ambiguous`; `t16` |
| 11 | Body mismatch | `body-mismatch`; `t16` |
| 12 | Navigation and redirect | panel `unchanged` (two documents); redirect in the misc test |
| 13–17 | Locator and DOM changes | `page_changes_since_the_recording_are_caught_not_guessed_around` |
| 18 | Recovered session | `a_recovered_session_is_never_a_trusted_pass` |
| 19 | Secret scan of replay output | reference test |
| 20 | Timeout and shutdown | `waits_are_bounded_and_a_stuck_replay_is_stopped_with_its_processes` |

The ten matcher cases of the brief are `t16_matching_regressions` (generated helper in Node) and five of them again in a real browser.

**Existing test expectations that changed, and why:**

- `t01`, `t07`, `t08`, and one line in `tf-cli/tests/generate.rs`: the generated step is now one `tf.step(...)` line that acts and then waits, instead of `Promise.all([tf.served, action])`.
- `t08`: a third call to an endpoint recorded twice is now refused. Day 3 answered it with the last response. This is a behaviour change, made deliberately.
- `t01` fixture JSON: two new fields.

## Actual results on real recordings

| Recording | Generation | Replay |
|---|---|---|
| Sign in, load, add, load (index page) | complete | **passed**: 7/7 steps verified, 6/6 calls |
| Panel page, link to a second page, two API calls | complete | **passed**: 3/3 steps, 2 documents |
| Sign in flow that goes to page 2 (cross-origin frame) | incomplete | **incomplete**: everything executed and verified; the frame's content was never recorded |
| Misc button (redirect, 204, 3 MB body, binary) | incomplete | **failed**, with the three unrecorded answers listed as gaps |

## Known limitations

1. The application's files are not recorded. Replay needs a server for them.
2. A GET that is not fetch/XHR (an `<img>` or `EventSource` pointing at an API) goes to the base URL. It is listed, not blocked.
3. Redirects answered to API calls are not replayed.
4. Only clock values are volatile. No path templating, no nonce detection, no captures. Random ids in request bodies match only because the recorder redacts them.
5. Short recordings do not identify polling (see Noise).
6. Cookie and token values in fixtures are placeholders. A page that decodes a token client-side behaves differently.
7. A typed secret is replaced by a stand-in unless `TF_SECRET_STEP_n` is set.
8. One replay per `verify`. DESIGN.md asks for five (A3: ten).
9. Process-tree kill uses `taskkill`: Windows only, as is the MVP.
10. No application-level assertions.
11. Still open from Day 3: no live mode, no frozen clock, no TypeScript type check, 9 hostile strings instead of 200.
12. All results are from the spike test app. The three reference applications of DESIGN.md §8 are not set up.

## Outstanding release blockers

1. A13: ten consecutive idle invocations.
2. A3/A4 on the five reference flows of §8 (needs the reference applications).
3. Decision needed on limitation 1: record static files, or document "bring your own frontend build".
4. Limitation 2: block or answer non-fetch API GETs.

## Recommended for Day 5

1. Decide limitation 1 before the UI work; it changes what "hermetic" means to a user.
2. `verify --repeat N` with one log per run.
3. SQLite backend and the UI, as planned.
4. Set up one reference application and run record → generate → verify on it.

## Reproduce

```
cargo test -p tf-analyze volatile
cargo test -p tf-codegen
cargo test -p tf-verify
cargo test -p tf-cli --test replay -- --nocapture
cargo test --workspace
traceforge verify <project-dir> [--base <url>] [--playwright <node_modules>] [--timeout <s>] [--allow-recovered]
```
