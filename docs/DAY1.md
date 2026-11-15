# TraceForge — Day 1 Completion Report

Date: 2026-11-15. Machine: Windows 11 Pro, Chrome 157.0.8103.52, Rust 1.99.1.

Day 1 delivers a working `traceforge record` command: it launches an isolated Chrome, records actions and API traffic, redacts before writing, and publishes a finalised session file. Nothing generates tests yet; that is Day 3–4.

Every result below has a command in the evidence ledger (`DESIGN.md` §10.2). Day 2 has not been started.

## Commits

| Commit | Content |
|---|---|
| `e588010` | Baseline: DESIGN.md revision 2, SPIKES.md, spike code, increments 1–3 |
| `767b40e` | Increment 4: async CDP client |
| `1d210b8` | Increment 5: network capture, body copying, attribution |
| `b8bfc16` | Increment 5 fixes (see "Mistakes and corrections") |
| `45fe170` | Increment 6: `record` command, session writer, budget and soak tests |
| final Day 1 commit | 30 s body-copy limit, streaming / download / WebSocket handling, replay blockers, R1–R10, soak fixes, redaction hex/UUID rule and measured leak rate, this report |

## What each increment delivered

### Increment 4 — async CDP client (`tf-capture/src/cdp.rs`)

- Pipe only. One reader thread, one writer thread, async callers.
- Every call has a timeout. A call that times out, is cancelled, or loses its browser leaves no state behind.
- Tests: 7 passed against real Chrome.

Security review: no network listener exists. Replies are matched by id, and a late reply to an abandoned call is dropped. The event queue is unbounded; a hostile page could grow it.

### Increment 5 — network capture and attribution (`network.rs`, `capture.rs`, `recorder.js`, `tf-analyze`)

- Fetch-domain interception. One task per body: 30 s limit, cancellable, always continues the request.
- Exchanges are closed exactly once and record how.
- Streaming responses, downloads and WebSockets are passed through untouched and marked (see "Timeout and streaming decisions").
- A heartbeat ends the capture when the browser is alive but frozen.
- Attribution keeps uncertainty explicit: `action`, `ambiguous` (with candidates), `background`, `page_load`, `unattributed`.
- Tests: 14 unit tests for the rules, 8 unit tests for the network state machine, 17 integration tests against Chrome.

Security review: the capture layer emits **unredacted** events in memory only; it has no code that writes to disk. Messages from the injected script are untrusted: size-capped, schema-checked, and a field marked secret has its value dropped in three places.

### Increment 6 — `traceforge record` (`tf-cli`)

- The writer's only input type is `Redacted`, which only the redactor can construct.
- Records go to `session.partial.ndjson` while recording. `session.ndjson` appears only after finalisation, which applies attribution and re-seals every record with all secrets learned in the session.
- A directory with only the partial file is **quarantined**: `load_session` refuses it.
- Startup deletes browser profiles left by a dead recorder and lists quarantined sessions.
- `record` prints every replay blocker, a WebSocket notice, and a best-effort redaction statement.
- Tests: 3 unit, 5 end-to-end (one through the real binary).

Security review: the session becomes a portable artifact only by the atomic rename at the end of finalisation, after the second redaction pass. The quarantined partial file still sits on disk with layer-1 and layer-2 redaction only; nothing deletes it yet.

## Timeout and streaming decisions (approved 2026-11-15)

| Decision | Behaviour | Evidence |
|---|---|---|
| Body-copy limit raised from 2 s to 30 s | One independent task per body. After 30 s the fixture is marked `unavailable(timeout)` and the recorder moves on | R2, R3, R4 |
| A slow body never blocks other traffic | Unrelated request during a 3.5 s body: 5.7 ms. 20 requests beside a stalled one: 36 ms in total | R2, R10 |
| Navigation is not held up by a copy | Navigation during a copy took 93 ms; the copy was cancelled and nothing was left waiting | R9 |
| Streaming types are never intercepted for their body | `text/event-stream`, `application/x-ndjson`, `application/stream+json`, `application/jsonl`, `multipart/x-mixed-replace` are continued at once and recorded as `skipped_streaming` | R5 (worst delay 6 ms), R6 (8 ms) |
| Large downloads are not buffered | `Content-Disposition: attachment` → `skipped_download`; a declared length over 2 MB → `too_large`. 100 MB download: first bytes after 14 ms, recorder memory grew 0.0 MB | R8 |
| WebSockets are not recorded and say so | Connection works in the page; the session carries a `web_socket_not_recorded` warning and `record` prints it | R7 |
| No silent fixture gaps (A28) | Every API response the page received without a recorded body is listed by `replay_blockers` with its reason and printed by `record`. Generation (Day 4) must refuse or flag | `tf-analyze` unit tests; R3, R4 |

**Known limit, asserted by R2 and R3.** Once Chrome is asked for a paused response's body, it delivers the response to the page only when the whole body has arrived. So a copied response reaches the page in one piece (R2: body complete at 3500 ms, page received it at 3513 ms), and a stream sent with a content type not on the list above is held from the page for as long as it runs. After the 30 s limit the recorder stops waiting, but the page is still not released until the body ends. Removing this needs `Network.streamResourceContent` (experimental, needs its own spike).

## Soak (A14)

Conditions: release build, one browser, 40 API calls and one new random secret per second for 30 minutes, memory sampled every 30 s.

| Run | Bodies recorded | Recorder memory while recording | Peak (finalisation) | Finalisation | Result |
|---|---|---|---|---|---|
| 1 (before fixes) | 72,037 of 72,040 | about 12 MB | 66.6 MB | 399.9 s | **Failed**: 3 bodies lost; redaction used about 70% of a core late in the run |
| 2 (after fixes) | 72,040 of 72,040 | 9.0 MB at start, 12.4 MB at end | 67.1 MB | 13.5 s | Passed |
| 3 (final code, machine busy with a game) | 72,040 of 72,040 | 12.0 MB mid-run, 12.9 MB at end | 68.2 MB | 11.5 s | Passed |

What run 1 found, and the fixes:

1. **Lost bodies.** A body copy can finish before Chrome announces the request it belongs to (the two messages come from different Chrome processes). The result was dropped as belonging to nothing. Now it is kept and claimed when the request appears; unclaimed results are discarded after 60 s. Unit test: `body_that_arrives_before_its_request_is_announced_is_kept`.
2. **Redaction cost grew with the number of secrets.** Every known secret was searched for separately in every record. Now one multi-pattern matcher (aho-corasick) covers them, rebuilt in batches of 64 new values; inside JSON the hunt runs once per body, not once per string. Tests: 3,000 known secrets, 5,000 new tokens in one body, nested secrets.

Memory is not perfectly flat: the last third averaged 12.1 MB against 11.4 MB for the middle third in run 2, and 12.8 MB against 12.0 MB in run 3. The soak adds a new secret every second and the recorder must remember each one (1,801 by the end), so this growth is expected and far inside the 250 MB limit. A session with no new secrets was not measured separately.

## Performance budgets (A13)

| When | Machine state | Page load added (budget 10 ms) | Per API call added (budget 2 ms) | Result |
|---|---|---|---|---|
| Increment 6, 3 runs | Idle | +8.4 / +8.7 / +7.8 ms | +0.34 / +0.33 / +0.31 ms | Passed |
| After the 30 s limit, streaming handling and soak fixes, 1 run | Idle (baseline 10.2 ms) | +8.8 ms | +0.39 ms | Passed |
| Final code, 4 runs | **Busy**: a game was running, CPU load 28–45%, baseline 15 ms | +11.8 / +15.7 / +14.2 / +14.1 ms | +0.68 / +0.83 / +0.71 / +0.65 ms | **Failed** (page load) |
| Final code (`71f1e57`), 8 runs | Idle (CPU 0–6%, baseline 9.7–9.8 ms) | +10.4 / +8.6 / +9.2 / +9.9 / +8.8 / +9.2 / +9.2 / +8.8 ms (median +9.2) | +0.38 to +0.53 ms | **7 passed, 1 failed** (the first run) |

The per-call budget holds in every run. The page-load budget holds on an idle machine in 7 of 8 runs with a median margin of 0.8 ms, and fails under load. That is a marginal pass, not a robust one: the figure has also drifted up from +7.8–8.7 ms at increment 6, and I have not isolated why (the rev 3 changes add WebSocket and download events; it may also be run-to-run noise).

## Your additional requirements

| Requirement | Status | Evidence |
|---|---|---|
| Keep the redaction gaps documented and tested | Done | Five `gap_*` tests pass. The hex-copy gap is closed; the measured digit-free token gap is kept as a documented limitation |
| Do not claim complete secret protection | Done | The CLI prints a best-effort statement on every run; gaps listed below |
| Session redacted before it becomes a portable artifact | Done | Finalisation test; A25 integration test |
| Preserve ambiguous attribution | Done | Unit, capture and end-to-end tests assert `ambiguous` survives into the session file |
| Body-copy failures must not deadlock recording | Done | R3, R4, R9, R10: no call left waiting, other traffic unaffected |
| Body copy asynchronous, bounded at 30 s, fixture marked unavailable | Done | R2–R4, R10 |
| Never generate a hermetic test that silently omits a fixture | Reporting done; generator check is Day 4 | A28 |
| Streaming, WebSocket and large-download handling | Done | R5–R8 |
| Regression tests for the 66% failure | Done | Three tests; 150 of 150 responses the page received had a body or a deliberate skip |
| Evidence ledger with commands and results | Done | `DESIGN.md` §10.2 |

## Acceptance criteria: evidence status

| # | Criterion | Status | Evidence or what is missing |
|---|---|---|---|
| A1 | Capture completeness | **Partial** | Test app only. Not compared against a DevTools HAR; no reference apps |
| A2 | Body capture ≥ 98% | **Partial** | 150/150 on the test app; 72,040/72,040 in the soak. Reference apps outstanding |
| A3–A8 | Replay, locators, attribution accuracy on labelled flows, templating | Outstanding | Days 3–4 |
| A9 | Zero seeded secrets on disk | **Evidenced** for the session file | 0 hits while recording and after. Generated tests and bundles do not exist yet |
| A10–A12 | Code safety, no sleeps, unsupported-feature flags | Outstanding | Cross-origin-frame warning has no production test |
| A13 | +10 ms page load, +2 ms per API call | **OPEN. Per call: within budget in every run. Page load: marginal — 7 of 8 idle runs pass (median +9.2 ms, outlier +10.4 ms); fails on a busy machine. Not a clean pass; final verification on Day 7** | See "Performance budgets" |
| A14 | 30-minute soak | **Evidenced** (2 passing runs after 1 failed run), with one reading to note: memory grows slowly with the number of secrets remembered | See "Soak" |
| A15–A17 | Analysis speed, UI, local API security | Outstanding | Later days |
| A18 | Crash safety | **Partial** | Killed recorder leaves a readable, quarantined partial file. "Loses under 100 ms of events" not measured |
| A19, A20 | Time to first test, offline | Outstanding | |
| A21 | Hung browser | **Evidenced** | Capture ended 10.0 s after the freeze, valid session, browser killed |
| A22 | Slow and stalled bodies (R1–R10) | **Evidenced**, with the known limit above | 10 of 10 passed |
| A23 | Streaming responses | **Evidenced** | SSE: 5 events, worst delay 6 ms, never copied |
| A24 | Crash-recovery profile cleanup | **Evidenced** | Through the binary |
| A25 | Final scrub | **Evidenced** | Secret on disk before finalisation, absent after |
| A26 | Rapid successive clicks | **Evidenced** | 100 requests, 0 confidently wrong |
| A27 | Unknown secrets | **Partly met** | Random hex and UUIDs: 0 of 12,000 leaked. Digit-free random tokens leak at a measured rate |
| A28 | No silent fixture gaps | **Partial** | Reporting evidenced; the generator that must honour it does not exist yet |

## Redaction limitations (do not read this tool as complete secret protection)

| Gap (each has a passing `gap_*` test) | Example |
|---|---|
| Low-entropy secret that nothing ever labels | A passphrase typed into a comment field |
| The same, between first sighting and finalisation | On disk in the partial file until the final pass; stays if the recorder dies |
| Short secret echoed elsewhere | A 4-digit PIN repeated in a message |
| Unlabelled token shorter than 20 characters | A 12-character code |
| **Measured:** unlabelled random token with no digit | 2.68% of 20-character, 1.40% of 24-character, 0.36% of 32-character base62 tokens are not redacted |

Also true: rules are keyed on English field names; the Chromium profile holds plaintext tokens until it is deleted; the recorder's memory and the Windows page file are not covered.

## Findings still open

1. **Page-load budget margin is thin** and fails under machine load. Fetch interception accounts for all of it. The only known way to reduce it is `Network.streamResourceContent`.
2. **The page waits for a copied body to complete** (known limit above). Same remedy.
3. **Attribution is conservative.** Follow-up requests of an awaited chain are `ambiguous` whenever another action happened in the previous 10 s, so generated tests will wait on fewer requests than a human would expect. Day 3 should look at CDP initiator stacks.

## Mistakes and corrections

- **Commit `1d210b8` was made with an intermittently failing test.** Fixed in `b8bfc16`; commits are now gated on a passing suite.
- **The first budget measurement ran two browsers at once.** Re-run one browser at a time; both figures reported.
- **The first 30-minute soak failed** (3 lost bodies, 400 s finalisation). Both causes were real defects, found only by the soak, fixed and covered by tests.
- **My first redaction fix rebuilt the matcher after every new secret**, which made the unit suite run for over 400 s. Replaced by batched rebuilds before anything was committed.

## Outstanding issues

1. A13 page load has under 1 ms of margin on an idle machine and fails under load. Needs either a cheaper interception path or a decision on the budget's conditions.
2. Quarantined partial files are never deleted or re-sanitised. Day 2 (`tf-store`) owns this.
3. Unbounded queues between the browser and the writer; no backpressure.
4. `std::process::Command` inherits all inheritable handles. Worked around with a process-exit check; an explicit handle list is the proper fix.
5. A 30-minute session file is 229 MB; finalisation reads it twice (13.5 s). Acceptable now, not tuned.
6. Locators are captured but not validated; no assertions are recorded. Day 2–4.
7. Only the spike test app has been used. No reference applications yet.
8. WebSocket traffic is flagged, not recorded; a flow that depends on it cannot be replayed.

## Reproduce

```bash
cargo test --workspace
```

```bash
cargo test -p tf-capture --test capture -- r0 r1 --nocapture
```

```bash
cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture
```

```bash
cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture
```

```bash
cargo run -p tf-cli -- record http://localhost:3000
```
