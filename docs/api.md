# HTTP API

Base: `http://127.0.0.1:<port>/api`. JSON in and out, UTF-8. Errors return
`{"error": "message", "code": "MACHINE_CODE", "message": "message", "hint": "actionable hint"}`
with a 4xx/5xx status (`error` is kept as a backward-compatible alias of
`message`; `409 HAS_DEPENDENTS` includes `dependents: DependentRef[]` and
`count`). `:id` is the course id (folder name, URL-encoded). Types use the
shared types from `formats.md`.

Routes below describe the full build. [Build variants](engineering-guide.md#build-variants) omit their disabled routes (404 on the owner listener with a library open). Assistant owns chat, analytics owns usage and both analytics reports, packages owns package transfers, notebook owns notebook export, and rewards, quotas and changelog own their respective endpoints. The offline manifest is shared. Embedded static text assets can negotiate gzip with `Accept-Encoding` and return `Vary: Accept-Encoding`.

Deletes & snapshots:

- `ETag` / `If-Match` / `STALE_VERSION` and 15 s staged undo (`POST/DELETE /undo/:token`,
  `.carrel-staged/`) were removed in Phase 0 (`be83111`). Destructive deletes use
  confirm modals plus `.carrel-backups/` pre-delete snapshots.
- Deleting an entity that other items reference returns `409 HAS_DEPENDENTS` with
  `dependents: [{kind, id, label}]` and `count` unless `?force=true` is passed.
- `DELETE` routes are idempotent and return `200 {ok: true, already_deleted: true}`
  when the target is already absent.

The frontend keeps all types in `web/app/api/types.ts`; the backend mirrors
them in `src/model.rs`. When code and this file disagree, align both in the
same change.

Request rules (enforced by the backend):

- Every `POST`, `PUT`, and `PATCH` must send `Content-Type: application/json`,
  even with an empty body (an empty body counts as `{}`). The exceptions are
  `.../scans`, which takes `multipart/form-data`, and `/import` and
  `/import/inspect`, which take the `.carrel` file (`application/zip`,
  `application/octet-stream`, `multipart/form-data` or no type). Other
  content types get `415`.
- The `Host` header must be `127.0.0.1`, `localhost`, `::1`, or `[::1]` (any
  port). An `Origin` header, when present, must point to one of those hosts
  (`Origin: null` is rejected), and `Sec-Fetch-Site: cross-site` is rejected.
  Anything else gets `403`. The phone listener has its own rules, see
  [Phone access](#phone-access).
- Every `/api` response has `Cache-Control: no-store` and
  `X-Content-Type-Options: nosniff`.
- Status codes: `400` bad input, `403` forbidden host/origin/permission, `404`
  unknown course, lesson, thread, attempt or job, `409` when no library is
  open, dependents exist (`HAS_DEPENDENTS`), or a package/name/lock/schema
  conflicts, `413` upload over the route limit, `415` wrong content type,
  `503` open library unavailable on disk (`LIBRARY_UNAVAILABLE`) or OCI sandbox
  runtime/image missing (`SANDBOX_UNAVAILABLE`).

`serve` boots without a library when `--no-library` is passed (skipping the
`recent_libraries` fallback) or when no explicit `--library` is given and no
recent library opens. Then `GET /app` returns `library: null` and every
library-dependent `/api` route answers `409 {"error":"no library open"}`.
Routes served without a library stay available: `/app`, `/app/settings`,
`/app/library`, `/app/shutdown`, `/fs/dirs`, `/remote*`, `/tools*`, `/sandbox/recheck`, `/update/check`, `/workspace/editors`, `/providers*`, `/chat/turn`,
`/debug/logs`, `/debug/client-error`, job/events/report/usage/analytics/
changelog reads, job cancel, and job delete. `POST /app/library` validates and
opens the root, acquires `.carrel.lock`, persists it as a recent library, and
enables the gated routes.

## App

```ts
interface AppInfo {
  version: string;
  library: { path: string; name: string } | null;   // null on first run
  recent_libraries: string[];
  settings: Settings;
  providers: ProviderInfo[];
  tools?: { sandbox?: SandboxStatus; [k: string]: unknown }; // binary paths stripped on paired phones
  plantuml?: { native: boolean; java: boolean; java_version?: string; jar: boolean; jar_version?: string };
  routing: RoutingInfo;          // built-in tier defaults and default_fallbacks
}
type ProviderId = "claude" | "codex" | "opencode" | "http";
interface FallbackStep {
  provider: ProviderId;
  model: string;                 // "" = that provider's default for the tier
}
interface Settings {
  ui_lang: "fr" | "en";
  theme: "system" | "light" | "dark";
  provider: ProviderId;
  model: string;                 // "" = provider default; when set, no routing / no fallbacks
  tiers?: Partial<Record<string, "fast" | "balanced" | "deep">>;
  tier_models?: Partial<Record<string, Partial<Record<"fast" | "balanced" | "deep", string>>>>;
  fallbacks?: Partial<Record<"fast" | "balanced" | "deep", FallbackStep[]>>;
  no_fallbacks?: boolean;        // true: a job out of usage fails instead of switching AI
  tier_providers?: Partial<Record<"fast" | "balanced" | "deep", string>>;
  http_endpoint?: string;        // OpenAI-compatible base URL for "http" provider
  http_model?: string;
  http_has_key?: boolean;        // read-only flag; API key is redacted from GET /app
  practical_runner_enabled?: boolean; // default false; opt-in localhost-owner OCI practical exams
  seen_version?: string;
  daily_goal?: 1 | 3 | 5 | 10;
  study_sounds?: boolean;
  show_butler?: boolean;
  auto_grade: boolean;
  max_parallel_jobs: number;     // default 2
  agent_commands?: "" | "all" | "carrel"; // shell commands Claude jobs may run: "all" = any, else only carrel, java and pdftotext
}
interface DetectedRuntime {
  name: "kiri" | "podman" | "docker";
  context?: string | null;
  daemon_running: boolean;
  error?: string | null;
}
interface PresetInfo {
  id: string;
  label: string;
  image: string;
  approx_mb: number;
  tier: number;
  cached: boolean;
  memory_mb: number;
  timeout_secs: number;
  shared_with?: string | null;
  note?: string | null;
}
type SandboxReason =
  | "ready"
  | "not_installed"
  | "daemon_stopped"
  | "permission_denied"
  | "no_images_cached"
  | "error";
interface SandboxStatus {
  available: boolean;
  runtime?: "kiri" | "podman" | "docker" | null;
  context?: string | null;
  daemon_running: boolean;
  os: "linux" | "macos" | "windows" | "other";
  reason: SandboxReason;
  error_detail?: string | null;  // control-char stripped, home-dir redacted, max 240 chars
  cached_presets: string[];      // subset of the 14 compiled presets (11 unique images)
  presets: string[];
  detected_runtimes: DetectedRuntime[];
  preset_details: PresetInfo[];
  // host binary paths are never exposed (omitted everywhere)
}
interface RoutingInfo {
  tiers: ("fast" | "balanced" | "deep")[];
  job_tiers: Record<string, "fast" | "balanced" | "deep">;
  tier_models: Record<string, Record<"fast" | "balanced" | "deep", string>>;
  codex_effort: Record<"fast" | "balanced" | "deep", string>;
  default_fallbacks: Record<"fast" | "balanced" | "deep", FallbackStep[]>;
}
interface ProviderInfo {
  id: ProviderId;
  name: string; available: boolean; path?: string; version?: string; models: string[];
  install_cmd?: string; login_cmd?: string; doc_url?: string;
  can_install?: boolean;         // Carrel downloads it itself (opencode)
  managed?: boolean;             // this copy was installed by Carrel
}
```

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/app` | | `AppInfo` (includes `library_status: "ok" \| "none" \| "unavailable"`, `tools.sandbox`, and `http_has_key`; API keys redacted) |
| PUT | `/app/settings` | `Partial<Settings>` | `AppInfo` |
| DELETE | `/app/settings` | | `{ok: true, settings: Settings}` (resets settings to defaults) |
| POST | `/app/library` | `{path: string, create?: boolean, force?: boolean}` | `AppInfo` (`409 HAS_DEPENDENTS` if jobs are running unless `force: true`; acquires single-instance lock atomically) |
| DELETE | `/app/library?force=` | | `{ok: true}` (closes open library and releases lock; `409 HAS_DEPENDENTS` if jobs active unless `force=true`) |
| DELETE | `/app/library/recent?path=` | | `{ok: true, removed: boolean, recent_libraries: string[]}` |
| POST | `/app/shutdown` | | `{ok: true}` (owner only; answers first, then drains the server and exits the desktop shell) |
| GET | `/fs/dirs?path=` | | `{path, parent, dirs: string[], files: number}` (folder picker; empty path = home and drives; `files` counts the files directly inside) |
| POST | `/tools/d2/install` | | `Job` (`type: "tools.d2"`, `course: ""`) |
| POST | `/tools/plantuml/install` | | `Job` (`type: "tools.plantuml"`, `course: ""`); downloads the native PlantUML program, checked against its published SHA-256. Where none exists (Intel Macs), downloads the jar, and a private Java runtime if the computer has none |
| POST | `/tools/pdf/install` | | `Job` (`type: "tools.pdf"`, `course: ""`) |
| POST | `/tools/opencode/install` | | `Job` (downloads OpenCode, checks a free model; `type: "tools.opencode"`) |
| POST | `/tools/sandbox/pull` | `{preset: string}` | `PullResult` (owner only; validates 14-preset allowlist across 11 unique images, returns `503 SANDBOX_UNAVAILABLE` if runtime missing) |
| POST | `/sandbox/recheck` | | `SandboxStatus` (owner only; library-free; clears 30 s detection cache and re-probes `kiri`/`podman`/`docker` + cached images) |
| GET | `/update/check` | `?force=1` | `UpdateStatus` (owner only; library-free; checks GitHub Releases over HTTPS with 15 min cache, offline-safe, `SHA256SUMS.txt` parsing) |
| DELETE | `/tools/:name` | | `{ok: true, tool: string, removed: boolean}` (uninstalls Carrel-managed tool `d2`, `pdf`, or `opencode`) |
| POST | `/providers/:id/test` | | `{ok, message, model?, seconds}` (one short prompt on the fast model) |
| GET | `/providers/quotas` | | Provider id → `QuotaWindow[]` map of in-memory observations plus [optional quota snapshots](formats.md#external-quota-snapshots) (owner only, `quotas` feature, no provider process) |
| POST | `/providers/:id/quota` | | `QuotaWindow[]` from an explicit CLI account check for Codex or GitHub Copilot or an HTTPS usage check for OpenCode Go (owner only, `quotas` feature). Returns `[]` when unavailable. |
| POST | `/providers/:id/signin` | | `null` (opens a terminal with the CLI's sign-in command) |
| GET | `/debug/logs?limit=` | | `{records: LogRecord[]}` (owner scope; recent structured server/client log records from the in-memory ring buffer, scrubbed of PII) |
| POST | `/debug/client-error` | `{kind, message, stack?, route?/url?, request_id?}` | `{ok: true}` (forwards frontend errors into structured server logs and `carrel.jsonl`) |

`GET /app?refresh=1` re-detects providers and sandbox status (otherwise cached
for a minute). Production `serve` installs real detectors. `PUT /app/settings`
and authenticated device requests call the detectors without forcing a refresh.

The reused Vue client installs its error bridge (`app.config.errorHandler`,
`window.error` and `unhandledrejection`), so Vue, window, API and diagram
errors reach `/debug/client-error`; the server scrubs paths and identifiers
before writing to the ring and `carrel.jsonl`.

`POST /providers/:id/test` uses the offline probe unless a real
`DetectProbe` is injected, and `/providers/:id/signin` returns `204` without a
terminal handoff. Agent jobs run the detected provider CLIs (`claude`,
`codex`, `opencode`) or the direct `"http"` runner. The `/tools/*/install`
routes queue `tools.d2`, `tools.pdf`, or `tools.opencode` jobs (handled by
`src/jobs/installer.rs` when wired in production `serve`).

Each `QuotaWindow` includes `id`, `remaining_percent` (0–100), `observed_at`
(Unix seconds), optional `name`, `duration_minutes`, and `resets_at` (Unix
seconds). Expired observations are excluded by `GET /providers/quotas`. An unreadable or malformed configured snapshot returns 400.
See [provider quota sources](provider-fallbacks.md#subscription-quotas).

`/fs/dirs`: `path` must be absolute. `dirs` are absolute paths of the
subfolders (hidden ones skipped); show the last segment as the name and pass
the full path back as `path`. `parent` is `""` at a root. With an empty
`path`, the response is `{path: "", parent: "", dirs: [home, "C:\\", "D:\\", ...]}`
(drive roots on Windows only).

## Phone access

Carrel can run a second listener, the phone listener, for paired devices
(phones, tablets). The loopback listener above is unchanged and is the
owner: every route works there without auth. The phone listener is off
unless phone access is turned on in the UI (saved in `config.json` as
`remote`) or `carrel --lan` starts it for one run. It listens on all
interfaces, port 4580 by default (fixed, no fallback: a phone bookmark
includes it); `--lan-port N` and `--lan-bind ADDR` override that. With
`remote.local_only` it listens on `127.0.0.1` only, for use behind
`tailscale serve`.

Production `serve` installs `CliTailscaleProbe`, `LiveListenerController`, and
live `OsSnapshot::collect()` discovery (30 s TTL): Tailscale JSON status is
read from the CLI (30 s cache, bypassed by `GET /remote?refresh=1`, executed
outside `RemoteState::inner` with `spawn_blocking` on cache miss), and
`PUT /remote` starts or stops the live phone listener. Multi-user guests,
invite links, Tailscale Funnel, and the Tailscale auto-installer
(`src/remote/setup.rs`) were removed in Phase 0 (`be83111`); Carrel supports
single-owner paired phones (`"read"` | `"study"` scopes) over LAN or
user-configured Tailscale Serve HTTPS.

Rules on the phone listener:

- `Host` must be one of the PC's own addresses, its host name (or
  `<name>.local`), `localhost`, MagicDNS name, or a name listed in
  `remote.hosts`. Else `403`.
- An `Origin` header, when present, must equal the `Host`. Else `403`.
- Every `/api` request other than `GET`/`HEAD` must send `X-Carrel: 1`
  (the multipart scans upload too). Else `403`.
- Every `/api` request needs the `carrel_device` cookie of a paired device,
  except `POST /remote/pair`. Else `401`. The SPA files need no cookie.
- Each route has a scope: `read` (`GET /courses/:id/search` is `learn-read`),
  `study` (`POST /chat/turn` is `study`), or `owner` (`/app/settings`, library,
  `/fs/dirs`, `/tools/*` incl. `/tools/sandbox/pull`, `/sandbox/recheck`, `/update/check`, `/workspace/editors`, `/courses/:id/scenarios*`, `/providers/*`,
  `.../exam/attempts/:aid/run`, course creation/settings, file roles, digests,
  exam export/import, `.carrel` export, NotebookLM export, `/remote` management). Owner routes return `403` to
  every paired device.
- `GET /app` from a device adds `device: DeviceInfo` and leaves out PC paths
  (`library.path` is `""`, `recent_libraries` is `[]`, provider paths empty,
  and `tools.sandbox` binary paths stripped).

```ts
interface DeviceInfo {
  id: string; name: string; scope: "read" | "study";
  created: ISO; last_seen: ISO; last_ip?: string; user_agent?: string;
}
interface RemoteStatus {
  enabled: boolean;
  running: boolean;
  port: number; error?: string; hosts: string[];
  local_only: boolean;
  lan: boolean;
  addresses: { url: string; ip: string; interface: string;
               kind: "tailscale-https" | "lan" | "tailscale" | "virtual" | "name" }[];
  tailscale: { installed: boolean; running: boolean; state?: string; account?: string;
               dns_name?: string; serving: boolean; url?: string; command?: string;
               phones: { name: string; os: string; online: boolean }[] };
  devices: DeviceInfo[];
}
interface Pairing { code: string; scope: "read" | "study"; expires: ISO }
```

| Method | Path | Scope | Body | Returns |
|---|---|---|---|---|
| GET | `/remote?refresh=` | owner | | `RemoteStatus` (`refresh=1` re-detects Tailscale now) |
| PUT | `/remote` | owner | `{enabled?, port?, hosts?, local_only?}` | `RemoteStatus` (`enabled` starts or stops the listener; other fields restart a running one) |
| POST | `/remote/pairing` | owner | `{scope}` | `Pairing` (`409` while the listener is off) |
| DELETE | `/remote/pairing` | owner | | `204` (cancels the active code) |
| PUT | `/remote/devices/:did` | owner | `{name}` | `RemoteStatus` (renames a paired device) |
| DELETE | `/remote/devices/:did` | owner | | `RemoteStatus` |
| POST | `/remote/pair` | public | `{code, name}` | `DeviceInfo`, sets the cookie (`403` wrong or expired code, `429` locked) |
| DELETE | `/remote/session` | learn-read | | `204` (the calling device unpairs itself) |

Pairing uses a single-use 16-byte base32 code valid 5 minutes, shown as a QR
code and a copyable private link with the code in the URL fragment
(`/#/pair?code=<code>`). The phone also accepts a query before the fragment.
The owner can generate a replacement, which invalidates the previous code.
Closing the pairing window cancels the invitation. Tailscale is optional
on trusted home Wi-Fi. The setup section links to [Tailscale downloads](https://tailscale.com/download)
and explains how to connect from another network. Redeeming the code
sets `carrel_device=<id>.<secret>` (`HttpOnly`, `SameSite=Strict`, 30 days).
Only the SHA-256 hash is stored in `<config dir>/devices.json`. After 10 wrong
codes in 10 minutes pairing locks and the active code is burned.
A paired device's `changed` event uses `what: "devices"`.

Installable app: the SPA links `manifest.webmanifest`. On a paired device in
a secure context (HTTPS through Tailscale), it registers `sw.js`, built from
`web/pwa/sw.js` with the list of files to precache. Pages are network-first
(a 5xx or 4 s without an answer falls back to the cached shell) and static
files cache-first. `sw.js` and the manifest are served with
`Cache-Control: no-cache`. When the PC does not answer and nothing is saved,
the shell shows what to check.

Offline reading: the worker keeps a copy of the study pages a phone reads
(`/app`, `/courses`, a course, its lessons and lesson assets, glossary,
reference list and sheets, resources, records, exam summary) in the
`carrel-data` cache. The PC's answer always wins and refreshes the copy; the
copy answers when the PC does not answer within 4 s, with the header
`X-Carrel-Offline: 1` (the app then shows an offline bar and hides actions
that need the PC). Other `/api` requests that cannot reach the PC get `503`
`{"error": "Offline: ..."}`. `/events` is never intercepted. "Keep on this
phone" saves a whole course from `GET /courses/:id/offline`; kept courses
refresh in the background every 6 hours while the PC is reachable.
Unpairing or a `401` (revoked) deletes the copy.

## Courses

```ts
interface Course {
  id: string;                    // folder name
  title: string; short: string; color: string;
  languages: Lang[]; primary_language: Lang;
  mode: "materials" | "sources" | "mixed";
  materials: string[]; restricted: boolean;
  level?: string; exam_date?: string; created: ISO;
}
interface CourseCard extends Course {
  stats: { lessons_planned: number; lessons_ready: number; lessons_done: number;
           concepts: number; due: number; mastery: number /*0..1*/; last_score?: number /*on 20*/ };
  next_lesson?: { id: string; title: Text; status: LessonStatus };
  running_jobs: number;
}
interface CourseDetail extends CourseCard {
  mission: string;               // markdown
  syllabus: Syllabus;            // with derived statuses
  weak_concepts: { id: string; title: Text; box: number; lapses: number; confident_error: boolean; lessons: string[] }[];
}
interface Syllabus { modules: { id: string; title: Text; lessons: SyllabusLesson[] }[] }
interface SyllabusLesson { id: string; title: Text; summary?: Text; concepts: string[]; sources?: string[]; status: LessonStatus; langs: Lang[];
  skipped?: boolean }             // the learner skips it (study/skipped.json); not chosen as the next lesson
type LessonStatus = "planned" | "ready" | "reading" | "done";

interface NewCourse {
  folder: string;                // existing subfolder name, or new one to create
  title: string; short?: string; color: string;
  languages: Lang[]; primary_language: Lang;
  mode: "materials" | "sources" | "mixed";
  materials?: string[];
  level?: string; exam_date?: string;
  mission: { why: string; goal: string; constraints: string };
  plan_now: boolean;             // start a course.plan job immediately
}
```

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/courses` | | `CourseCard[]` |
| GET | `/courses/candidates` | | `{folder: string, has_files: boolean, restricted: boolean}[]` (library subfolders without a course) |
| POST | `/courses` | `NewCourse` | `CourseDetail` (+ starts `course.plan` if `plan_now`) |
| GET | `/courses/:id` | | `CourseDetail` |
| PUT | `/courses/:id` | `Partial<Course>` and/or `{mission?: string, folder?: string}` | `CourseDetail` (`folder` renames the course folder, updates caches, rejects case-insensitive collisions with `409`) |
| DELETE | `/courses/:id?force=&delete_folder=` | | `{ok: true, already_deleted?: boolean}` (removes `study/` and search cache; deletes the folder too if empty or `delete_folder=true`; `409 HAS_DEPENDENTS` unless `force=true`; idempotent) |
| PUT | `/courses/:id/syllabus/order` | `{module_ids: string[], lesson_ids?: Record<string, string[]>}` | Atomic ID-permutation reorder of syllabus modules/lessons; emits `changed(what: "syllabus")` |
| GET | `/courses/:id/search?q=&k=&lessons=` | | `{hits: SearchHit[]}` (`learn-read` scope; wraps BM25 `src/search.rs`; `k` default 10, max 50; returns `403` on restricted courses) |
| POST | `/courses/:id/repair` | | `{ok: true, removed_digests: string[], removed_materials: string[]}` (cleans up tracked files/digests missing on disk) |
| GET | `/courses/:id/materials?path=` | | `{path, entries: {name, dir: boolean, size, ext}[]}` (skips `study/`, `.git`, `node_modules`, `target`, `_build`, `deps`, `.venv`) |
| GET | `/courses/:id/digests` | | `{path, pages, size, state, digest}[]` (state: `ready`, `stale` or `missing`; one-time PDF transcriptions; `[]` for restricted courses) |
| POST | `/courses/:id/digests` | | `{jobs: string[]}` (queues `materials.digest` for each PDF not ready, or returns the id of an active per-file job) |
| DELETE | `/courses/:id/digests?path=` | | `{ok: true, already_deleted?: boolean}` (removes one PDF's digest markdown and index entry; idempotent) |
| GET | `/courses/:id/files` | | `{files: {path, size, role, by, why?, rule?, first_seen, planned, digest?, pages?}[], unplanned: string[], missing_files: string[], pending, restricted, scanned}` (rescans first; `missing_files` reports tracked files absent on disk) |
| PUT | `/courses/:id/files/role` | `{path, role}` | same as GET (learner rule on a file or a `folder/`; role "" removes it) |
| GET | `/courses/:id/file?path=` | | course source file outside top-level `study/` (`study/...` rejected with `400` so exam secrets and app-owned files cannot leak; PDF opens inline; `.html`/`.htm` served as `text/plain`; `.svg` and `.xml` carry restrictive CSP headers, with `default-src 'none'; sandbox` on `.xml`) |
| GET | `/courses/:id/glossary` | | `Glossary` |
| POST | `/courses/:id/glossary/terms` | `{id?, term, definition, lessons?, source?}` | `GlossaryTerm` |
| PUT | `/courses/:id/glossary/terms/:tid` | `Partial<GlossaryTermInput>` | `GlossaryTerm` |
| DELETE | `/courses/:id/glossary/terms/:tid` | | `{ok: true, already_deleted?: boolean}` |
| GET | `/courses/:id/resources` | | `{markdown: string}` |
| PUT | `/courses/:id/resources` | `{markdown}` | `{markdown: string}` |
| DELETE | `/courses/:id/resources` | | `{ok: true, already_deleted?: boolean}` |
| GET | `/courses/:id/records` | | `{id, title, date, markdown}[]` |
| POST | `/courses/:id/records` | `{id?, title?, date?, markdown}` | `LearningRecord` |
| PUT | `/courses/:id/records/:rid` | `{title?, date?, markdown}` | `LearningRecord` |
| DELETE | `/courses/:id/records/:rid` | | `{ok: true, already_deleted?: boolean}` |
| GET | `/courses/:id/reference` | | `{slug, title, langs: Lang[]}[]` |
| POST | `/courses/:id/reference` | `{slug?, title?, lang?, markdown}` | `{slug, lang, markdown}` |
| GET | `/courses/:id/reference/:slug?lang=` | | `{slug, lang, markdown}` |
| PUT | `/courses/:id/reference/:slug` | `{new_slug?, title?, lang?, markdown}` | `{slug, lang, markdown}` |
| DELETE | `/courses/:id/reference/:slug?lang=` | | `{ok: true, already_deleted?: boolean}` |
| GET | `/courses/:id/offline` | | `{langs, lessons: {id, assets: string[]}[], references}` (what a phone saves to read the course offline: written lessons and their image files, reference sheets) |

Field notes:

- `stats.lessons_planned` is the total number of lessons in the merged
  syllabus (every status), `lessons_ready` those with a lesson file (status
  `ready`, `reading` or `done`), `lessons_done` those `done`. `concepts`,
  `due`, `mastery` (mean box / 5) and `last_score` (newest `graded`
  attempt) come from the exam bank and are 0 / absent without a bank.
- `next_lesson` is the first syllabus lesson whose status is not `done`.
- `/files` rescans first, then queues one `materials.classify` job while roles
  are still guessed, otherwise `materials.digest` jobs for PDFs with a
  `course`/`exercise`/`notes` role. Restricted, `sources` and manual-material
  courses are skipped; no PDF engine reads a file here. Automatic digest
  enqueueing skips a PDF whose newest digest job failed after the file was last
  modified; explicit `POST /digests` still retries it.
- `weak_concepts` (at most 12): concepts with a confident error, lapses
  while in box 0 or 1, or a last score under 0.8; confident errors first,
  then lowest box.
- Lessons on disk that the syllabus does not list appear in a last module
  `{id: "other", title: {en: "Other", fr: "Autres"}}`.
- `/glossary` returns `glossary.json` as stored (`{"terms": []}` if absent).
- `/records` are newest first; `date` is `""` when the record has no
  `Date:` line.

## Lessons

```ts
interface LessonDetail {
  meta: LessonMeta;              // lesson.json
  status: LessonStatus;
  content: Partial<Record<Lang, string>>;   // markdown per available language
  threads: Thread[];
  progress: LessonProgress;
  concepts: { id: string; title: Text; box?: number; due?: string }[];
  tutor?: TutorSession;          // absent: the next question starts a new session
  problems?: string[];           // validate errors: a lesson left half written
                                 // (lesson.create with repair finishes it)
}
// One agent conversation per lesson answers all its threads. The first
// question starts it (full thread.answer prompt); later ones resume it
// (`claude --resume` / `codex exec resume`, short thread.followup prompt).
// A new session starts when the provider changes, a lesson file is
// rewritten or added, after 8 questions, or when resuming fails.
// Machine-local: stored in <config>/tutor-sessions.json, not in the library.
interface TutorSession { provider: "claude" | "codex"; id: string; stamp: string;
  turns: number; started: ISO; updated: ISO }
// stamp identifies the lesson files the session read; a changed lesson
// invalidates the session and starts a new one.
interface Thread {
  id: string; kind: "ask" | "explain" | "diagram" | "example"; lang: Lang;
  anchor: { quote: string; prefix: string; suffix: string } | null;
  status: "pending" | "answered" | "error";
  messages: { role: "learner" | "tutor"; text: string; at: ISO; job?: string }[];
  created: ISO; error?: string;
}
interface LessonProgress { status: "new" | "reading" | "done"; opened?: ISO; completed?: ISO;
  quiz: Record<string, { answer: unknown; correct: boolean | null; at: ISO }> }
```

| Method | Path | Body | Returns |
|---|---|---|---|
| POST | `/courses/:id/lessons` | `{id?, title, module?, module_title?, summary?, markdown?, lang?, concepts?, minutes?}` | `LessonDetail` (creates a lesson directly and registers it in `syllabus.json`) |
| GET | `/courses/:id/lessons/:lid` | | `LessonDetail` (marks `opened`; progress `new` becomes `reading`) |
| PUT | `/courses/:id/lessons/:lid` | `{new_id?, title?, module?, summary?, markdown?, lang?, content?, concepts?, minutes?}` | `LessonDetail` (`new_id` renames the folder and rewrites references in `syllabus.json`, `skipped.json`, `glossary.json`, `bank.json`) |
| DELETE | `/courses/:id/lessons/:lid?force=` | | `{ok: true, already_deleted?: boolean}` (`409 HAS_DEPENDENTS` if referenced by glossary/bank/threads unless `force=true`; idempotent) |
| PUT | `/courses/:id/syllabus/modules/:mid` | `{title}` | `CourseDetail` |
| DELETE | `/courses/:id/syllabus/modules/:mid?force=` | | `{ok: true, already_deleted?: boolean}` (`409 HAS_DEPENDENTS` if module contains lessons unless `force=true`; idempotent) |
| GET | `/courses/:id/lessons/:lid/asset?path=` | | file under the lesson folder (`diagrams/x.svg`; `progress.json` and `threads.json` rejected with `400`) |
| GET | `/courses/:id/lessons/:lid/diagrams/:name/variants` | | `{active: string, variants: DiagramVariant[]}` (from `<name>.variants.json`, or a single `original` entry when absent) |
| POST | `/courses/:id/lessons/:lid/diagrams/:name/redraw` | `{preset: "simplify"\|"redraw_clean"\|"step_by_step"\|"custom", note?: string, lang?: Lang}` | `Job` (`diagram.redraw`; `learn` scope) |
| POST | `/courses/:id/lessons/:lid/diagrams/:name/drill` | `{mode?: "label_diagram"\|"hotspot", lang?: "fr"\|"en"\|"both"}` | `Attempt` (zero-token auto-graded drill built directly from the diagram's labels/regions; `learn` scope) |
| PUT | `/courses/:id/lessons/:lid/diagrams/:name/active` | `{variant: string}` | `{active: string, variants: DiagramVariant[]}` (`learn` scope) |
| DELETE | `/courses/:id/lessons/:lid/diagrams/:name/variants/:vid` | | `{active: string, variants: DiagramVariant[]}` (`learn` scope; `original` cannot be deleted) |
| PUT | `/courses/:id/diagrams/cache` | `{scope: "lesson"\|"exam", lesson?: string, name: string, svg: string}` | `{ok: true, path: string}` (study/owner scope; caches a rendered `<name>.svg` snapshot on disk for print and `.carrel` export) |
| PUT | `/courses/:id/lessons/:lid/progress` | `{status?, quiz?: {qid: {answer, correct}}}` | `LessonProgress` |
| PUT | `/courses/:id/skipped` | `{lessons: string[], skip: boolean}` | `{skipped: string[]}` (syllabus lesson ids; unknown ids are a 400) |
| POST | `/courses/:id/lessons/:lid/threads` | `{kind, lang, anchor, text}` | `Thread` (status `pending`; starts `thread.answer`) |
| PUT | `/courses/:id/lessons/:lid/threads/:tid` | `{text, message_index?}` | `Thread` (edits a learner message in place) |
| POST | `/courses/:id/lessons/:lid/threads/:tid/messages` | `{text}` | `Thread` (starts `thread.answer`) |
| DELETE | `/courses/:id/lessons/:lid/threads/:tid` | | `{ok: true, already_deleted?: boolean}` |
| DELETE | `/courses/:id/lessons/:lid/tutor` | | `{ok: true}` (forgets the tutor session; threads stay) |

Rust port status: sessions persist in `<config>/tutor-sessions.json`, are shown
on lesson detail when fresh, and the reset route forgets one session and emits
`changed(what: "threads")`. An offline `thread.answer` job appends the tutor
reply to `threads.json`, sets the thread to `answered` (or `error` with the
provider error on failure) and writes a local tutor session keyed by the job id.
A whole-line `NEED: <words>` reply gets one bounded
retry: the cached index is ranked with lessons loaded, then only page hits are
kept (course and exercise pages weigh 1.0, notes 0.6) and glossary expansion is
skipped, adding Go's cited page blocks up to 14 KB, or the no-course-page prompt
when nothing matches. `MISCONCEPTION <concept>: <text>` lines are
stripped from the answer and appended to the exam bank, publishing an extra
`changed(what: "exam")`. Local `thread.followup` prompt/context helpers,
resumed-job hand-off notes and a per-lesson tutor lock are ported. Production
`CliProvider` starts and resumes real provider sessions through the detected
CLI; the offline test provider only simulates them.

The same cached index backs two CLI commands. The NEED retry ranks that index
(lessons loaded), keeps only page hits and skips glossary expansion, so its
prompt shape is unchanged.

| Command | Contract |
|---|---|
| `carrel-rs search <course> <query> [--k N] [--lessons]` | `k` defaults to 5; page hits print `{file} p. {page} ({score:.2})`, lesson hits print `lesson {id} ({lang}) {heading:?} ({score:.2})`, each followed by `  {snippet}` (whitespace collapsed, first 300 runes, `...` when cut); no hits prints `no match`, exit 0. |
| `carrel-rs pages <course> <file.pdf> <from>[-<to>]` | `study/digest/<file>.md` sections for the inclusive range, plus one newline, exit 0; a bad range prints `bad page range ...`, exit 2; missing digest or pages prints `no digest pages for ...`, exit 1. |
| `carrel-rs recompute <course>` | Rebuilds `study/exam/progress.json` from every non-`in_progress` attempt and prints `<n> concepts with history`, exit 0; path/read/write errors print to stdout and exit 1. |
| `carrel-rs pending <course>` | Prints 2-space-indented JSON with a trailing newline for every `submitted` attempt, including attempts with no pending items (`items: []`); empty output is `[]`. Items are `!item_done || contest.resolution == ""`, with raw prompt/options/key/rubric/model_answer keys, `diagram_source` from `.d2`/`.fig.json`/`.puml` capped at 8 KiB, and deliberate grading secrets. |
| `carrel-rs grade <course> <attempt> <grades.json>` | Validates all item/answer/award/rubric keys before writing, then applies manual grades, misconceptions and progress. A missing grades file counts as no grades. Success prints `%s: %s, %.2f/20, pending %d`; skipped items add one `not graded: [1 2]` line (space-separated ids) and exit 1. Runtime errors print to stdout and exit 1. |
| `carrel-rs glossary add <course> <file>` / `carrel-rs bank add <course> <file>` | Merge `terms`/`concepts` into the study files, keeping key order, rejecting duplicate ids, stamping entries and rolling back if course validation fails; `bank add` also adds a topic for each syllabus module that has none; `-` reads stdin. Success prints `merged <n> <kind> item(s)`. |
| `carrel-rs version` (`--version`, `-v`) | Prints the [build version](engineering-guide.md#build-variants) to stdout with a trailing newline and exits 0; aliases are only recognised as the first argument, like Go. |

`carrel-rs pending` always serializes `sources` as `[]`; Go leaves it `null`
for older attempts whose item sources are absent. That wire difference is
deliberate.

All course commands accept a course folder or its `study/` folder. For the two
retrieval commands, a course marked `restricted` in `study/course.json` or in
the parent library's `carrel.json` `restricted_folders` (case-insensitive) is
refused before any digest, lesson or glossary file is read: `{base} is a restricted course: search
and pages do not read it`, exit 1. Clap replaces Go's interleaved flag parser
and usage/error text for bad arguments; that exact text is a gap.

External tools: `.d2` rendering needs `d2` on `PATH` (or `CARREL_D2_BIN`),
PDF text/page reads and crops use in-process PDFium when its native library
loads; otherwise they need `CARREL_PDFIUM` or Poppler's
`pdfinfo`/`pdftotext`/`pdftoppm` (or `mutool`). Tailscale status detection
uses the `tailscale` CLI when installed, optional practical exam execution
uses `kiri`/`podman`/`docker`, and agent jobs use the selected CLI (`claude`,
`codex`, `opencode`) or the direct `"http"` endpoint. These tools are optional
at boot; offline routes and contract tests do not require them.

## Exam

Same behaviour as the v1 exam app (`_exam/exam.py`), under
`/courses/:id/exam`. Types follow the attempt format in `docs/design.md`.

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/courses/:id/exam/summary` | | `ExamSummary` (v1 `summary` + concept `lessons`) |
| GET | `/courses/:id/exam/asset?path=` | | file under `study/exam/diagrams/` (`learn-read` scope; e.g. `path=diagrams/x.svg`) |
| POST | `/courses/:id/exam/attempts` | `{count?, minutes?, topics?, concepts?, mode?: "screen"\|"paper", kind?: "exam"\|"relearn"\|"lesson", from?, lang?: "fr"\|"en"\|"both"}` | `Attempt` (public view) |
| GET | `/courses/:id/exam/attempts/:aid` | | `Attempt` (keys, rubric, `tests`, `matcher` stripped via `AttemptStatus` allowlist while not finished) |
| PUT | `/courses/:id/exam/attempts/:aid` | `{items: {n, answer}[]}` | `Attempt` (saves in-progress draft answers server-side) |
| DELETE | `/courses/:id/exam/attempts/:aid?force=` | | `{ok: true, already_deleted?: boolean}` (removes attempt + scans + recomputes progress; `409 HAS_DEPENDENTS` if grading active unless `force=true`; idempotent) |
| POST | `.../attempts/:aid/start` | | `Attempt` |
| POST | `.../attempts/:aid/run` | `{n: number, code: string}` | `ExecResult` (owner localhost-only; requires `settings.practical_runner_enabled: true`; executes ONLY public `q.sample_tests` in hardened ephemeral OCI container; `503 SANDBOX_UNAVAILABLE` if runtime/image absent) |
| POST | `.../attempts/:aid/submit` | `{items: {n, answer}[]}` | `Attempt` (runs hidden `q.tests` post-submit into `item.auto` + `item.exec` when enabled; queues `exam.grade` if rubric pending and `auto_grade`) |
| POST | `.../attempts/:aid/abandon` | | `{ok}` |
| POST | `.../attempts/:aid/contest` | `{n, note}` | `Attempt` (+ `exam.grade` job) |
| GET | `.../attempts/:aid/scans` | | `{files: string[]}` |
| POST | `.../attempts/:aid/scans` | multipart `files[]` | `{files: string[]}` |
| DELETE | `.../attempts/:aid/scans/:file` | | `{ok: true, already_deleted?: boolean}` |
| POST | `.../attempts/:aid/grade` | | `Job` |
| GET | `/courses/:id/exam/export` | | export bundle (excludes `in_progress` attempts) |
| POST | `/courses/:id/exam/import` | export bundle | `{added}` |

`kind: "lesson"` with `concepts` builds an exam on exactly those concepts (a
"test me on this lesson" check). `lang` selects the display language;
`both` shows both versions of each text.

Types (the v1 attempt format of `_exam/SPEC.md`, with `Text` fields):

```ts
type Format = "mcq" | "multi" | "pick_false" | "justify_options" | "order"
            | "short" | "open" | "exercise" | "spot_error" | "label_diagram" | "hotspot";
interface DiagramRef {
  src: string;                       // "exam/diagrams/<name>" or "lesson:<lesson-id>/<name>"
  caption?: Text;
  mask?: string[];                   // label IDs hidden as numbered pins 1..N (or ["*"] to hide all)
  highlight?: string[];              // region IDs emphasized in the stimulus
}
interface Question {                 // a bank variant, copied into the attempt
  id: string; format: Format; level?: 1 | 2 | 3; minutes?: number;
  prompt: Text; options?: Text[]; targets?: string[]; choice_points?: number;
  diagram?: DiagramRef;
  // hidden while the attempt is in_progress:
  solution_diagram?: DiagramRef;
  key?: number | number[] | boolean[] | string;
  rubric?: { id: string; pts: number; point: Text }[];
  model_answer?: Text; explanation?: Text;
  has_text?: boolean;                // only while in_progress: true when the item has an open part
}
interface Answer { choice?: number | number[] | boolean[]; region?: string; text?: string;
  confidence?: "sure" | "unsure" | "guess"; time_ms?: number }
interface AttemptItem {
  n: number; concept: string; concept_title: Text; topic: string; variant: string;
  points: number;
  sources: string[];                 // [] while in_progress
  q: Question;
  answer: Answer | null;
  auto: { pts: number; max: number } | null;       // closed part, auto-graded
  grading: null | { status: "pending" | "graded" | "error"; pts?: number; max?: number;
    points?: { id: string; award: 0 | 0.5 | 1; evidence: string; comment: string }[];
    feedback?: string; grader?: string; graded_at?: ISO; error?: string };
  contest?: { note: string; at: ISO; resolution?: string };
}
interface Attempt {
  id: string; course: string; mode: "screen" | "paper"; kind: "exam" | "relearn" | "lesson";
  status: "in_progress" | "submitted" | "graded";
  created: ISO; started: ISO | null; finished: ISO | null; limit_min: number;
  bank_version: unknown; lang: "fr" | "en" | "both";
  needs_transcription?: boolean;     // paper attempts until the scans are transcribed
  items: AttemptItem[];
  score?: { pts: number; max: number; on20: number; pending_items: number };
}
interface ExamSummary {
  course: string;
  topics: { id: string; title: Text; concepts: number; mastery: number; seen: number; due: number }[];
  concepts: { id: string; title: Text; topic: string; variants: number;
    box?: number; lapses?: number; seen?: number; confident_error?: boolean; due?: string; // absent if never seen
    last_r: number | null; lessons: string[] }[];
  attempts: { id: string; created: ISO; kind: string; mode: string; lang?: string; status: string;
    items: number; limit_min: number; duration_min: number | null; score: Attempt["score"] | null }[];  // newest first
  calibration: Partial<Record<"sure" | "unsure" | "guess", { n: number; mean: number }>>;
  due: number; new: number; total: number;
}
interface ExamExport { course: string; exported: ISO; progress: unknown; attempts: Attempt[] } // attempts excludes in_progress: their answers would leak mid-exam; export after submitting
```

Notes:

- Without a bank, `/exam/summary` returns an empty summary (`total: 0`),
  and creating an attempt returns `400`.
- A contested item with no `resolution` yet keeps the attempt `submitted`
  until the grader answers. Items the grader failed on (invalid output, job
  failed) get `grading.status: "error"`; `POST .../grade` retries them.
- `.../grade` and the automatic grading return the already running grade
  job of that attempt instead of starting a second one. When rubric items still
  need provider grading, `.../grade` returns 400 with `{"error": ...}` and the
  queued job remains for retry.
- Scans accept the multipart field `files[]` (or `files`); `files[]` parts are
  grouped before `files` regardless of wire order, names are sanitised and
  de-duplicated, and unnamed files get `scan-1`, `scan-2`, ...
- `/exam/export` only includes attempts that are not `in_progress`. An
  in-progress attempt still carries its items with answers, so exporting it
  would leak the answers mid-exam; export after submitting (round-trip
  import of submitted/graded attempts is unaffected).

## Scenarios & Workspaces

Approach F hybrid interview coding/debugging workspaces (`src/api/scenarios.rs`,
`src/scenario/`, `src/workspace/`). Every route below resolves to `Scope::Owner`
in `src/api/listener.rs`; paired LAN devices receive `403 FORBIDDEN`.
Workspaces are materialized outside the library and `study/` under
`<config_dir>/carrel-workspaces/<session_id>/` (with `private/` never read,
mounted, or served). No container is spawned automatically.

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/workspace/editors` | | `{editors: InstalledEditor[]}` (library-free; detects installed local editors on `PATH`) |
| GET | `/courses/:id/scenarios` | | `ScenarioSummary[]` (`[]` when `study/scenarios/` does not exist) |
| GET | `/courses/:id/scenarios/:sid` | | `ScenarioPublicView` (public manifest/ticket only; never reads `private/`) |
| POST | `/courses/:id/scenarios/:sid/workspace` | `{session_id?: string, write_devcontainer?: boolean, host_port?: number}` | `{session_id, path, preview_url, attach_command, dev_args, editors, devcontainer_written}` (materializes public files outside `study/`; writes `.devcontainer/devcontainer.json` using `sandbox::find_preset` when requested; returns loopback `127.0.0.1` preview URL) |
| POST | `/courses/:id/scenarios/:sid/workspace/open` | `{session_id: string, editor: string}` | resolves `editor` against `detect_installed_editors()` (never arbitrary commands) and spawns argv directly with null stdio |
| POST | `/courses/:id/scenarios/:sid/workspace/diff` | `{session_id: string}` | `WorkspaceDiff` (`{added, modified, deleted, summary, truncated}`) between `<scenario>/repo` and `<workspace>/repo` |

`id`, `sid`, and `session_id` are validated via `fsutil::valid_name` +
`safe_join` with symlink checks (`400` on traversal or symlink escapes). See
[formats.md](formats.md#scenarios-studyscenariosid) for the on-disk layout and
`oracle.patch` / secret-stripping rules.

## Jobs

```ts
type JobType = "course.plan" | "lesson.create" | "lesson.translate" | "thread.answer"
             | "diagram.redraw" | "bank.build" | "bank.extend" | "exam.grade"
             | "reference.create" | "resources.find" | "materials.classify"
             | "materials.digest" | "text.polish" | "icon.generate"
             | "tools.d2" | "tools.plantuml" | "tools.pdf" | "tools.opencode"; // tools.* not accepted by POST /jobs
interface Job {
  id: string; type: JobType; course: string; params: Record<string, unknown>;
  title: string;                 // human label, e.g. "Writing lesson: Two-phase commit"
  status: "queued" | "running" | "done" | "failed" | "cancelled";
  created: ISO; started?: ISO; finished?: ISO;
  provider: string; model: string; // the AI that ran it: updated when a fallback took over
  result?: { summary: string; changed: string[] };
  error?: string;
  usage?: JobUsage;              // tokens and cost of all its AI runs, failed runs included
  usage_by_provider?: Record<string, JobUsage>; // the same, split by the AI that made each run
  usage_by_model?: Record<string, JobUsage>;     // the same, split by model id the CLI actually ran
  log?: JobLogEntry[];           // omitted in GET /jobs; merged live buffer in GET /jobs/:jid
}
type ActivityDetail =
  | { activity: "thinking"; delta: boolean; duration_ms?: number }
  | { activity: "text"; delta: boolean }
  | { activity: "tool"; call_id: string; name: string; phase: string; target?: string;
      exit_code?: number; duration_ms?: number; preview?: string; parent_call_id?: string }
  | { activity: "file_changed"; path: string; action: string; target_ref?: string }
  | { activity: "substep"; label: string; checklist?: { text: string; status: string }[] }
  | { activity: "failover"; from_provider: string; to_provider: string; to_model: string; reason: string };
interface JobLogEntry { t: ISO; kind: "text" | "tool" | "error" | "info"; text: string } & Partial<ActivityDetail>
interface LiveUsage { input_tokens: number; output_tokens: number; cache_read_tokens: number; elapsed_ms: number }
interface JobUsage {
  input_tokens: number; output_tokens: number;
  cache_read_tokens?: number; cache_write_tokens?: number; cached_output?: number;
  turns?: number; llm_trips?: number; tool_calls?: number; duration_ms?: number;
  cost_usd?: number; cost_estimated?: boolean;              // omitted when 0/false
  diagrams_rendered?: number; diagrams_redrawn?: number; lessons_in_syllabus?: number;
  jobs?: number;                 // only in GET /usage and analytics: how many runs are counted
}
```

`usage` is recorded for every AI that reports token counts or a cost: Claude,
Codex, OpenCode, and direct `"http"` endpoints (`stream_options.include_usage`).
Cached thinking/reasoning tokens are in `cached_output`; `llm_trips` is the
number of model round-trips and `tool_calls` counts distinct tool uses.
`cost_usd` is the reported cost when present, otherwise a local estimate
(`cost_estimated: true`).

| Method | Path | Body | Returns |
|---|---|---|---|
| POST | `/jobs` | `{type, course, params}` | `Job` |
| GET | `/jobs?course=` | | `Job[]` (newest first, last 100) |
| DELETE | `/jobs` | | `{ok: true, removed: number}` (clears all finished jobs; active jobs stay) |
| GET | `/jobs/:jid` | | `Job` with `log` |
| DELETE | `/jobs/:jid?force=` | | `{ok: true, already_deleted?: boolean}` (`409 HAS_DEPENDENTS` if active unless `force=true`; idempotent) |
| POST | `/jobs/:jid/cancel` | | `Job` |
| POST | `/jobs/:jid/resume` | `{provider?, model?}` | `Job` (a new job; see below) |
| GET | `/usage?course=` | | `{total, by_course, by_provider, by_type}`: `JobUsage` sums over every job in the app's job list that has `usage` (the jobs kept on disk and those run since start); `course` limits it to one course. `by_course`, `by_provider` and `by_type` map a course id, an AI id and a job type to a `JobUsage`. A job that ran on two AIs counts once in each. `jobs` on each entry is the number of jobs counted |
| GET | `/analytics?course=&category=&task=&provider=&model=&from=&to=&bucket=&group_by=` | | Persistent usage/cost report. Every filter is optional; `from`/`to` are `YYYY-MM-DD` and compare against the event timestamp; `bucket` is `run`, `day` (default) or `week`; `group_by` is `category` (default), `provider`, `model`, `course` or `token`. Returns `{generated_at, group_by, prompt_cache_hit_ratio, totals, prev_totals?, by_category, by_task, by_model, by_provider, by_course, by_status, by_tier, daily_activity, series, events, facets}`. `totals` and each `by_*` entry are the usage shape above plus derived `total_tokens` (`input + output + cache_read + cached_output`; `cache_write` is tracked separately), `prompt_tokens` (`input + cache_read + cache_write`), `duration_min`, `avg_duration_ms`, `avg_cost_usd`, `avg_tokens`, `cache_hit_ratio`, `prompt_cache_hit_ratio` (`cache_read / prompt_tokens` or `null`) and `status_counts` (`{done, failed, cancelled}`). `prev_totals` is the equal-length preceding window when both valid `from` and `to` (`to >= from`) are supplied. `daily_activity` aggregates per day independent of `bucket`. `series` is one `AnalyticsBucket` per time bucket and `group_by` key (non-grouping dimension fields are set only when uniform across events in the bucket; `run` omits `category`); `events` are the last 500 recorded runs; `facets` lists the distinct courses, tasks, categories, providers and models. Optional `usage_by_provider` / `usage_by_model` maps are persisted on new events when present. LAN scope: `Read` |
| GET | `/learning-analytics?course=&days=` | | Read-only cross-course FSRS & study analytics across non-restricted courses (or the single non-restricted `course`). `days` defaults to `90` (clamped `7..=365`). Never parses or emits exam secrets (`key`, `rubric`, `model_answer`, `explanation`, `solution_diagram`, `oracle`, `tests`, `matcher`). Skips `restricted` courses during aggregation and returns `403 FORBIDDEN` if `?course=<restricted>` is requested (unknown course -> `404`). Returns `{generated_at, days, overview, forecast, stability_bins, difficulty_bins, calibration, attempts, activity, weak_concepts, courses}` where `overview` has `{due_today, overdue, new_cards, mature_cards, total_concepts, mean_retrievability, median_stability, active_streak_days, lessons_done, lessons_total, attempts_finished, mean_score_on20}`, `forecast` has 30 days (`{date, due, overdue}` with overdue on day 0), `stability_bins` (`<1d`..`90d+`) and `difficulty_bins` (`1–2`..`8–10`) are `{label, count}[]`, `calibration` normalizes confidence into `{guess?, unsure?, sure?}`, `attempts` lists graded attempt score trajectories, `activity` has `days` rows of `{date, reviews, lessons_opened, lessons_completed, quiz_answers, total}`, `weak_concepts` returns top 12 risk-ranked concepts, and `courses` lists selectable non-restricted `{id, title}` entries. Needs an open library (not `library_free`). LAN scope: `Read` |
| GET | `/study-days` | | Rewards, LAN read. Returns `{streak, days: [{date, count}]}` for seven UTC days through today. Counts saved quiz responses once per question per day, completed lessons and concept reviews. Skips restricted courses and opens. Yesterday’s streak lasts through today. |
| GET | `/changelog` | | `{version, markdown}` with embedded release notes and [development entries](engineering-guide.md#build-variants) |
| GET | `/report?job=` | | `{to, tag, details}`: a problem report or idea email for the UI to open in the learner's mail app; `details` (version, system, AIs, the job's error and last tool steps) has home and library paths, user names in paths and email addresses removed |

Job params:

| Type | Params |
|---|---|
| `course.plan` | `{}` or `{instructions: string}` |
| `lesson.create` | `{lesson?: string /*planned id*/, topic?: string, focus_concepts?: string[], instructions?: string, repair?: boolean}` (`repair` with `lesson`: finish a lesson left half written, keeping what is correct) |
| `lesson.translate` | `{lesson: string, to: Lang}` |
| `thread.answer` | `{lesson: string, thread: string}` (started by the threads endpoints) |
| `diagram.redraw` | `{lesson: string, diagram: string, preset: "simplify"\|"redraw_clean"\|"step_by_step"\|"custom", note?: string, lang?: Lang}` (started by `POST .../diagrams/:name/redraw`) |
| `bank.build` | `{module?: string, lesson?: string}` |
| `bank.extend` | `{}` |
| `exam.grade` | `{attempt: string}` |
| `reference.create` | `{topic: string}` |
| `resources.find` | `{}` |

Any agent job also accepts `attach: string[]` (paths relative to the course
folder). `result.changed` lists the study files the job added, changed or
removed, relative to `study/` (for example `lessons/0004-x/lesson.en.md`), also
when the job failed. It compares the folder before and after the run and leaves
out files only the app writes (threads, progress, attempts). Files the agent
reported writing come first; the rest can include those of a job that ran at the
same time in the same course.
The agent is told to run `carrel validate` itself; the server does not check the
files again when the job ends. Jobs that were
`queued` or `running` when the app stopped are `failed` with
`error: "app restarted"`.

`POST /jobs/:jid/resume` runs a `failed` or `cancelled` AI task again as a
new job with the same type and params plus `resume_of: <jid>`; only agent job
types can be resumed. `provider` and `model` pick the AI (`""` = the settings;
`model` `""` = that provider's model for the task's size). Blank fields fall
back to the settings' tier routing and Codex effort. The new run's prompt gets
a hand-off of the failed one: its error, its last 25 steps and the study files
it changed. A `lesson.create` resumed after it had written a lesson gets
`lesson` and `repair: true`, so it finishes that lesson instead of starting the
next one. A resumed `thread.answer`
puts its thread back to `pending` and publishes `changed(what: "threads")`;
a resumed `exam.grade` returns the active grade job for the same attempt
instead of starting another. From a device, only the job types it may start
can be resumed.

## Chat

- `POST /courses/:id/files` (`Scope::Owner`, `multipart/form-data`, `64 MiB` limit):
  uploads `files[]` (or `files`) into the course root (or optional safe
  single-segment `folder`, blocking `study/` and dotfiles), auto-suffixes
  collisions without overwriting, optionally sets `materials.json` `role`
  (`course` | `exercise` | `notes`), publishes SSE `changed` (`what:
  "materials"`), and returns `{ files: [{ path, size }] }`.
- `POST /chat/turn` (`Scope::Study`, `64 KiB` body limit) streams an assistant
turn as SSE (`text/event-stream`). An empty `messages` list returns `400` before provider dispatch. Events include `thinking`, `activity`,
`delta`, `tool_call`, `usage`, `session`, `done`, `error`.

- `thinking` carries `{text, delta, duration_ms}` from OpenAI-compatible
  `reasoning_content`/`reasoning` deltas and CLI thinking logs.
- `activity` carries `{kind, text, phase}` from live CLI progress logs
  (`substep`, `failover`, `tool`, `file`, `session`).
- The CLI response schema encodes tool arguments as a JSON string containing an
  object. Carrel decodes it before emitting `tool_call`; its SSE arguments
  remain a JSON object. The CLI parser also accepts providers that return the
  object directly.
- `session` carries `{provider, session_id, resumed}` when a resumable CLI
  session succeeds, or `{provider, session_id: null, reset: true}` immediately
  before an `error` with `code: "session_stale"`.
- Optional request fields `thread_id`, `session_id`, `resume`, and
  `full_messages` enable per-`(owner, thread_id, provider)` resumable CLI
  sessions (omitting `thread_id` stays stateless). `thread_id` is validated
  with `fsutil::valid_name`; `session_id` rejects leading `-`, spaces, or
  non-`[A-Za-z0-9_.:-]` bytes (`400`). Concurrent turns on the same
  `(owner, thread_id, provider)` return `409 Conflict`. Paired LAN devices
  (`Scope::Study`) may only resume session ids bound server-side to their own
  device id; unowned ids are ignored and a fresh session starts instead.
  `kiro` stays stateless (its stream parser emits no session id).
- `DELETE /chat/threads/:id` (`Scope::Study`) clears in-memory session bindings
  and removes `<config>/runtime/chat/<owner>/<id>/` (`409` while a turn on that
  thread is running).
- Client messages may not pass the `system` role (the server owns the system
  prompt from `agent/app.chat.md`).
- Tool definitions are filtered against the static 17-tool `ALLOWED_TOOLS`
  allowlist in `src/api/chat.rs`: `navigate`, `inspect_app`, `inspect_course`,
  `search_course`, `inspect_usage`, `inspect_jobs`, `update_settings`,
  `set_lesson_state`, `set_file_role`, `create_course`, `update_course`,
  `manage_syllabus`, `manage_study_items`, `start_exam`, `run_ai_job`,
  `delete_entity`, `ui_control`.
- When `"http"` is configured, streams directly via `src/agent/http.rs`.
  Otherwise falls back to `claude --tools ""` or the configured CLI executed
  inside an isolated empty directory (`<config>/runtime/chat/<owner>/<thread_id>/`
  when resumable, ephemeral tempdir otherwise) with a fresh per-turn `work_dir`
  for `prompt.md`/`schema.json`/`last-message.txt`. Resumed turns always append
  a fresh `<carrel_context>` block and retry once fresh when the CLI reports a
  stale session or mid-session model-change rejection (`full_messages` retries
  in-process; otherwise the server emits `code: "session_stale"` for the client
  to retry). Dropping the SSE response immediately cancels the CLI subprocess.

## Events (Server-Sent Events)

`GET /events` (`EventHub` capacity `1024`) streams:

```ts
type Event =
  | { type: "job"; job: Job }                                      // created or status changed
  | { type: "job.log"; id: string; entry: JobLogEntry }            // includes optional ActivityDetail fields
  | { type: "job.usage"; id: string; usage: LiveUsage }            // live token & elapsed counter
  | { type: "resync" }                                             // emitted when a slow subscriber lags
  | { type: "changed"; course?: string; what: "course" | "syllabus" | "lesson" | "threads" | "exam" | "glossary" | "devices" | "materials" | "library" | "settings" | "jobs"; id?: string };
```

The frontend refetches affected state on `changed` and `resync`. Every 20 s,
the server emits a named heartbeat frame (`event: ping\ndata: {}\n\n`) so
`EventSource` resets its watchdog without reconnect storms. For
`what: "lesson"` and `what: "threads"`, `id` is the lesson id.

## Packages (`.carrel`)

Export and import are owner routes: a paired phone gets `403`. The file
format is in `formats.md`, section "`.carrel` packages".

The two upload routes accept `application/zip`, `application/octet-stream`,
`multipart/form-data`, or no `Content-Type` (browsers send none for an
unknown extension). That replaces the JSON rule above for these two routes
only. Other content types get `415`.

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/courses/:id/export?kind=course\|lesson\|exam&lesson=:lid` | | the package. `Content-Type: application/zip`, `Content-Disposition: attachment; filename=...` named `<course title>[ - <lesson id>].carrel` |
| GET | `/courses/:id/export/notebook?format=txt\|md` | | single-file Gemini Notebook (NotebookLM) context dump (`Scope::Owner`). Defaults to `format=txt` (`text/plain; charset=utf-8`, `<safe-id>-notebooklm.txt`); `format=md` serves `text/markdown; charset=utf-8` (`<safe-id>-notebooklm.md`). Tags every section with trust tiers (`TIER 1` sources/syllabus/glossary/digests/lessons/references, `TIER 1B` generated assessment bank, `TIER 2` notes/records, `TIER 3` learner work/attempts/threads). Excludes `in_progress` exam attempts and redacts exam bank answer keys/rubrics/model answers/explanations/solution diagrams/matchers/tests/oracles while an attempt is `in_progress`. Refuses restricted courses with `403 FORBIDDEN`. |
| POST | `/import/inspect` | the file as the raw body, or as multipart field `file` | `Inspected` |
| POST | `/import?target=&name=&overwrite=` | the file as the raw body, or as multipart field `file`. With multipart, the form fields `target`, `name` and `overwrite` also work | `ImportResult` |
| GET | `/imports/pending` | | `PendingPackage[]` |
| POST | `/imports/pending/import` | `{path, target?, name?, overwrite?}` | `ImportResult` with `marked` |
| DELETE | `/imports/pending?path=` | | `{ok: true, already_deleted?: boolean}` (removes a pending `.carrel` file; idempotent) |

`target` is `new` (a new course folder) or the folder name of a course.
`overwrite` is `1` or `true`. An upload is limited to 300 MB. Both raw bodies
and multipart file parts over 1 MiB spill to owner-only temp files (removed
when the request ends) and stream directly through `Read + Seek` without
reloading into RAM; repeated `target`/`name`/`overwrite` fields use the first
value.

```ts
interface Inspected {
  manifest: Manifest;                  // formats.md, "Manifest"
  targets: ImportTarget[];             // every place in the library, with a verdict
}
interface ImportTarget {
  target: string;                      // send this as `target`
  name?: string;                       // "new": the folder a new course gets
  possible: boolean;
  reason?: string;                     // why not possible, or the new id of a renamed lesson
  lesson?: string;                     // lesson packages: the id it would get there
}
interface ImportResult {
  course: string;                      // folder name of the course
  kind: "course" | "lesson" | "exam";
  created: boolean;                    // a new course folder was made
  lesson?: string;                     // lesson packages: the id after import
  renamed_from?: string;               // the id in the package, when it was renamed
  module?: string;                     // lesson packages: the syllabus module
  module_added?: boolean;
  added: { terms: number; concepts: number; topics: number };
  missing_pdfs: { path: string; sha256: string; pages: number }[];
  found_pdfs: { path: string; sha256: string; found_at: string }[];
  validation: { errors: string[]; warnings: string[] };   // the `carrel validate` checks
  marked?: string;                     // pending imports: the renamed file, relative to the library
}
interface PendingPackage {
  path: string;                        // relative to the library root; send it to /imports/pending/import
  name: string;
  size: number;
  kind?: "course" | "lesson" | "exam";
  title?: string;                      // course title
  lesson?: string;
  created?: string;
  carrel_version?: string;
  error?: string;                      // set when the file is not a valid package
}
```

A course package into a restricted folder keeps that folder restricted even
if the package says otherwise; `course.json` is written last so a partial
import never makes a plain folder look like a course. `module_added` is
omitted when false.

Example, a lesson package into an existing course whose lesson id is taken:

```
POST /api/import?target=GDGE   Content-Type: application/zip   (body: the .carrel file)
200 {"course":"GDGE","kind":"lesson","created":false,"lesson":"0001-data-at-scale-shared",
     "renamed_from":"0001-data-at-scale","module":"design",
     "added":{"terms":0,"concepts":0,"topics":0},"missing_pdfs":[],"found_pdfs":[],
     "validation":{"errors":[],"warnings":[]}}
```

Errors: `400` for a bad package (`bad package: ...`: not a zip, a failed check
or an unsupported `format`) and for a bad request (`bad request: ...`: a
target that is not a folder or course, a lesson into `new`, a restricted
target, a pending path that is not a package). `404` for an unknown course,
lesson or file. `409` for no library open, and for a course package whose
target is already a course
(`conflict: ...`). `413` when the upload is over 300 MB. `415` for a wrong
`Content-Type`.

The import sends `changed` events on the stream (see Events), so the open
views reload:

- course package: `course`.
- lesson package: `syllabus`, `lesson` (with the new id), and `glossary` when
  terms were added, and `exam` when concepts or topics were added.
- exam package: `exam`.

A failed import can leave some of its files written, and the response then
carries the error. A retry of a lesson package finds the lesson folder and
imports under `<id>-shared`. Pass `overwrite=1` to replace the partial lesson
instead.
