# TraceForge — Proposal: The Five Reference Flows for A3 and A4

Date: 2026-11-24. Branch `development`, HEAD `7d918b6`. **Draft proposal: not frozen.** No product code, test, threshold or status was changed.

Every upstream fact below was first read from the public repository at the pinned commit (`git ls-remote`, the GitHub API and raw file reads); the file is named where it matters. **T1 has since been piloted** (section 11): its app was cloned at the pinned commit into a scratch directory outside the repository, then installed, run, seeded, reset, run live, recorded, generated and replayed once. Facts from that pilot are marked [F] with "pilot". It was then **made reproducible**: the opt-in test `reference_flow_t1` in `crates/tf-cli/tests/replay.rs`, with its harness in `crates/tf-cli/tests/reference-t1/` (section 11.1). The other apps and flows are still unrun.

Evidence labels:

- **[F] Fact:** read upstream at the pinned commit, read in this repository at `7d918b6`, or measured on this machine, with the source named.
- **[U] Unverified:** stated by upstream documentation or expected from the code, but not executed or observed here. Each one is a check for the implementation step.
- **[R] Recommendation:** what this proposal asks to be approved.
- **[D] Decision needed:** listed again in section 9.

## 1. Summary

DESIGN.md §8 defines the reference set as "three open-source apps run locally from pinned commits (a todo SPA, a RealWorld "Conduit" implementation with auth and CRUD, a dashboard with pagination and polling), five scripted flows in total, each with a hand-labelled ground truth" [F]. None of the apps or flows existed until now; the A3/A4 pass of 2026-11-23 recorded all five as missing [F].

| Flow | App | What the user does | Distinguishing final outcome |
|---|---|---|---|
| **T1** | Todo: `docker/getting-started-app` | Add an item, complete one, remove one (4 steps) | Exactly two rows: "Buy milk" **completed** (its toggle's next action is "Mark item as incomplete") and "Pay rent" **not completed** (next action "Mark item as complete"); "Walk the dog" gone. Piloted (section 11) |
| **C1** | Conduit: Vue 3 frontend + Nitro backend | Sign in, write and publish an article with a tag (10 steps) | The article page: heading "TraceForge reference article", tag "tf-ref", author-only Edit and Delete buttons. Piloted (section 12): generation incomplete, and the replay stops at the Enter that adds the tag |
| **C2** | Conduit: same | Sign in, open the seeded article, edit its title, comment, delete it (11 steps) | The global feed reached through the delete: "No articles are here... yet." |
| **D1** | Dashboard: `bull-board` 9.14.0 | Open a queue, choose Waiting, go to page 3 (3 steps) | Exactly the five oldest of 25 waiting jobs, page 3 selected |
| **D2** | Dashboard: same | Retry a failed job, confirm, open Completed, open the job once a poll shows it (6 steps) | The retried job listed under Completed with its data, which only a poll delivers |

The split is the suggested one: one todo flow, two Conduit flows, two dashboard flows. The two Cypress RealWorld App workflows stay **diagnostics** and do not count toward A3 or A4 (section 8).

Two findings shape the acceptance run more than the choice of apps:

1. **There is no channel for the visible outcome.** The generated test asserts only that replay had no problems (`expect(tf.problems).toEqual([])`, [F] the generated `flow.spec.ts`), and the replay log records requests, steps and a problem count, never the page [F] `crates/tf-codegen/assets/traceforge-routes.ts`. Observing the hand-labelled outcome without editing generated files needs a product change or a runner hook (section 6, [D4]). The T1 pilot showed a validation-only runner hook reaching the real replay page before it closed, with no product change (section 11).
2. **A3 currently fails on browser-owned traffic.** On 2026-11-23 Chrome's network service, launched by the generated `channel: 'chrome'` configuration, opened TLS connections to `2001:4860::/32` port 443 in every observed run, outside page routing [F]. Unless a decision removes it ([D6]), every flow fails A3's "no request leaves the machine" whatever its replay does.

## 2. What A3 and A4 require

From DESIGN.md §8 [F]:

| # | Criterion | How measured |
|---|---|---|
| A3 | 5/5 flows pass **10 consecutive runs** in mock mode with the backend unreachable; the backend request counter stays at 0 and no request leaves the machine | Playwright `--repeat-each=10` against a frontend-only server |
| A4 | ≥ 4 of 5 flows pass A3 with zero edits to generated files | CI |

These thresholds are used unchanged. "Mock mode" is the only mode built: generated tests replay from fixtures, `TF_MODE=live` does not exist, and the clock is not frozen [F] DESIGN.md §5.7 rev 6. The flows below are chosen so that no outcome depends on the wall clock (relative times such as "2 minutes ago" are excluded from every assertion).

A flow **passes A3** when all ten runs pass in order and, across those ten runs, the backend counter is 0, off-machine traffic is 0 and its outcome checks hold in every run (section 7). A flow **passes A4** when it passes A3 and its generated-file manifest is unchanged (section 6.1). A3 needs all five; A4 needs four of five. They are reported separately.

## 3. The three applications

### 3.1 Todo SPA: `docker/getting-started-app`

| | |
|---|---|
| Upstream | https://github.com/docker/getting-started-app [F] |
| Pinned commit | `6b025fc53bc7b9bef435d6b09bcd1da5a871c9cc`, 2026-01-28, "update app to remove vulns (#98)" [F] |
| Licence | **No LICENSE file**; GitHub reports none. `package.json` declares `"license": "MIT"` [F]. The tutorial repository it comes from, `docker/getting-started`, is Apache-2.0 [F]. **[D1]** |
| Stack | React SPA (vendored `react.production.min.js`, mounted with `ReactDOM.render`) compiled in the browser by Babel standalone (`src/static/js/app.js`, `type="text/babel"`), Express 5 API, SQLite (`sqlite3`) or MySQL when `MYSQL_HOST` is set [F] `src/static/index.html`, `package.json`, `src/persistence/index.js` |
| API | `GET /items` → array; `POST /items` → `{id: <uuid v4>, name, completed: false}` (200); `PUT /items/:id` → the item (200); `DELETE /items/:id` → 200 `OK` [F] `src/routes/*.js` |
| Frontend assets | All scripts and styles are in `src/static`; the one external reference is a Google Fonts stylesheet [F] `index.html`, `css/styles.css` |

**Local startup** [F] from `package.json` and `src/index.js` (the README only links to the Docker tutorial), and **confirmed in the pilot** [F]:

```
npm ci                                                       # pilot: 270 packages, exit 0
SQLITE_DB_LOCATION=<scratch>/todo.db node src/index.js       # pilot: "Listening on port 3000" (port fixed in src/index.js)
```

- `SQLITE_DB_LOCATION` must be set, because its default is `/etc/todos/todo.db` [F] `src/persistence/sqlite.js`.
- `sqlite3` is a native addon. On Node 24.20 / Windows its binding was present after `npm ci` [F pilot], although npm 11 warned that the package's install script "is not yet covered by allowScripts".
- The checkout confirms there is no LICENSE file [F pilot]; the licence question stays open (D1).

**Reset** [F pilot]. Stop the server; run a seed script that uses Node's built-in `node:sqlite` (no package of the app's) to delete the database file, recreate the app's own table (`CREATE TABLE IF NOT EXISTS todo_items (id varchar(36), name varchar(255), completed boolean)`) and insert the two seeded rows, storing `completed` as `0`, as the app does; start the server.

The pilot confirmed the reset restores the same state. After the live run had completed "Buy milk", deleted "Walk the dog" and added "Pay rent", a second reset gave rows identical to the first, and `GET /items` byte-identical to the first.

**Serving the frontend with the backend stopped** [F pilot]: `node spikes/static.js <checkout>/src/static 3000`.
- The API is same-origin, so any `/items` request that escaped the fixtures would reach the static server and be counted as `unexpected` [F] `spikes/static.js`. In the pilot replay it saw 9 files and 1 page, and **0 unexpected requests**.
- Babel standalone fetches `js/app.js` by XHR [F pilot live run]. **TraceForge records it as an API fixture** (fixture 1, required), not as an application file [F pilot recording], so in replay it is served from the fixture and never reaches the static server.

### 3.2 Conduit: Vue 3 frontend with the Nitro backend

| | Frontend | Backend |
|---|---|---|
| Upstream | https://github.com/mutoe/vue3-realworld-example-app [F] | https://github.com/realworld-apps/nitro-prisma-zod-realworld-example-app [F] |
| Pinned commit | `741c215ef0f674f90fcb03c5493a1b3a3a7f1b03`, 2026-07-01 (the repository has no tags) [F] | `80a168e455e78cb6f8c17f2d87af4a9ff3616b35`, 2026-11-20 [F] |
| Licence | MIT [F] | MIT [F] |
| Standing | 1,083 stars, active [F] | Listed as one of two "spec-compliant backends" in the RealWorld README at `realworld-apps/realworld@4248dbe` [F] |
| Stack | Vue 3.5, Vite 8, hash routing (`createWebHashHistory`), pnpm 10.33.0, Node ≥ 20 [F] `src/router.ts`, `package.json` | Nitro (preset `bun`), Prisma 7 with SQLite through libsql, Zod, JWT [F] `nitro.config.ts`, `prisma/schema.prisma`, `package.json` |

The API contract is the RealWorld spec at `realworld-apps/realworld@4248dbe042138a357578c15a655a38c12abba353`, `specs/api/openapi.yml` (the `gothinkster/realworld` URL now redirects there) [F]. The status codes used below come from it: `POST /users/login` 200, `GET /articles` 200, `POST /articles` 201, `GET`/`PUT /articles/{slug}` 200, `DELETE /articles/{slug}` 204, `GET /articles/{slug}/comments` 200, `POST /articles/{slug}/comments` 201, `GET /tags` 200 [F]. The Nitro handler for `POST /articles` sets 201 [F] `server/routes/api/articles/index.post.ts`.

**Frontend build** [F] `.env`, `src/config.ts`, `src/services/index.ts`: the API host is the build-time variable `VITE_API_HOST` (default `https://api.realworld.show`), and requests go to `${VITE_API_HOST}/api` with `Authorization: Token <jwt>`. No source change is needed. **[U]** Not run:

```
corepack pnpm install          # pnpm is not installed; corepack 0.35.0 is
VITE_API_HOST=http://localhost:3001 corepack pnpm build      # → dist/
```

**Backend startup** [F] README, Makefile, `prisma.config.ts`. The documented runtime is **Bun**, and Bun is not installed on this machine [F]. **[D2]** Documented sequence, not run [U]:

```
bun install && bun x prisma generate && bun x prisma db push     # make setup (make is not installed here either)
JWT_SECRET=<synthetic> bun run dev                               # API on http://localhost:3000/api
```

The proposal needs the API on port 3001 and the frontend on 3000, like the Cypress RWA layout the replay tests already use. Setting Nitro's port by environment (`PORT` or `NITRO_PORT`) is expected to work [U]. The database is `DATABASE_URL`, default `file:./dev.db` [F].

**Reset:** stop the server, delete the SQLite file, `bun x prisma db push`, start, seed through the API. **Seeding through the public API** (`POST /api/users`, then `POST /api/articles` with the returned token) works against any spec-compliant backend [R].

Slugs are `slugify(title)` plus 8 random hex characters, and a title change makes a new slug [F] `server/routes/api/articles/index.post.ts`, `[slug]/index.put.ts`. Slugs therefore differ on every reset; the ground truth names them by pattern.

**Serving the frontend with the backend stopped:** `node spikes/static.js <checkout>/dist 3000`. The API origin `http://localhost:3001` has no server; a trap listens there and counts connections, as in `crates/tf-cli/tests/replay.rs`. The page also links ionicons and Google Fonts from CDNs [F] `index.html`; replay blocks both in the browser.

**Alternatives considered** [F]:

- The official demo frontend, `realworld-apps/angular-realworld-example-app@a7a19c5`, hard-codes `https://api.realworld.show/api` in `src/app/core/interceptors/api.interceptor.ts`, so it would need a source patch to reach a local backend.
- The other spec-compliant backend, `c4ffein/realworld-django-ninja@33b88f1`, runs on SQLite with `DEBUG=True uv run python manage.py runserver 0.0.0.0:8000`, and `uv` is installed here. But it depends unconditionally on `psycopg2==2.9.6`, which is expected to need a PostgreSQL build toolchain on Windows with Python 3.12+ [U]. That repository pins the same Vue frontend, at `b14ba50`, as a submodule.

### 3.3 Dashboard: `felixmosh/bull-board`

| | |
|---|---|
| Upstream | https://github.com/felixmosh/bull-board [F] |
| Pinned commit | `b564c5b0188278b8783b76731707596a5fbe0dee` = tag `v9.14.0`, 2026-11-21 [F] |
| npm | `@bull-board/api`, `@bull-board/express`, `@bull-board/ui` 9.14.0, each published with `gitHead` `b564c5b`, 2026-11-21T18:08Z [F] registry metadata |
| Licence | MIT; 3,535 stars [F] |
| Stack | React UI over a JSON API, mounted on a host server (Express adapter) at a base path; queues in Redis through BullMQ [F] `examples/with-express/index.js` |

**Polling and pagination** [F]:

- **Polling.** The queue view's query uses react-query `refetchInterval = pollingInterval × 1000`, and the default `pollingInterval` is **5 s**. That is below the generated test's 10 s action timeout, so a step that waits on a poll can pass. Sources: `packages/ui/src/hooks/useQueues.ts`, `useSettings.ts`.
- **Pagination.** Default `jobsPerPage` is 10. Requests are `GET <base>api/queues?activeQueue=&status=&page=&jobsPerPage=`; the server computes `pageCount = ceil(total / jobsPerPage)`, except for the unpaginated "Latest" view. The page number is in the page URL (`?page=N`). Sources: `services/Api.ts`, `api/src/handlers/queues.ts`, `components/Pagination/Pagination.tsx`.
- **Job actions.** Retrying a job is `PUT <base>api/queues/:queue/:jobId/retry`. Job actions ask for confirmation in an in-page modal ("Confirm") by default (`confirmJobActions: true`). Sources: `services/Api.ts`, `api/src/routes.ts`, `hooks/useSettings.ts`, `static/locales/en-US/messages.json`.

**The backend is a small harness-owned server**, the upstream Express example without its worker [R]. The example's worker sleeps and fails at random [F] `examples/with-express/index.js`, so it is not repeatable. The harness server pins `@bull-board/api`, `@bull-board/express` 9.14.0, `express` 5 and `bullmq` 6.7.8 (latest; the peer range is `^5.56.0 || ^6.0.0`) [F] registry. It mounts the board at `/ui` and registers two queues, `reports` and `emails`. For D2's recording only, it runs one deterministic worker on `emails`: it fails a job's first attempt, and on a retry it completes after 3 s with return value `{"sent": true}`.

**Redis** must listen on 6379. The Docker CLI 29.9.3 is installed, but the engine did not answer (`docker info` exited 1), and no `redis-server` is installed [F]. **[D3]**

**Reset:** `FLUSHALL` (or a fresh Redis container), then run the seed script, which adds jobs with fixed ids.

**Serving the frontend with the backend stopped:** the page is rendered by the server from `index.ejs` with `basePath`, `title`, favicons and `uiConfig` [F] `packages/ui/src/index.ejs`, `packages/express/src/ExpressAdapter.ts`. A frontend-only server therefore needs a snapshot of that page. Capture `GET /ui` once with the backend up and save it as `index.html`; copy `node_modules/@bull-board/ui/dist/static` to `ui/static`; then serve with `node spikes/static.js <snapshot> 3000`. The static server answers every page path with `index.html` [F], so deep links under `/ui/...` work. **[D8]** The page links Google Fonts [F]; replay blocks it in the browser.

One known risk. Files and API share the `/ui` prefix. The replay helper refuses a same-origin file under a path prefix the recording used for API calls unless it was recorded as an application file [F] `traceforge-routes.ts` lines 131–137. Recorded files pass; a file loaded only during replay would be refused.

**Why not Gatus** [F] `TwiN/gatus@d3d15d0`:

- Its fastest refresh is 10 s (`Settings.vue`), equal to the 10 s action timeout.
- The endpoint page loads badge images from `/api/v1/...`, which the replay helper would refuse.
- Its `index.html` is a Go template.
- It needs Go or Docker.

## 4. Starting states and secrets

Every flow starts from a fresh reset of its backend and a fresh browser context: no cookies and no local storage, which is how Playwright starts each test. "Signed in" therefore cannot be carried into replay. Both Conduit flows sign in as their first steps.

The seeded Conduit password is **synthetic**. It lives only in the seed script and the harness environment, and is passed to the replay only as `TF_SECRET_STEP_n` for the generated password step (expected `TF_SECRET_STEP_3`, since the flows start with a click on "Sign in" [U]). It is never written to fixtures, logs or reports, and is not given here.

| Flow | Seed (applied after reset, before recording) |
|---|---|
| T1 | Two rows, inserted in this order with fixed ids: `00000000-0000-4000-8000-000000000001` "Buy milk" (not completed), `00000000-0000-4000-8000-000000000002` "Walk the dog" (not completed) |
| C1 | User `tf-author`, `tf-author@example.test`, synthetic password; no articles |
| C2 | As C1, plus one article by `tf-author`: title "Seeded article", description "Seeded for TraceForge", body "Seeded body.", tag `tf-seed`; no comments |
| D1, D2 | Queue `reports`: 25 waiting jobs added in order with ids `report-01` … `report-25`, data `{"n": <1..25>}`, no worker. Queue `emails`: job `email-01`, data `{"to": "reader@example.test"}`, attempts 1, failed once by the deterministic worker |

## 5. The flows and their ground truth

The labels come from the applications' source and the API spec, independent of any TraceForge recording. Values the first recording must confirm are marked [U]; the labels are frozen, with any amendment written down, before the acceptance run.

Exchanges are listed in the order a correct replay makes them. Application files (HTML, JS, CSS, fonts, icons) are not listed; they go to the frontend-only server. Blocked third-party requests (fonts, CDNs) are not exchanges.

### T1 — Todo: add, complete and remove items

Start: the T1 seed; open `http://localhost:3000/`.

| Step | Action |
|---|---|
| 1 | Fill the "New Item" textbox with "Pay rent" |
| 2 | Click "Add Item" |
| 3 | In the "Buy milk" row, click "Mark item as complete" |
| 4 | In the "Walk the dog" row, click "Remove Item" |

**Frozen expectations** [F pilot]. These were taken from the live run against the real backend on 2026-11-24, before any recording or replay. They are kept as `expected-t1.json` in the pilot's scratch directory, with SHA-256 `815c05e8617610425f6067ca5c3f657c431971069a825f14802a37555ce4c1a5`.

| # | Exchange (same origin) | Status, type | Response | Caused by |
|---|---|---|---|---|
| 1 | `GET /items` | 200 `application/json` | `[{"id":"…0001","name":"Buy milk","completed":false},{"id":"…0002","name":"Walk the dog","completed":false}]` | page load |
| 2 | `POST /items` `{"name":"Pay rent"}` | 200 `application/json` | `{"id":<new uuid v4>,"name":"Pay rent","completed":false}`; the id differs on every live run | step 2 |
| 3 | `PUT /items/00000000-0000-4000-8000-000000000001` `{"name":"Buy milk","completed":true}` | 200 `application/json` | `{"id":"…0001","name":"Buy milk","completed":true}` | step 3 |
| 4 | `DELETE /items/00000000-0000-4000-8000-000000000002` | 200 `text/plain` | `OK` | step 4 |

The application's own files are `GET /`, three stylesheets, four scripts, `js/app.js` fetched by XHR, and two Font Awesome fonts. Live, the page also fetched one stylesheet from `fonts.googleapis.com` and one font file from `fonts.gstatic.com`.

**Final outcome.** An item's *state* and its toggle's *next action* are different things, and both are checked:

| Row | Item | State (row class `completed`, icon) | Toggle's next action (`aria-label`) |
|---|---|---|---|
| 1 | Buy milk | completed: class `item completed container-fluid`, icon `far fa-check-square` | "Mark item as incomplete" |
| 2 | Pay rent | not completed: class `item false container-fluid` (the app writes `false` into the class), icon `far fa-square` | "Mark item as complete" |

- Exactly two rows; "Walk the dog" absent.
- The "New Item" textbox is empty, and the submit button reads "Add Item" and is **disabled**.
- No "No items yet!" message.

Every part of this outcome is built from a mutation's response [F] `app.js`: `onNewItem`, `onItemUpdate`, and removal after the DELETE resolves. Each plausible partial replay fails it:

- The POST unserved leaves "Adding..." with no "Pay rent".
- The PUT unserved leaves "Buy milk" not completed, its toggle offering "Mark item as complete".
- The DELETE unserved leaves three rows.

The pilot's checker failed the live page as it stood after step 3, on three checks [F pilot].

The two rows have identically named buttons. In the pilot recording, TraceForge verified step 3 as `getByRole('button', { name: 'Mark item as complete' }).first()` and step 4 as `getByRole('button', { name: 'Remove Item' }).nth(1)`: positional locators that hold because replay serves the recorded order [F pilot].

### C1 — Conduit: sign in and publish an article

> Piloted on 2026-11-24 (section 12). The expectations frozen from that live run supersede the tables below where they differ: the 9th exchange, the slug's letter case, and the doubled author-only controls.

Start: the C1 seed; open `http://localhost:3000/#/`.

| Step | Action |
|---|---|
| 1 | Click "Sign in" (navigation) |
| 2 | Fill "Email" with `tf-author@example.test` |
| 3 | Fill "Password" (secret) |
| 4 | Click the "Sign in" button |
| 5 | Click "New Post" (navigation, shown only when signed in) |
| 6 | Fill "Title": "TraceForge reference article" |
| 7 | Fill "Description": "Recorded by TraceForge" |
| 8 | Fill "Body": "Hello from the reference flow." |
| 9 | Fill "Tags" with "tf-ref" and press Enter (adds the tag) |
| 10 | Click "Publish Article" |

| # | Exchange (API origin `http://localhost:3001`) | Status | Caused by |
|---|---|---|---|
| 1 | `GET /api/articles?limit=10&offset=0` → empty list | 200 | page load |
| 2 | `GET /api/tags` | 200 | page load |
| 3 | `POST /api/users/login` `{"user": {"email", "password"}}` → user with token | 200 | step 4 |
| 4 | `GET /api/articles?limit=10&offset=0` (same call as 1, answered second) | 200 | step 4 (redirect to the feed) |
| 5 | `GET /api/tags` (same call as 2, answered second) | 200 | step 4 |
| 6 | `POST /api/articles` `{"article": {title, description, body, tagList: ["tf-ref"]}}` → article, slug `TraceForge-reference-article-<8 hex>` [U case of slugify] | 201 | step 10 |
| 7 | `GET /api/articles/<slug>` | 200 | step 10 (article page) |
| 8 | `GET /api/articles/<slug>/comments` → empty | 200 | step 10 |

Exchanges 1–2 and 4–5 depend on whether the feed and tags reload after sign-in [U]. The "same call answered in recorded order" rule [F] `traceforge-routes.ts` line 72 applies to them.

**Final outcome:**

- URL hash `#/article/<slug from exchange 6>`.
- A level-1 heading "TraceForge reference article", and the tag "tf-ref" listed.
- An author link "tf-author", and the author-only buttons "Edit article" and "Delete article" [F] `ArticleDetailMeta.vue`.
- No "Title" textbox.

Navigation to the article uses the slug from the POST's response [F] `EditArticle.vue`. An unserved publish leaves the editor on screen; an unserved sign-in hides "New Post", so step 5 cannot run.

### C2 — Conduit: edit an article, comment on it, delete it

Start: the C2 seed; open `http://localhost:3000/#/`.

| Step | Action |
|---|---|
| 1–4 | Sign in as in C1 |
| 5 | In the global feed, click the "Seeded article" preview |
| 6 | Click "Edit article" |
| 7 | Fill "Title": "Seeded article, edited" |
| 8 | Click "Publish Article" |
| 9 | Fill "Write comment": "Recorded comment" |
| 10 | Click "Post Comment" |
| 11 | Click "Delete article" (no confirmation dialog [F] `ArticleDetailMeta.vue`) |

| # | Exchange | Status | Caused by |
|---|---|---|---|
| 1–5 | As C1 exchanges 1–5; the feed lists "Seeded article" | 200 | load, step 4 |
| 6 | `GET /api/articles/<seed slug>` | 200 | step 5 |
| 7 | `GET /api/articles/<seed slug>/comments` → empty | 200 | step 5 |
| 8 | `GET /api/articles/<seed slug>` (editor load) | 200 | step 6 |
| 9 | `PUT /api/articles/<seed slug>` `{"article": {title: "Seeded article, edited", …}}` → new slug `Seeded-article-edited-<8 hex>` | 200 | step 8 |
| 10 | `GET /api/articles/<new slug>` | 200 | step 8 |
| 11 | `GET /api/articles/<new slug>/comments` → empty | 200 | step 8 |
| 12 | `POST /api/articles/<new slug>/comments` `{"comment": {"body": "Recorded comment"}}` | 201 | step 10 |
| 13 | `DELETE /api/articles/<new slug>` | 204 | step 11 |
| 14 | `GET /api/articles?limit=10&offset=0` → empty list (third answer of that call) | 200 | step 11 |
| 15 | `GET /api/tags` (third answer) | 200 | step 11 |

Exchange 8 may be skipped if the editor reuses the loaded article [U]. The full form sent by the PUT is confirmed at recording [U].

**Final outcome:**

- URL hash `#/`, and the feed reads "No articles are here... yet." [F] `ArticlesList.vue`.
- No heading or link "Seeded article, edited".

The app navigates to the feed only after the DELETE resolves [F] `ArticleDetailMeta.vue`. A replay without the delete stays on the article page, and so does one without the edit (step 9's comment box is on the article page). One more check: the comment "Recorded comment" must have been visible after step 10, because it is added from the POST's response [F] `ArticleDetailComments.vue`. That check needs the final-state record of section 6 to be written for that step too, or it is left to exchange 12's served count [D4].

### D1 — Dashboard: page through waiting jobs

Start: the dashboard seed; open `http://localhost:3000/ui`.

| Step | Action |
|---|---|
| 1 | Click the queue "reports" |
| 2 | Click the status "Waiting" |
| 3 | Click page "3" in the pagination |

| # | Exchange (same origin, base `/ui/`) | Status | Caused by |
|---|---|---|---|
| 1 | `GET /ui/api/queues?jobsPerPage=10` (overview) [U parameters] | 200 | page load |
| 2 | `GET /ui/api/queues?activeQueue=reports&jobsPerPage=10&page=1` (Latest view) [U parameters] | 200 | step 1 |
| 3 | `GET /ui/api/queues?activeQueue=reports&status=waiting&page=1&jobsPerPage=10` | 200 | step 2 |
| 4 | `GET /ui/api/queues?activeQueue=reports&status=waiting&page=3&jobsPerPage=10` | 200 | step 3 |
| — | Background: the current query again every 5 s, any number of times including none; other side requests the board makes (Redis statistics, workers) [U] | 200 | polling |

**Final outcome:**

- Exactly five job cards, `report-05` … `report-01`. BullMQ returns waiting jobs newest first, so page 1 holds `report-25` … `report-16` [U order].
- Page 3 is selected, and the Waiting count reads 25.

An unserved page-3 request leaves page 1's ten cards on screen.

### D2 — Dashboard: retry a failed job and see it complete through a poll

Start: the dashboard seed; open `http://localhost:3000/ui`. During recording, the deterministic `emails` worker is running.

| Step | Action |
|---|---|
| 1 | Click the queue "emails" |
| 2 | Click the status "Failed" |
| 3 | On the `email-01` card, click "Retry" |
| 4 | Click "Confirm" |
| 5 | Click the status "Completed". The list is still empty: the worker takes 3 s |
| — | The recording waits until `email-01` appears in the Completed list, delivered by the next poll |
| 6 | On the `email-01` card, open its "Data" tab |

| # | Exchange | Status | Caused by |
|---|---|---|---|
| 1 | Overview, as D1 exchange 1 | 200 | page load |
| 2 | `GET /ui/api/queues?activeQueue=emails&…` (Latest view) [U] | 200 | step 1 |
| 3 | `GET /ui/api/queues?activeQueue=emails&status=failed&page=1&jobsPerPage=10` → `email-01` | 200 | step 2 |
| 4 | `PUT /ui/api/queues/emails/email-01/retry` | 200 [U] | step 4 |
| 5 | The failed list again → empty | 200 | step 4 (refetch) [U] |
| 6 | `GET /ui/api/queues?activeQueue=emails&status=completed&page=1&jobsPerPage=10` → empty | 200 | step 5 |
| 7 | The same call again, at least once, now listing `email-01` completed with `{"sent": true}` | 200 | **polling** |

**Final outcome:**

- Exactly one card under Completed, `email-01`, with its Data tab open and showing `reader@example.test` [U tab content].
- The Failed count reads 0 [U where the count is shown].

Only a poll delivers that card; no action does. A replay that never polls, or that is refused its poll, cannot find step 6's target and fails.

This flow tests how TraceForge classifies the poll: exchange 7 should be background polling (`required: false`, last answer repeats) [F] `traceforge-routes.ts` lines 21, 194–201. If TraceForge marks it required, the polls a replay makes beyond the recorded count are refused as `extra`, and D2 fails A3. That would be a product finding, not a fault in the flow.

## 6. Observing the outcome with generated files byte-for-byte unchanged

### 6.1 Generated files

Right after generation, the harness writes a manifest: the SHA-256 of every file TraceForge wrote into the project. Those are `flow.spec.ts`, `flow.fixtures.json`, `traceforge-routes.ts`, `playwright.config.ts`, `package.json`, `README.md`, `.gitignore` and `traceforge-report.json` [F] the 2026-11-23 projects.

After each ten-run batch, it compares every hash and lists any file added to the project directory. Any difference is an edit, and that flow fails A4. To keep the directory untouched:

- Playwright's `--output` and `TF_REPLAY_LOG` point outside it.
- Nothing is installed inside it: `NODE_PATH` points at `spikes/replay/node_modules`, as `traceforge verify` does [F] `crates/tf-verify/src/lib.rs`.
- `traceforge-replay.json` is `verify`'s output, not a generated file, so it is left out of the manifest. The ten-run batch does not write it, because the harness runs Playwright directly (section 7, [D5]).

Stand-ins 1 and 2 were checked this way on 2026-11-23, over seven of these files (all but `traceforge-report.json`), and all were identical [F].

### 6.2 API exchanges

Each run's `TF_REPLAY_LOG` lines give every request's outcome (`served` with fixture id, `frontend`, `blocked_origin`), every problem, and the final problem count [F] `traceforge-routes.ts`. The harness splits the log by run at each `install` line, as on 2026-11-23. For every run it checks:

- Each labelled exchange was served exactly once, in the labelled order. Repeated calls are matched by occurrence.
- Background polls number at least zero in D1 and at least one in D2.
- There are zero `problem` lines, and `end.problems` is 0.

### 6.3 The visible outcome

No existing channel shows the page at the end of a run (section 1). Options:

| Option | Generated files | Covers secret flows (C1, C2) | Assessment |
|---|---|---|---|
| O-A With `TF_REPLAY_LOG` set, `tf.finish()` also logs `{t: 'final', url, aria}`, where `aria` is the body's ARIA snapshot and the values of password fields are never included | Unchanged after generation. The helper asset changes, so the files are generated with it | Yes | One small product change in `crates/tf-codegen/assets/traceforge-routes.ts`. The harness evaluates each flow's outcome as role and name assertions against the snapshot. Not needed for validation if O-D is accepted. **[D4]** |
| O-B Traces (`--trace on`), then the final DOM snapshot is read from the trace | Unchanged | **No**: `verify` turns traces off whenever secrets are supplied, because a trace records typed values [F] DESIGN.md rev 16 | Usable for T1, D1 and D2 only |
| O-C A harness-owned `--config` that imports the generated configuration and sets `screenshot: 'on'` | Unchanged | Yes | A picture, not an assertion. Comparing it needs a person or fragile pixel matching |
| **O-D** [R] A validation-only `NODE_OPTIONS=--require` hook that reads each page just before Playwright closes its context | Unchanged: 8 of 8 files byte-identical, nothing added [F pilot] | Yes. It reads the DOM and never sees a trace, and it writes outside the project | **Worked in the T1 pilot** [F] (section 11). No product change. It relies on two facts about Playwright 1.65.1: its `context` fixture closes the context through `context.close()` on the instance `browser.newContext()` returned [F] `playwright/lib/index.js` line 403; and the runner uses the single `playwright-core` copy in `spikes/replay/node_modules` [F]. Pin the Playwright version, and have the observer log when its hooks did not fire. **[D4]** |

How O-D works [F pilot]:
- The hook wraps `chromium.launch`, then `browser.newContext` on the browser it returned, then `close` on that context.
- In the pilot it loaded in the runner and in the worker. The worker logged `browser_launched`, `context_created`, then one `final` read of `http://localhost:3000/`, then `context_closing` with reason "Test ended.".
- The read is a page-side function that only queries the DOM. A failure is logged, never thrown, so the run's result stays the test's own.
- As checked in (`crates/tf-cli/tests/reference-t1/observer.cjs`, section 11.1), every record carries the run's id (`TF_OBSERVER_RUN`) and the observer reports the `playwright-core` version it hooked. Its own failures become `error` records.
- `check.cjs` fails the run, even when Playwright passed, if any of these holds: there is an `error` record; there is a record of another run (stale); this run has no outcome record, or more than one; or the record is of another page than the expected one.

C2's intermediate check (the comment visible after step 10) cannot come from a close-time observer. It needs O-A extended to log after a named step, or must rely on exchange 12's served count. That choice is part of [D4].

## 7. The acceptance run

The run below is for later; it is not done here. Per flow, one at a time, since ports 3000, 3001 and 6379 are shared.

1. **Record.** Reset and seed; start the backend; serve the frontend as the recording origin. Drive the flow with scripted CDP input through tf-cli's `record()`, as `crates/tf-cli/tests/replay.rs` does for the Cypress RWA. Then run `traceforge generate`, and write the manifest (6.1).

   In the T1 pilot, the driver was a scratch Cargo crate outside the repository. It depended by path on `tf-cli` (as `traceforge`) and on `tf-capture` with its `testkit` feature, used `record()` with `tf_capture::testkit::Page` and the same person-like press and type helpers, then called `traceforge::generate::generate` [F pilot]. For T1 that driver now lives in the repository: `reference_flow_t1` in `crates/tf-cli/tests/replay.rs`, beside the Cypress RWA tests, reusing their helpers (section 11.1). Where the other flows' drivers live is [D10].
2. **Isolate.** Stop the backend and confirm its ports are closed. Start the frontend-only server (section 3) on the recording origin. Start a connection-counting trap on every backend port: 3001 for Conduit, and 6379 for bull-board's Redis. For the same-origin apps, T1 and bull-board, the static server's `unexpected` counter is also the backend counter.
3. **Start network accounting** (section 7.1).
4. **Run ten times, unchanged.** In the project directory, run `node <spikes/replay/node_modules>/@playwright/test/cli.js test --repeat-each=10 --reporter=json --output <outside>/results --trace off`, with:
   - `TF_BASE`, `TF_REPLAY_LOG=<outside>`, `NODE_PATH`, `PLAYWRIGHT_NO_COPY_PROMPT=1`, and `TF_SECRET_STEP_n` for C1 and C2;
   - that is verify's environment plus `--repeat-each`, which `traceforge verify` does not offer [F] `crates/tf-verify/src/lib.rs` `execute()` **[D5]**;
   - the generated configuration already sets one worker and no retries [F].
5. **Judge.** Sort the ten results by start time.
   - The flow passes A3 only if all ten pass, every run meets 6.2 and 6.3, every trap and counter reads 0, and 7.1 finds no off-machine traffic.
   - It passes A4 if it also meets 6.1.
6. **Preserve before investigating.** Save the JSON report, the replay log, the first failure's message and failed step, the network record and the counters before anything is rerun or examined.
7. **Report.** One row per flow, with: expected outcome, consecutive passes out of 10, backend connections, off-machine traffic, generated-file edits, and the first failure or blocker. Then A3 (5/5 needed) and A4 (4/5 needed), each on its own line; the two RWA diagnostics below the line, not counted; and the final Git status.

### 7.1 Off-machine traffic, including traffic the browser makes itself

Page routing sees only the page's own requests. Third-party requests are aborted inside the browser (`blocked_origin`) and are reported as blocked attempts, not as traffic. Chrome's own services do not pass through page routing at all: on 2026-11-23 its network service connected to Google addresses in every run [F]. The measurement therefore has to be per process, outside the browser:

- **[R] Scope.** The process tree rooted at the Playwright runner: the `node` process running `@playwright/test/cli.js` and all its descendants (worker, browser, network service, GPU and renderer processes). The owner's own Chrome is not in that tree and is excluded.
- **[R] Source.** Event Tracing for Windows, for the whole ten-run window:
  - `Microsoft-Windows-Kernel-Network` gives TCP connects and UDP sends for IPv4 and IPv6, with the process id. That covers QUIC and any DNS a process sends itself.
  - `Microsoft-Windows-DNS-Client` gives the name queries Windows resolves for a process.
  - Any event with a non-loopback destination, or a query for a name other than `localhost`, counts as off-machine; the count must be 0. This needs an elevated session. **[D7]**
- **Not sufficient alone.** Sampling `Get-NetTCPConnection` for the same tree, as done on 2026-11-23, sees TCP only and can miss short connections. It stays a diagnostic.

  The T1 pilot shows the limit [F]. The sampler overlapped the four-second replay in **1 of its 39 samples**, and that sample held only the runner and its worker. It saw only the worker's loopback connection to the static server, which is Playwright fetching the application's files. It never sampled a Chrome process, so for that run browser-owned traffic was not measured at all.
- **Blocking issue [D6].** As measured, the browser's own traffic makes every flow fail A3. The options are product or environment changes, not measurement:
  - launch arguments in the generated configuration (for example a host-resolver rule that leaves only `localhost` resolvable);
  - Playwright's bundled Chromium instead of `channel: 'chrome'`;
  - an operating-system firewall rule, which is a system setting and the owner's call.

  This proposal does not choose. It requires the decision before the acceptance run, and the measurement above will show whether the choice worked.

## 8. Diagnostics: the two Cypress RWA workflows

`reference/rwa` at `cypress-io/cypress-realworld-app@0729f68`, workflows `independent_reference_application` and `independent_reference_payment_flow` in `crates/tf-cli/tests/replay.rs` [F]. They run in the same harness for comparison and are labelled diagnostics in every report. They are not among the five flows and do not count toward A3 or A4.

Results on 2026-11-23 at `9990aa4` [F]:

- **Sign-in workflow:** 10/10 passes, 0 backend connections, Chrome's own off-machine connections in 9 of 10 runs, no edits.
- **Payment workflow:** 0/10; every run stopped at the step that was not generated (record 29).

## 9. Decisions needed

| # | Decision | Why it matters | This proposal's suggestion |
|---|---|---|---|
| D1 | Accept `docker/getting-started-app` with no LICENSE file (MIT declared in `package.json`), or take the same app from the Apache-2.0 `docker/getting-started` repository [U same code] | "Open-source" in §8 | Prefer a licensed source; check whether `docker/getting-started` carries an equivalent app at a pinned commit |
| D2 | Conduit backend runtime: install Bun as upstream documents, try Node (undocumented) [U], run it in Docker, or switch to the Django Ninja backend [U on Windows] | The backend must run to record and seed | Install Bun at a pinned version, as documented |
| D3 | Redis for bull-board: start the Docker engine and pin a `redis` image by digest, or a native Redis-compatible server for Windows | bull-board cannot record without it | Docker, pinned by digest |
| D4 | The visible-outcome channel (6.3), including C2's intermediate check | Without it the hand-labelled outcomes cannot be checked automatically | O-D, the validation-only close-time observer, which worked in the T1 pilot with no product change. Pin Playwright 1.65.1. Decide O-A separately, only if C2's intermediate check is wanted |
| D5 | Ten runs: the harness runs Playwright directly with verify's environment, or `traceforge verify` gains `--repeat-each` | Who owns the run, and whether `traceforge-replay.json` is written | The harness runs Playwright directly, as on 2026-11-23 |
| D6 | Browser-owned off-machine traffic (7.1) | **Blocks A3 for every flow** | Choose before the acceptance run |
| D7 | An elevated ETW session on the owner's machine (7.1) | The only measurement here that covers UDP and DNS per process | Approve for the acceptance run only |
| D8 | bull-board's frontend served from a snapshot of its server-rendered page (3.3) | It is the only way to serve that UI without its server | Accept; record the snapshot's hash with the manifest |
| D9 | The flows, their seeds and their outcome labels as written here | They become the frozen ground truth | Review; amendments after the first recording are written down before the acceptance run. T1's are already frozen from its live run (section 5, T1) |
| D10 | Where the recording driver, seed scripts and observer live for the acceptance run | Reproducibility and review of the harness itself | For T1 this is now proposed in the working tree, uncommitted: an ignored test in `replay.rs`, with its harness in `crates/tf-cli/tests/reference-t1/` (section 11.1). Review it as the pattern for the other flows |

## 10. What is not verified

- Only T1's app was installed, run, seeded, reset, recorded and replayed (section 11). Conduit and bull-board were not; their startup and reset sequences are still [U].
- The sequences depend on tools that are absent here: Bun, pnpm (available through corepack), `make`, Redis, and a running Docker engine. Go is absent too, which was one reason Gatus was ruled out.
- Unconfirmed until those apps' first recordings: exact query parameters and side requests of bull-board; waiting-job order; whether Conduit reloads the feed after sign-in; slug letter case; and the generated step number of the secret.
- T1 was replayed once in the pilot and once more by the checked-in harness: never ten times in a row. The ten-repeat acceptance run is deferred.
- Off-machine traffic from the browser was **not measured** in either T1 replay (7.1). The checked-in harness does not sample network traffic at all. UDP, QUIC and DNS were not measured for any run.
- Whether TraceForge generates every step of the remaining flows is unknown. T1's four steps were all generated. A flow with an ungenerated step fails A4, and A3 too, as the RWA payment workflow did on 2026-11-23. That is a result to report, not a reason to change the flow.

## 11. Pilot: T1, 2026-11-24

Diagnostic only. The ten-repeat acceptance run, the other apps, machine-wide network changes and elevated tracing are deferred.

**Where the pilot ran.** The app was cloned from `https://github.com/docker/getting-started-app` and checked out at `6b025fc53bc7b9bef435d6b09bcd1da5a871c9cc` in a scratch directory outside the repository. Its dependencies and database, and the pilot's scripts, driver crate, logs and frozen expectations, are all there too. Nothing upstream entered the repository; `git status` shows only this file.

**Steps and results** [F]:

| Step | What happened |
|---|---|
| Start | `npm ci` (270 packages), then `node src/index.js` with `SQLITE_DB_LOCATION` set; "Listening on port 3000". |
| Seed and reset | The seed script wrote the two rows. A second reset, after a mutating live run, restored the identical rows and a byte-identical `GET /items` response. |
| Live run | Playwright 1.65.1, Chrome headless, against the real backend. Four `/items` exchanges, exactly as the draft listed them. Expectations frozen from it (section 5, T1) before any recording. |
| Record | Driver crate through `record()`: 25 records, 5 API exchanges, all bodies captured. Four values were redacted, including the new item's id, which appears in the fixture as `{{secret:3}}`. All 4 actions had a locator verified before the action. Handlers took at most 0.60 ms (capture) and 0.90 ms (intent). |
| Generate | `COMPLETE`: 4 steps, 5 fixtures. Two warnings, for `fonts.googleapis.com` and `fonts.gstatic.com` ("replay blocks every origin but the one under test"). |
| Isolate | Backend stopped (port 3000 free). `spikes/static.js` served `src/static` alone on port 3000. |
| Replay, once, unchanged | Playwright CLI run in the project directory with `TF_BASE`, `TF_REPLAY_LOG` and `NODE_PATH` set, and the observer loaded through `NODE_OPTIONS`; output written outside the project. **Passed**: 1 expected, 0 unexpected, in 1,178 ms. |
| Replay log | Fixtures 1–5 served once each, in recorded order: `GET /js/app.js`, `GET /items`, `POST /items`, `PUT /items/…0001`, `DELETE /items/…0002`. `end.problems` 0. One `blocked_origin`: the `fonts.googleapis.com` stylesheet. The `fonts.gstatic.com` font was never requested, because its stylesheet was blocked. |
| Observer (O-D) | Read the final replay page before its context closed, and checked it against the frozen expectations. All 11 checks hold: row count 2; "Buy milk" first and completed, with next action "Mark item as incomplete"; "Pay rent" second and not completed, with next action "Mark item as complete"; "Walk the dog" absent; textbox empty; submit "Add Item" and disabled; no empty-list message. |

**The backend stayed unreachable.** No `/items` request reached the static server: 9 files, 1 page and **0 unexpected requests**. That means 0 escaped API requests and 0 other unexpected requests. Neither the favicon in the recorded file list nor `js/app.js` was requested of it; the second was served from its fixture.

**Generated files** (SHA-256), identical before and after the replay [F]. No file was added to the project, and `traceforge-replay.json` was not written.

| File | SHA-256 |
|---|---|
| `.gitignore` | `530dd6b8d3f53b913011bbb13f349ff2bac3ee14401292408daf41f15ebeb9b3` |
| `README.md` | `8b4078bab5f8ffffada1fcb40600279b1b6f8f117c6c20aef1964feab5eda349` |
| `flow.fixtures.json` | `22a221c2239c670a543e014bc469d6e83991cc6d3f5fef169865632f5c7fb74b` |
| `flow.spec.ts` | `d700cb65b961bb37cd59b815bb9b90b11e50a5f6f0b7d172583e208ee2d581c6` |
| `package.json` | `ecfbc1126157fb04e0c63b3895d8aba7ed4ed91569af9833b5f5cce31079f32f` |
| `playwright.config.ts` | `63225b8986e57449c0b6d572c38b41db23720245eadfd2659a1523a337300bca` |
| `traceforge-report.json` | `61e67ecf26a1fce891da1be2e1f1e7ac96b5be1fdfc0fd2fc69981200bb5cf7b` |
| `traceforge-routes.ts` | `d7cee74f89b2cd6c65700d0587460abc217fcc7b54402140e9475bb0bd11a7f5` |

**Off-machine traffic** [F]:

- *Observable in replay:* the page's one third-party attempt (Google Fonts), aborted inside the browser; and one TCP sample of the runner's tree, holding only the worker's loopback connection to the static server.
- *Not measured:* any connection made by Chrome's own processes (none was sampled during the run); UDP, QUIC and DNS from any process; and TCP connections shorter than the sampling interval.
- Earlier, at the recording and the live run, the page fetched Google Fonts over the network. Neither is part of A3.

**Differences from the draft** (all corrected above):

1. **The XHR for `js/app.js`.** It is recorded as an API fixture (required), not treated as an application file; that resolves the draft's [U] the other way. The four frozen API exchanges are unchanged. An acceptance harness must expect this fifth fixture and not count it as a backend request: it never reaches a server in replay.
2. **The final outcome's wording.** The draft's summary said "Buy milk offered as incomplete", which mixes the item's state with its toggle's next action. The frozen outcome checks both: state from the row's `completed` class and icon, next action from the toggle's `aria-label`.
3. **The final state shows more than the draft listed.** The submit button is disabled, and a row that is not completed has the literal class `false`.
4. **A second third-party request.** Live, the page also requests a font file from `fonts.gstatic.com`. In replay it never does, because the stylesheet that names it is blocked.
5. **The new item's id is redacted** in the fixture (`{{secret:3}}`) as a random-looking value. T1 never uses that id after the POST, so replay is unaffected.
6. **Steps 3 and 4 have positional locators** (`.first()`, `.nth(1)`). They hold for T1's fixed order; A6, which counts locator types, should note them.

### 11.1 Reproducible with the checked-in harness, 2026-11-24

The pilot's minimum validation code is now in the working tree, **uncommitted for review**:

- **The test.** `reference_flow_t1` in `crates/tf-cli/tests/replay.rs` is ignored unless asked for, like the Cypress RWA tests beside it, and reuses their helpers. `person_clicks` was split so its press can be shared (`person_presses`); the RWA input sequence is unchanged.
- **The harness**, in `crates/tf-cli/tests/reference-t1/`:
  - `README.md`, the setup and command;
  - `seed.mjs`, the reset;
  - `outcome.js`, the read-only probe;
  - `observer.cjs`, the observer;
  - `check.cjs`, the validation;
  - `manifest.cjs`, SHA-256;
  - `expected-t1.json`, byte-identical to the pilot's frozen file. Its full SHA-256, `815c05e8617610425f6067ca5c3f657c431971069a825f14802a37555ce4c1a5`, matches the pilot record, and the test asserts it.
- **Kept outside Git:** the upstream app and its dependencies go where the README's setup puts them. The database, the recording, the generated project, Playwright's output and every log go in a fresh `%TEMP%\tf-tests\reference-t1-<pid>`.

**The command.** After the README's setup (clone, `checkout --detach 6b025fc…`, `npm ci --prefix <dir>`):

```
TF_REFERENCE_TODO=<dir> cargo test -p tf-cli --test replay reference_flow_t1 -- --ignored --nocapture
```

**What the test does, in order:**
1. Asserts the pinned commit, the installed dependencies, the frozen file's hash, and a free port 3000.
2. Resets with `seed.mjs` and starts the app, then asserts the frozen starting state.
3. Records T1 with real input, saving the page after step 3, and generates through the binary.
4. Stops the API process and serves `src/static` alone.
5. Runs the generated project once, unchanged, with the observer.
6. Validates. The test fails unless Playwright passed, validation passed, no `/items` request reached the file server, and the generated files are unchanged.
7. Runs five negative controls on copies of the observer's log; each must fail validation.

**Result** [F], run once from a fresh scratch directory: a new clone at the pinned commit, `npm ci` with 270 packages, nothing else.

| | |
|---|---|
| Test | `reference_flow_t1 ... ok` in 20.9 s |
| Recording | 25 records, 5 API exchanges. All 4 actions had a locator verified before the action. Generation `COMPLETE`, 4 steps, 5 fixtures |
| Playwright | 1.65.1: the version the JSON report states and the installed `@playwright/test`, which the test asserts are the same. The observer reported `playwright-core` 1.65.1 |
| Replay | Passed: 1 expected, 0 unexpected, exit 0 |
| Observer | 6 records, all of this run: `hooked` (runner), `hooked` (worker), `browser_launched`, `context_created`, `final` of `http://localhost:3000/`, `context_closing` "Test ended.". **Exactly 1 outcome record** |
| Validation | 15 of 15 checks hold. Four are about the record (no stale record, no observer error, exactly one outcome record, the expected page); 11 are the frozen outcome |
| File server | 9 files, 1 page, 0 unexpected: **0 escaped `/items` requests**, 0 other unexpected requests |
| Generated files | Identical before and after the replay (8 files, none added) |

**Negative controls.** Validation fails in every one, though Playwright passed:

| Control | Validation |
|---|---|
| The outcome record withheld | exit 1: "exactly one outcome record of this run" (got 0) |
| The record twice | exit 1: exactly one (got 2) |
| The record from another run | exit 1: "no record of another run (stale)", and exactly one (got 0) |
| The record of another page | exit 1: "the record is of the expected page" |
| The page after step 3, as a replay stopped there would leave it (the pilot's partial-state control, now taken during the recording) | exit 1: row count 2 (got 3); row 2 "Pay rent" (got "Walk the dog"); "Walk the dog" absent. The same three failures as in the pilot |

**Generated-file hashes, this run:**

| File | SHA-256 | Same as the pilot's? |
|---|---|---|
| `.gitignore` | `530dd6b8d3f53b913011bbb13f349ff2bac3ee14401292408daf41f15ebeb9b3` | yes |
| `README.md` | `c41587dcd06ded3c1901b62ba7ed9d23665842950becc82815b7cd5c7e6c90f0` | no |
| `flow.fixtures.json` | `d81f2de7b0852ba3d3f91e73466cff2a3c586c68d4eda9e7835cd258fa7c7ff8` | no |
| `flow.spec.ts` | `93ec4fb9d81b3afa79d7ab17a6847e3be166fd108f52323abf5749528b00dab4` | no |
| `package.json` | `ecfbc1126157fb04e0c63b3895d8aba7ed4ed91569af9833b5f5cce31079f32f` | yes |
| `playwright.config.ts` | `63225b8986e57449c0b6d572c38b41db23720245eadfd2659a1523a337300bca` | yes |
| `traceforge-report.json` | `814ba24abe4dbca4543f4968745575c5562948bb729134a8101e474f05d30e8b` | no |
| `traceforge-routes.ts` | `d7cee74f89b2cd6c65700d0587460abc217fcc7b54402140e9475bb0bd11a7f5` | yes |

Four of the eight files differ from the pilot's. They carry values specific to the recording: the session id, and the new item's id from the live POST. A4's "zero edits" is therefore a before/after comparison within one generated project, which is what the test asserts; it is not a comparison across recordings.

**Scope of this evidence:**

- **What it shows.** One machine, Windows. One recording and one replay per invocation. Chrome headless through the generated `channel: 'chrome'`; Playwright 1.65.1; Node 24.20. Generated files unchanged, the backend unreachable as far as the file server can see, and the replay page's final state checked by a validation-only observer.
- **Not the acceptance run.** There is no ten-repeat run, so neither A3 nor A4 was assessed.
- **Browser-owned traffic remains unmeasured.** The harness samples no network traffic. Page-level attempts are blocked inside the browser and appear in the replay log, but Chrome's own connections and all UDP, QUIC and DNS traffic are not observed (7.1, D6, D7).
- **Not run:** the Cypress RWA tests after the `person_clicks` split, the other apps and flows, machine-wide network changes, and elevated tracing.

## 12. Pilot: C1, 2026-11-24

One functional pilot, diagnostic only. C2, the ten-repeat batch, and A3 and A4 acceptance remain separate.

TraceForge under test: commit `5dc84a4230e443370491d282f0cc791d7310114c`, whose recorder, generator and replay helper were used as committed. The C1 recording driver, observer and checker are scratch-only, outside the repository, as T1's were before section 11.1. So are the upstream checkouts, the dependencies and Bun, the database, the synthetic credentials, the recording, the generated project and the logs. No password or token appears in any output checked.

### Setup and reset [F]

| What | Command (in scratch) | Result |
|---|---|---|
| Pins | `git clone` both repos, `git checkout --detach <pin>`, `git rev-parse HEAD` | frontend `741c215ef0f674f90fcb03c5493a1b3a3a7f1b03`, backend `80a168e455e78cb6f8c17f2d87af4a9ff3616b35`: both match |
| Bun, scratch-local | `npm install --prefix <scratch>/tools/bun bun@1.4.5` | `node_modules/bun/bin/bun.exe` reports 1.4.5 (revision `a7733435c`). npm 11 warned that its postinstall is not covered by allowScripts; the binary was in place anyway |
| Backend | with `BUN_INSTALL_CACHE_DIR` in scratch: `bun install`, then `bun run prepare`, then `bun run db:generate` | 447 packages; Prisma Client 7.4.2; `bun.lock` unchanged |
| Frontend | with `COREPACK_HOME` in scratch: `corepack pnpm install --frozen-lockfile --store-dir <scratch>`, then `VITE_API_HOST=http://localhost:3001 corepack pnpm build` | pnpm 10.33.0; `dist/` built with API host `http://localhost:3001`, which `src/services/index.ts` passes over the generated client's default `https://api.realworld.show/api`. The frontend's `prepare` installed git hooks in its own clone only |
| Serve | `node spikes/static.js <frontend>/dist 3000` | frontend on port 3000 |
| Reset | stop the backend; delete the SQLite file; `DATABASE_URL=file:<scratch>/data/c1.db bun run db:push`; start `JWT_SECRET=<synthetic> PORT=3001 DATABASE_URL=… bun run dev` (upstream's `make run`, with a scratch secret); seed `POST /api/users` for `tf-author` through the API | API on port 3001; seed returned 201 |

**Reset verified.**
- *Before reset:* the live run's article and its `tf-ref` tag were present.
- *After deleting the database and pushing the schema:* the author's profile answered 404 and sign-in 401.
- *After seeding:* profile 200, sign-in 200, 0 articles, no tags. That state is byte-identical to the first reset's.
- Prisma created no cache outside scratch.

### Ground truth from the live run, frozen before recording [F]

The expectations are in `expected-c1.json`, frozen at 2026-11-24T16:39Z: SHA-256 `02c6d8ad61cc644f85ccf769a3585c2c28cd036a6c36d451bcfecaf2ed51537d`. The live run made the draft's 10 steps and these exchanges on `http://localhost:3001`:

| # | Exchange | Status | Caused by |
|---|---|---|---|
| 1 | `GET /api/articles?limit=10&offset=0` | 200 | page load |
| 2 | `GET /api/tags` | 200 | page load |
| 3 | `POST /api/users/login` | 200 | step 4 |
| 4 | `GET /api/articles?limit=10&offset=0` | 200 | step 4 (the feed after sign-in) |
| 5 | `GET /api/tags` | 200 | step 4 |
| 6 | `POST /api/articles` `{"article":{title, description, body, "tagList":["tf-ref"]}}` | 201 | step 10 |
| 7 | `GET /api/articles/{slug}` | 200 | step 10 (the article page) |
| 8 | `GET /api/articles/{slug}/comments` | 200 | step 10 |
| 9 | `GET /api/profiles/tf-author` | 200 | step 10 |

- **The slug.** That run's publish returned `TraceForge-reference-article-8301cc60`, and the browser opened `http://localhost:3000/#/article/TraceForge-reference-article-8301cc60`.
- **The URL check is relative to that run's slug.** The C1 observer records the slug the page received from the publish response (`publish_response`). The checker requires exactly one such record, requires the slug to match `^TraceForge-reference-article-[0-9a-f]{8}$`, and builds the expected page URL from that slug.
- **The final page.** Heading "TraceForge reference article"; tags `["tf-ref"]`; author link "tf-author" twice. The author-only "Edit article" and "Delete article" controls appear twice each, because the article meta block is rendered twice. There is no editor field, no password field and no "Publish Article" button.
- **The checker.** It passes the live page on 15 of 15 checks, and fails the pre-publication editor, captured just before Publish, on 8 of them.

**Differences from the draft's C1:**
- Exchanges 4–5 are confirmed: the feed and the tags reload after sign-in.
- Exchange 9 is new.
- The slug keeps the title's letter case.
- The author link and the Edit and Delete controls appear twice.
- Step 9's Enter is recorded as its own action, so 10 steps make 11 actions.
- The secret is `TF_SECRET_STEP_3`, as the draft expected.

### Recording and generation, once [F]

- **Recording:** 59 records and 9 API exchanges, all bodies captured; 21 distinct secret values were replaced.
- **Actions:** 11 recorded. 10 had a locator verified before the action, and 1 is unresolved.
- **Generation: INCOMPLETE.** 10 of the 11 recorded actions became steps, with 9 fixtures and 0 missing. One step was omitted: **generated step 10 (record 42), the Enter press in "Tags"**, with the reason "Press has no verified locator: the page changed before the target could be verified".
- **Other generator output:**
  - 5 answered requests are listed as of uncertain cause: the feed and tags after sign-in, and the article, comments and profile after publish.
  - 3 other-origin warnings: `code.ionicframework.com`, `fonts.googleapis.com` and `fonts.gstatic.com`.
- **Handler times:** the slowest capturing handler took **3.30 ms**, which is above A29's 2 ms; the slowest intent handler took 1.50 ms. This is one recording, and it was not investigated.

### Replay, once, unchanged [F]

The backend was stopped and confirmed gone: port 3001 free, no `bun.exe`, and the API not answering. A connection-counting listener then took port 3001, and `spikes/static.js` served `dist` alone on 3000. The command, in the project directory:

```
TF_BASE=http://localhost:3000 TF_REPLAY_LOG=<scratch>/replay.ndjson NODE_PATH=<repo>/spikes/replay/node_modules \
PLAYWRIGHT_NO_COPY_PROMPT=1 TF_SECRET_STEP_3=<synthetic password> \
NODE_OPTIONS='--require "<scratch>/observer-c1.cjs"' TF_OBSERVER_OUT=<scratch>/observer.ndjson TF_OBSERVER_RUN=<run> \
node <repo>/spikes/replay/node_modules/@playwright/test/cli.js test --reporter=json --output <scratch>/results --trace off
```

The secret is passed the way `traceforge verify` passes it, through `TF_SECRET_STEP_3`, with `PLAYWRIGHT_NO_COPY_PROMPT=1` and `--trace off`.

**Results:**
- **The run.** Playwright 1.65.1: **failed** after 1,332 ms.
- **The first failure**, preserved: step "10 NOT GENERATED press", with the message "the step at record 42 was not generated: Press has no verified locator: the page changed before the target could be verified".
- **How far it got.** Steps 1–9 ran, and fixtures 1–5 were served (feed, tags, sign-in, feed, tags). Fixtures 6–9 were never requested.
- **The observer.** 6 records, all of this run: two `hooked`, `browser_launched`, `context_created`, `final` and `context_closing`. **Exactly 1 outcome record**, of `http://localhost:3000/#/article/create`, and 0 publish responses.
- **Validation fails on 9 checks:**
  - no publish response;
  - the page is the editor, not the article;
  - no heading, tags or author links;
  - 0 Edit and 0 Delete controls;
  - the editor fields are present;
  - the Publish button is present.

| | Expected (frozen) | Observed in replay |
|---|---|---|
| Page | `#/article/{slug from this run's publish}` | `#/article/create` (the editor) |
| Publish response | one, 201, slug of the frozen form | none: the publish was never made |
| Heading, tags, author | "TraceForge reference article", `tf-ref`, "tf-author" ×2 | none |
| Edit / Delete controls | 2 / 2 | 0 / 0 |
| Editor fields, Publish button | absent | Title, Description and Body filled; Tags holding the text `tf-ref` with no tag added; Publish present |

- **The backend was unreachable:** the listener on port 3001 counted **0 connections**. The static server saw 12 files, 1 page and 0 unexpected requests, so 0 API requests reached it.
- **Generated files** were identical before and after (8 files, none added):

| File | SHA-256 |
|---|---|
| `.gitignore` | `530dd6b8d3f53b913011bbb13f349ff2bac3ee14401292408daf41f15ebeb9b3` |
| `README.md` | `e2941951c9420af83e8613b5e52d4a2542d8944f9906d064d825b83f91633de6` |
| `flow.fixtures.json` | `b263ba1ef125499debc41414f760213f6b401b2657992b24250dad5e52a8c4d5` |
| `flow.spec.ts` | `0f568b0b22871364f9ba2137fb5b9b6dc8b0bb43cec51a742759c16d8befe05c` |
| `package.json` | `ecfbc1126157fb04e0c63b3895d8aba7ed4ed91569af9833b5f5cce31079f32f` |
| `playwright.config.ts` | `63225b8986e57449c0b6d572c38b41db23720245eadfd2659a1523a337300bca` |
| `traceforge-report.json` | `acaa407c8af7f66ec01bea62008e97cfb96347a55b99f6dd73ebc658976384f2` |
| `traceforge-routes.ts` | `d7cee74f89b2cd6c65700d0587460abc217fcc7b54402140e9475bb0bd11a7f5` |

- **Traffic:**
  - *Page requests blocked by routing:* two stylesheets, from `code.ionicframework.com` and `fonts.googleapis.com`, aborted inside the browser (`blocked_origin`).
  - *Unmeasured:* browser-owned traffic, because no network sampling ran; and UDP, QUIC and DNS.

### Product findings, preserved and not patched

1. **The first blocker is the Enter that adds a tag.** The press is recorded, but its locator is not verified, because the page changes (the tag is added) before the check. So the step is not generated, and the unchanged test stops there. C1 as generated cannot pass A3 or A4.
2. **The article slug is redacted as a secret.** In the fixtures, the publish response's `article.slug` is `{{secret:18}}`, and the article, comments and profile paths use the same placeholder. Replay serves recorded bodies as they were recorded. A replay that got past the publish would therefore navigate to `#/article/{{secret:18}}`, and the checker's slug-form check would fail it. This was not observed, because the replay stopped earlier.
3. **The capture handler took 3.30 ms in this recording**, against A29's 2 ms limit. One run, not investigated.
