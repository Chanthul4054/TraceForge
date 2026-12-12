# TraceForge

**Record a browser flow. Replay it with the backend off.**

[![GitHub stars](https://img.shields.io/github/stars/Chanthul4054/TraceForge)](https://github.com/Chanthul4054/TraceForge/stargazers) [![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue)](LICENSE) [![Build: from source](https://img.shields.io/badge/build-from%20source-lightgrey)](#quick-start) [![Workspace version: 0.1.0](https://img.shields.io/badge/version-0.1.0-blue)](Cargo.toml)

TraceForge turns a Chrome session into a Playwright test, the API fixtures it needs, and a report showing what replayed. **Windows 11 · Google Chrome · pre-beta · builds from source.**

## See what a replay verifies

The bundled demo signs in to a sample app, adds **Gamma**, and reads the list again. TraceForge replays the same flow with the API server stopped and the frontend served on a different port.

| Evidence | What the bundled test checks |
| --- | --- |
| Replay report verdict | `passed`, with `replay_verified: true` |
| Browser actions | 7 executed and verified; none missing or failed |
| Required API responses | All 6 served once from fixtures; no missing fixtures or unexpected requests |
| Separate network check | 0 connections to the old backend's port and 0 API calls to the frontend server |

This is an illustrative summary of the [demo's assertions](crates/tf-cli/tests/replay.rs), not a new run or a guarantee of zero network traffic. The frontend still serves app files, and Chrome can make connections outside page routing. [Run the demo](#quick-start), view the [Windows CI workflow](.github/workflows/windows-demo.yml), or read the [known limits](CLI.md#known-limitations).

## Why?

Recording the clicks is the easy part. To reproduce the bug tomorrow, you also need the data the page saw today, including the second response from an endpoint whose first response was different. TraceForge captures both sides of that interaction so you can serve the same frontend and replay the flow after shutting down the API.

## Quick start

From the repository root in PowerShell, with Chrome, stable Rust (MSVC), Node.js 24 and npm installed, run the bundled demo:

```powershell
npm ci --prefix spikes/replay
cargo test --locked -p tf-cli --test replay reference_flow_replays_offline_and_is_verified -- --exact --nocapture
```

The demo signs in, adds **Gamma**, and reads the list again. It stops the backend, serves the frontend on another port, and checks that the old backend received zero connections. Look for these lines in the output:

```text
PASSED: the generated test replayed the recording and every check held.
test reference_flow_replays_offline_and_is_verified ... ok
```

## Try it on your app

With your app running on port 3000, record a short flow and close Chrome to finish. Paste the path printed beside `session directory` at the prompt. For replay, serve the same frontend build on port 4173 with its API stopped. These commands reuse the Playwright install from the quick start.

```powershell
cargo install --locked --path crates/tf-cli
traceforge record http://localhost:3000
$session = Read-Host 'Session directory'
traceforge generate "$session"
traceforge verify "$session/playwright" --base http://localhost:4173 --playwright ./spikes/replay/node_modules
```

Open `flow.spec.ts` to edit the test. Open `traceforge-replay.json` to see which steps ran, which fixtures were served, and which calls the page made that the recording couldn't answer.

## Features

- **Reproduce changing data.** Repeated matching requests get their recorded answers in request-start order. A call with no matching fixture fails and appears in the report.
- **Catch a click on the wrong element.** Each generated action checks the located element against recorded DOM evidence before acting on it.
- **See exactly where coverage ends.** An unresolved action becomes a failing step with a reason. A missing response body is listed with its request.
- **Keep the test in your repo.** The generated TypeScript project runs with Playwright. Add your own assertions for what the application should do.
- **Share less sensitive data.** Capture masks credentials and scrubs earlier records when it learns a secret later. Redaction is best effort. Review fixtures before sharing.

## Comparison

| Starting point | What you get | When to reach for it |
| --- | --- | --- |
| TraceForge | Recorded actions, API fixtures, and a report comparing replay with the session | You have a reproducible browser flow and want to run it again with the API down. |
| Playwright codegen | Test code for browser actions and assertions you select | You want a starting script and plan to choose the assertions and network setup yourself. |
| Playwright HAR replay | Recorded HTTP responses you can serve from an archive | You already have the test steps and want recorded traffic for those tests. |

See Playwright’s guides to [generating tests](https://playwright.dev/docs/codegen) and [mocking APIs with HAR files](https://playwright.dev/docs/mock#mocking-with-har-files).

## How it works

```text
Chrome actions + fetch/XHR
          │ record via Chrome DevTools Protocol
          ▼
   Redacted session
          │ generate
          ▼
   flow.spec.ts + flow.fixtures.json
          │ verify against your running frontend
          ▼
   traceforge-replay.json
```

During replay, the frontend server still supplies the app files. The generated route helper answers intercepted API requests from fixtures or fails them. A pass means the recorded interactions and required traffic matched, not that the application is correct or the machine had no network traffic. Current coverage is single-page Chrome flows. WebSockets, uploads and actions inside frames are unsupported. Chrome can make its own connections outside page routing, and one tested Chrome build let a page request through during teardown. [CLI reference and known limitations](CLI.md#known-limitations)

## Roadmap

- [x] Record Chrome actions and API exchanges into redacted sessions.
- [x] Generate a Playwright project and verify it against a static frontend.
- [ ] Validate five reference flows, including repeated runs of the todo-app flow.
- [ ] Detect a stuck page while Chrome itself is still responding.
- [ ] Package a Windows binary.

[Reference-flow plan](docs/proposals/reference-flows.md) · [Page-liveness proposal](docs/proposals/page-liveness-detection.md)

## Contributing

A small recording that exposes a replay mismatch makes a good first contribution. Include the Chrome version, the action you took, and the redacted report entry. A minimal local page is ideal.

For a first code change, try adding a fixture-matching case to the [generator tests](crates/tf-codegen/tests/generate.rs). Run them with `cargo test -p tf-codegen --test generate` after the quick-start install. [Good first issues](https://github.com/Chanthul4054/TraceForge/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) · [Open an issue](https://github.com/Chanthul4054/TraceForge/issues/new)

## Star history

[![TraceForge GitHub star history](https://api.star-history.com/svg?repos=Chanthul4054/TraceForge&type=Date)](https://www.star-history.com/#Chanthul4054/TraceForge&Date)

If this saved you a staging setup, a star helps other developers find it.
