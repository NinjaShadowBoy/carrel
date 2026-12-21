// Types shared with the Go backend (internal/model).
// Copied from docs/api.md and docs/formats.md. When they disagree with the
// backend, docs/api.md wins. Request bodies that api.md gives only inline
// (NewAttempt, SubmitBody, NewThread, ...) are spelled out here.

// ---------------------------------------------------------------- shared (formats.md)

export type Lang = 'fr' | 'en'
/** A user-visible string. A plain string is in the course's primary language. */
export type Text = string | Partial<Record<Lang, string>>
/** RFC 3339 with offset, e.g. "2026-11-14T13:02:47+01:00" */
export type ISO = string

// ---------------------------------------------------------------- app

export interface DetectedRuntime {
  name: string
  context?: string | null
  daemon_running: boolean
  error?: string | null
}
export interface PresetInfo {
  id: string
  label: string
  image: string
  approx_mb: number
  tier: number
  cached: boolean
  memory_mb: number
  timeout_secs: number
  shared_with?: string | null
  note?: string | null
}
export type SandboxReason = 'ready' | 'not_installed' | 'daemon_stopped' | 'permission_denied' | 'no_images_cached' | 'error'
export interface SandboxStatus {
  available: boolean
  runtime: string | null
  context?: string | null
  daemon_running: boolean
  os?: 'linux' | 'macos' | 'windows' | 'other'
  reason?: SandboxReason
  error_detail?: string | null
  cached_presets: string[]
  presets: string[]
  detected_runtimes?: DetectedRuntime[]
  preset_details?: PresetInfo[]
}

export interface AppInfo {
  version: string
  library: { path: string; name: string } | null // null on first run
  library_status?: 'ok' | 'none' | 'unavailable'
  recent_libraries: string[]
  settings: Settings
  providers: ProviderInfo[]
  tools?: {
    d2: { installed: boolean; managed?: boolean; version?: string; path?: string }
    pdf: { installed: boolean; backend?: string; managed?: boolean; version?: string; auto_installable?: boolean; hint?: string }
    sandbox?: SandboxStatus
  }
  routing?: RoutingInfo
  /** only on a paired device (the phone listener); absent on the PC */
  device?: DeviceInfo
}

// ---------------------------------------------------------------- phone access
/** GET /courses/:id/offline: what a phone saves to read the course offline */
export interface OfflineManifest {
  langs: Lang[]
  lessons: { id: string; assets: string[] }[]
  references: ReferenceEntry[]
}
export type DeviceScope = 'read' | 'study'
export interface DeviceInfo {
  id: string
  name: string
  scope: DeviceScope
  created: string
  last_seen: string
  last_ip?: string
  user_agent?: string
}
export interface RemoteAddress {
  url: string
  ip: string
  interface: string
  kind: 'tailscale-https' | 'lan' | 'tailscale' | 'virtual' | 'name'
}
export interface TailscalePeer {
  name: string
  os: string
  online: boolean
}
export interface TailscaleInfo {
  installed: boolean
  running: boolean
  /** BackendState: NeedsLogin, Stopped, Running... */
  state?: string
  /** login of the signed-in account: sign in the phone with the same */
  account?: string
  /** the Android and iOS devices of the tailnet */
  phones: TailscalePeer[]
  dns_name?: string
  /** tailscale serve forwards https://dns_name/ to the phone port */
  serving: boolean
  url?: string
  /** the command that sets up serving (the learner runs it) */
  command?: string
}
export interface RemoteStatus {
  enabled: boolean
  running: boolean
  port: number
  /** saved: listen on 127.0.0.1 only (Tailscale only) */
  local_only: boolean
  /** the listener accepts home-network connections */
  lan: boolean
  error?: string
  hosts: string[]
  addresses: RemoteAddress[]
  tailscale: TailscaleInfo
  devices: DeviceInfo[]
}
export interface Pairing {
  code: string
  scope: DeviceScope
  expires: string
}
/** Runtime mirror of the Rust `model::PROVIDER_IDS` registry. */
export const PROVIDER_IDS = [
  'claude',
  'codex',
  'antigravity',
  'copilot',
  'cursor',
  'kiro',
  'cline',
  'opencode',
  'kilo',
  'qwen',
  'aider',
  'goose',
  'crush',
  'amp',
  'deepseek',
  'hermes',
  'pi',
  'grok',
  'http',
] as const
export type ProviderId = (typeof PROVIDER_IDS)[number]
export type Tier = 'fast' | 'balanced' | 'deep'
/** One step in a tier's ordered provider/model fallback chain (docs/provider-fallbacks.md). */
export interface FallbackStep {
  provider: ProviderId
  model: string // "" = that provider's default for the tier
}
/** Built-in routing defaults: which tier each job type uses, which model each tier maps to. */
export interface RoutingInfo {
  tiers: Tier[]
  job_tiers: Record<string, Tier>
  tier_models: Record<ProviderId, Record<Tier, string>>
  codex_effort: Record<Tier, string>
  /** Automatic ordered fallbacks per tier when settings.fallbacks is empty. */
  default_fallbacks: Record<Tier, FallbackStep[]>
}
export interface Settings {
  ui_lang: 'fr' | 'en'
  theme: 'system' | 'light' | 'dark'
  provider: ProviderId
  model: string // when set, every task uses this model (no routing)
  tiers?: Partial<Record<string, Tier>> // job type -> tier overrides
  tier_models?: Partial<Record<ProviderId, Partial<Record<Tier, string>>>>
  /** Ordered provider/model chain per tier; omit (or send []) for the
   * automatic defaults. The job's own provider always runs first. */
  fallbacks?: Partial<Record<Tier, FallbackStep[]>>
  /** provider that runs each task size ("" or missing: the main AI) */
  tier_providers?: Partial<Record<Tier, string>>
  /** true: a job that runs out of usage fails instead of moving to another AI */
  no_fallbacks?: boolean
  auto_grade: boolean // start a grade job when an exam is submitted
  manual_materials?: boolean // do not sort and digest new course files automatically
  /** shell commands AI tasks may run, asked once: 'all' = any (no stop on a
   * permission denial), 'carrel' = Carrel's tools only, '' = not asked yet */
  agent_commands?: '' | 'all' | 'carrel'
  /** version whose changelog the learner last saw ("What's new" shows once after an update) */
  seen_version?: string
  max_parallel_jobs: number // default 2
  /** OpenAI-compatible HTTP endpoint (used when provider is 'http') */
  http_endpoint?: string
  /** Optional bearer token for the HTTP endpoint (write-only; stripped on GET /api/app) */
  http_api_key?: string
  /** True when an HTTP API key is stored on the backend */
  http_has_key?: boolean
  /** Model ID sent to the OpenAI-compatible HTTP endpoint */
  http_model?: string
  /** Opt-in: allow isolated container execution for practical exam code items (localhost only) */
  practical_runner_enabled?: boolean
}
export interface ProviderInfo {
  id: ProviderId
  name: string
  available: boolean
  path?: string
  version?: string
  models: string[]
  install_cmd?: string // one-line install, when there is one
  login_cmd?: string // command that signs in (POST /providers/:id/signin opens it in a terminal)
  doc_url?: string
  can_install?: boolean // Carrel downloads it itself (OpenCode)
  managed?: boolean // the copy found is the one Carrel installed
  has_key?: boolean // backend has a stored API key (e.g. HTTP provider)
}
/** POST /providers/:id/test: a one-word prompt with the provider's fast model. */
export interface ProviderTest {
  ok: boolean
  message: string
  model?: string
  seconds: number
}

export interface DirListing {
  path: string
  parent: string
  dirs: string[]
  /** files directly in the folder (tells a course folder from a library) */
  files?: number
}

// ---------------------------------------------------------------- courses

export interface Course {
  id: string // folder name
  title: string
  short: string
  color: string
  icon?: string
  languages: Lang[]
  primary_language: Lang
  mode: 'materials' | 'sources' | 'mixed'
  materials: string[]
  restricted: boolean
  level?: string
  exam_date?: string
  created: ISO
}
export interface DailyTarget {
  days_left: number
  lessons_left: number
  lessons_today: number
  due_today: number
  reviews_today: number
  minutes_today: number
  exam_date: string
  status: 'on_track' | 'tight' | 'exam_day' | 'past' | 'complete'
}
export interface CourseCard extends Course {
  stats: {
    lessons_planned: number
    lessons_ready: number
    lessons_done: number
    concepts: number
    due: number
    mastery: number /*0..1*/
    last_score?: number /*on 20*/
  }
  next_lesson?: { id: string; title: Text; status: LessonStatus }
  daily_target?: DailyTarget
  running_jobs: number
  new_materials?: number // course and exercise files added since the last plan
}
export interface CourseDetail extends CourseCard {
  mission: string // markdown
  syllabus: Syllabus // with derived statuses
  weak_concepts: {
    id: string
    title: Text
    box: number
    lapses: number
    confident_error: boolean
    lessons: string[]
    stability?: number
    difficulty?: number
    reps?: number
  }[]
}
export interface Syllabus {
  modules: { id: string; title: Text; lessons: SyllabusLesson[] }[]
}
export interface SyllabusLesson {
  /** the learner chose not to study this lesson (study/skipped.json) */
  skipped?: boolean
  id: string
  title: Text
  summary?: Text
  concepts: string[]
  sources?: string[]
  status: LessonStatus
  langs: Lang[]
}
export type LessonStatus = 'planned' | 'ready' | 'reading' | 'done'

export interface NewCourse {
  folder: string // existing subfolder name, or new one to create
  title: string
  short?: string
  color: string
  icon?: string
  languages: Lang[]
  primary_language: Lang
  mode: 'materials' | 'sources' | 'mixed'
  materials?: string[]
  level?: string
  exam_date?: string
  mission: { why: string; goal: string; constraints: string }
  plan_now: boolean // start a course.plan job immediately
}

export interface CourseCandidate {
  folder: string
  has_files: boolean
  restricted: boolean
}

export interface MaterialsListing {
  path: string
  entries: { name: string; dir: boolean; size: number; ext: string }[]
}

export interface GlossaryTerm {
  id: string
  term: Text
  definition: Text
  lessons?: string[]
  source?: string
}
export interface Glossary {
  terms: GlossaryTerm[]
}

export interface LearningRecord {
  id: string
  title: string
  date: string
  markdown: string
}
export interface ReferenceEntry {
  slug: string
  title: string
  langs: Lang[]
}
export interface ReferenceSheet {
  slug: string
  lang: Lang
  markdown: string
}

// ---------------------------------------------------------------- lessons

/** lesson.json (formats.md) */
export interface LessonMeta {
  id: string
  module: string
  title: Text
  concepts: string[]
  minutes?: number
  primary_source?: { title: string; url: string }
  created?: ISO
  generated_by?: { provider: string; model: string }
}
export interface LessonDetail {
  meta: LessonMeta // lesson.json
  status: LessonStatus
  content: Partial<Record<Lang, string>> // markdown per available language
  threads: Thread[]
  progress: LessonProgress
  concepts: { id: string; title: Text; box?: number; due?: string }[]
  /** The lesson's tutor session on this machine (absent: the next question starts one). */
  tutor?: TutorSession
  /** validation errors: the lesson was left half written (quota, app closed) */
  problems?: string[]
}
export interface TutorSession {
  provider: ProviderId
  id: string
  turns: number
  started: string
  updated: string
}
export type ThreadKind = 'ask' | 'explain' | 'diagram' | 'example'
export interface TextQuoteAnchor {
  quote: string
  prefix: string
  suffix: string
}
export interface ThreadMessage {
  role: 'learner' | 'tutor'
  text: string
  at: ISO
  job?: string
}
export interface Thread {
  id: string
  kind: ThreadKind
  lang: Lang
  anchor: TextQuoteAnchor | null
  status: 'pending' | 'answered' | 'error'
  messages: ThreadMessage[]
  created: ISO
  error?: string
}
export interface QuizProgress {
  answer: unknown
  correct: boolean | null
  at: ISO
}
export interface LessonProgress {
  status: 'new' | 'reading' | 'done'
  opened?: ISO
  completed?: ISO
  quiz: Record<string, QuizProgress>
}
export interface ProgressUpdate {
  status?: LessonProgress['status']
  quiz?: Record<string, { answer: unknown; correct: boolean | null }>
}
export interface NewThread {
  kind: ThreadKind
  lang: Lang
  anchor: TextQuoteAnchor | null
  text: string
}

// ---------------------------------------------------------------- jobs

export type JobType =
  | 'course.plan'
  | 'lesson.create'
  | 'lesson.translate'
  | 'thread.answer'
  | 'bank.build'
  | 'bank.extend'
  | 'exam.grade'
  | 'reference.create'
  | 'resources.find'
  | 'materials.digest'
  | 'materials.classify'
  | 'diagram.redraw'
  | 'tools.d2' // POST /tools/d2/install, course ""
  | 'tools.pdf' // POST /tools/pdf/install, course ""
export type MaterialRole = 'course' | 'exercise' | 'notes' | 'work' | 'ignore'
/** A course file with its role (study/materials.json). */
export interface MaterialFile {
  path: string
  size: number
  role: MaterialRole
  by: 'learner' | 'ai' | 'auto'
  why?: string
  rule?: string // path of the deciding rule; "" for a guess
  first_seen: string
  planned: boolean
  digest?: 'ready' | 'stale' | 'missing'
  pages?: number
}
export interface MaterialsOverview {
  files: MaterialFile[]
  unplanned: string[] // course and exercise files added since the last plan
  pending: number // files whose role is only guessed
  restricted: boolean
  scanned?: string
  missing_files?: string[]
}
/** A course PDF and its one-time transcription (study/digest/). */
export interface DigestFile {
  path: string
  pages: number
  size: number
  state: 'ready' | 'stale' | 'missing'
  digest: string
}
export type JobStatus = 'queued' | 'running' | 'done' | 'failed' | 'cancelled'
export interface Job {
  id: string
  type: JobType
  course: string
  params: Record<string, unknown>
  title: string // human label, e.g. "Writing lesson: Two-phase commit"
  status: JobStatus
  created: ISO
  started?: ISO
  finished?: ISO
  provider: string
  model: string
  tier?: Tier
  effort?: string
  result?: { summary: string; changed: string[] }
  error?: string
  usage?: Usage
  log?: JobLogEntry[] // only in GET /jobs/:jid
}
/** Tokens spent by one AI task (or a total over several, with jobs). */
export interface Usage {
  input_tokens: number
  output_tokens: number
  cache_read_tokens?: number
  cache_write_tokens?: number
  turns?: number
  cost_usd?: number
  /** number of tasks, only in the GET /api/usage totals */
  jobs?: number
}
/** GET /api/usage: token usage summed per course, provider and task type. */
export interface UsageReport {
  total: Usage
  by_course: Record<string, Usage>
  by_provider: Record<string, Usage>
  by_type: Record<string, Usage>
}
/** Live token & elapsed telemetry pushed via job.usage SSE events. */
export interface LiveJobUsage {
  input_tokens?: number
  output_tokens?: number
  cache_read_tokens?: number
  elapsed_ms?: number
}
export type JobLogActivity = 'thinking' | 'text' | 'tool' | 'file_changed' | 'substep' | 'failover'
export interface JobLogChecklistItem {
  text: string
  status: string
}
export interface JobLogEntry {
  t: ISO
  kind: 'text' | 'tool' | 'error' | 'info'
  text: string
  activity?: JobLogActivity
  delta?: boolean
  call_id?: string
  name?: string
  phase?: 'start' | 'update' | 'end'
  target?: string
  exit_code?: number
  duration_ms?: number
  preview?: string
  parent_call_id?: string
  path?: string
  action?: string
  target_ref?: string
  label?: string
  checklist?: JobLogChecklistItem[]
  from_provider?: string
  to_provider?: string
  to_model?: string
  reason?: string
}
export interface NewJob {
  type: JobType
  course: string
  params: Record<string, unknown>
}

export type ChangedWhat =
  | 'course'
  | 'syllabus'
  | 'lesson'
  | 'threads'
  | 'exam'
  | 'glossary'
  | 'materials'
  | 'devices'
  | 'library'
  | 'settings'
  | 'jobs'
export type ServerEvent =
  | { type: 'job'; job: Job } // created or status changed
  | { type: 'job.log'; id: string; entry: JobLogEntry }
  | { type: 'job.usage'; id: string; usage: LiveJobUsage }
  | { type: 'changed'; course?: string; what: ChangedWhat; id?: string }
  | { type: 'resync' }

// ---------------------------------------------------------------- exam (docs/api.md, "Types")

export interface DiagramRef {
  src: string
  caption?: Text
  mask?: string[]
  highlight?: string[]
}
export interface DiagramCredit {
  asset: string
  author?: string
  license?: string
  url?: string
}
export interface DiagramVariant {
  id: string
  src: string
  preset?: string
  label?: Text
  note?: string
  created?: string
}
export interface DiagramVariantsManifest {
  active: string
  variants: DiagramVariant[]
}

export type Format = 'mcq' | 'multi' | 'pick_false' | 'justify_options' | 'order'
  | 'label_diagram' | 'hotspot' | 'code_trace' | 'code_write' | 'parsons' | 'short' | 'open' | 'exercise' | 'spot_error'
export interface ConceptState {
  box: number
  due?: string
  last?: ISO
  seen?: number
  lapses?: number
  confident_error?: boolean
  stability?: number
  difficulty?: number
  reps?: number
}
export interface ParsonsLine {
  line: number
  indent: number
}
export type CodeTraceMatch = 'trimmed' | 'exact' | 'collapsed' | 'case_insensitive'
export interface Question { // a bank variant, copied into the attempt
  id: string; format: Format; level?: 1 | 2 | 3; minutes?: number
  prompt: Text; options?: Text[]; targets?: string[]; choice_points?: number
  code?: string; language?: string; match?: CodeTraceMatch; indent?: boolean
  filename?: string; starter_code?: string; env?: string; sample_tests?: unknown
  diagram?: DiagramRef
  // hidden while the attempt is in_progress:
  key?: number | number[] | boolean[] | string | string[] | ParsonsLine[]
  rubric?: { id: string; pts: number; point: Text }[]
  model_answer?: Text; explanation?: Text
  solution_diagram?: DiagramRef
  has_text?: boolean // only while in_progress: true when the item has an open part
}
export interface Answer {
  choice?: number | number[] | boolean[] | string | ParsonsLine[]; text?: string
  confidence?: 'sure' | 'unsure' | 'guess'; time_ms?: number
}
export interface TestCaseResult {
  name: string
  passed: boolean
  expected?: string
  actual?: string
  stderr?: string
  weight: number
}
export type ExecStatus = 'ok' | 'compile_error' | 'timeout' | 'runtime_error' | 'unavailable'
export interface ExecResult {
  preset: string
  status: ExecStatus
  duration_ms: number
  compile_stderr?: string
  cases: TestCaseResult[]
}
export interface AttemptItem {
  n: number; concept: string; concept_title: Text; topic: string; variant: string
  points: number
  sources: string[] // [] while in_progress
  q: Question
  answer: Answer | null
  auto: { pts: number; max: number } | null // closed part, auto-graded
  exec?: ExecResult
  grading: null | {
    status: 'pending' | 'graded' | 'error'; pts?: number; max?: number
    points?: { id: string; award: 0 | 0.5 | 1; evidence: string; comment: string }[]
    feedback?: string; grader?: string; graded_at?: ISO; error?: string
  }
  contest?: { note: string; at: ISO; resolution?: string }
}
export interface Attempt {
  id: string; course: string; mode: 'screen' | 'paper'; kind: 'exam' | 'relearn' | 'lesson' | 'sprint'
  status: 'in_progress' | 'submitted' | 'graded'
  created: ISO; started: ISO | null; finished: ISO | null; limit_min: number
  bank_version: unknown; lang: 'fr' | 'en' | 'both'
  needs_transcription?: boolean // paper attempts until the scans are transcribed
  items: AttemptItem[]
  score?: { pts: number; max: number; on20: number; pending_items: number }
}
export interface ExamSummary {
  course: string
  topics: { id: string; title: Text; concepts: number; mastery: number; seen: number; due: number }[]
  concepts: {
    id: string; title: Text; topic: string; variants: number
    box?: number; lapses?: number; seen?: number; confident_error?: boolean; due?: string // absent if never seen
    stability?: number; difficulty?: number; reps?: number
    last_r: number | null; lessons: string[]
  }[]
  attempts: {
    id: string; created: ISO; kind: string; mode: string; lang?: string; status: string
    items: number; limit_min: number; duration_min: number | null; score: Attempt['score'] | null
  }[] // newest first
  calibration: Partial<Record<'sure' | 'unsure' | 'guess', { n: number; mean: number }>>
  due: number; new: number; total: number
  closed_concepts?: number
}
export interface ExamExport { course: string; exported: ISO; progress: unknown; attempts: Attempt[] }

// UI-side names for parts of the types above.
export type ExamFormat = Format
export type Confidence = NonNullable<Answer['confidence']>
export type AttemptKind = Attempt['kind']
export type AttemptMode = Attempt['mode']
export type AttemptLang = Attempt['lang']
export type AttemptScore = NonNullable<Attempt['score']>
export type ItemGrading = NonNullable<AttemptItem['grading']>
export type GradedPoint = NonNullable<ItemGrading['points']>[number]
export type RubricPoint = NonNullable<Question['rubric']>[number]
export type ExamTopicSummary = ExamSummary['topics'][number]
export type ExamConceptSummary = ExamSummary['concepts'][number]
export type AttemptSummary = ExamSummary['attempts'][number]
/** Answer while being edited: justify_options keeps null for statements not answered yet (as in v1). */
export interface ItemAnswer extends Omit<Answer, 'choice'> {
  choice?: number | number[] | (boolean | null)[] | string | ParsonsLine[] | null
}

/** POST /courses/:id/exam/attempts body. */
export interface NewAttempt {
  count?: number
  minutes?: number
  topics?: string[]
  concepts?: string[]
  mode?: 'screen' | 'paper'
  kind?: 'exam' | 'relearn' | 'lesson' | 'sprint'
  closed_only?: boolean
  from?: string
  lang?: 'fr' | 'en' | 'both'
}
export interface SubmitBody {
  items: { n: number; answer: ItemAnswer }[]
}

// ---------------------------------------------------------------- Carrel Markdown blocks

export type DiagramKind = 'd2' | 'structure' | 'crop'
export interface DiagramBlock {
  src: string
  caption?: Text
  kind?: DiagramKind
  mask?: string[]
}
export interface QuizBlock {
  id: string
  concept?: string
  format: 'mcq' | 'multi' | 'truefalse' | 'short'
  prompt: string
  options?: string[]
  key?: number | number[] | boolean
  explanation?: string
  model_answer?: string
}

// ---------------------------------------------------------------- packages (.carrel)

export type PackageKind = 'course' | 'lesson' | 'exam'

/** Manifest of a `.carrel` file (docs/formats.md, "Manifest"). */
export interface Manifest {
  format: number
  kind: PackageKind
  carrel_version: string
  created: ISO
  course: {
    title: string
    short?: string
    languages: Lang[]
    primary_language: Lang
    mode: Course['mode']
    color?: string
    icon?: string
  }
  /** set for lesson packages */
  lesson?: string
  files: { path: string; sha256: string; size: number }[]
  /** the course PDFs, named but not included */
  pdfs: { path: string; sha256: string; pages: number }[]
}

export interface ImportTarget {
  /** send this as `target` */
  target: string
  /** target "new": the folder a new course gets */
  name?: string
  possible: boolean
  /** why not possible, or the new id of a renamed lesson */
  reason?: string
  /** lesson packages: the id it would get there */
  lesson?: string
}

/** POST /import/inspect */
export interface Inspected {
  manifest: Manifest
  targets: ImportTarget[]
}

/** POST /import and POST /imports/pending/import */
export interface ImportResult {
  course: string
  kind: PackageKind
  created: boolean
  lesson?: string
  renamed_from?: string
  module?: string
  module_added?: boolean
  added: { terms: number; concepts: number; topics: number }
  missing_pdfs: { path: string; sha256: string; pages: number }[]
  found_pdfs: { path: string; sha256: string; found_at: string }[]
  validation: { errors: string[]; warnings: string[] }
  /** pending imports: the renamed file, relative to the library */
  marked?: string
}

/** GET /imports/pending: a `.carrel` file found in the library folder. */
export interface PendingPackage {
  /** relative to the library root */
  path: string
  name: string
  size: number
  kind?: PackageKind
  title?: string
  lesson?: string
  created?: ISO
  carrel_version?: string
  /** set when the file is not a valid package */
  error?: string
}

// ---------------------------------------------------------------- diagnostics

export interface DebugLogEntry {
  time: ISO
  level: string
  msg: string
  component?: string
  request_id?: string
  attrs?: Record<string, unknown>
}

export interface DebugLogsResponse {
  entries: DebugLogEntry[]
  total: number
}

// ---------------------------------------------------------------- lifecycle

export interface DependentRef {
  kind: string
  id: string
  label: string
}

export interface DeleteResponse {
  ok: boolean
  already_deleted?: boolean
  removed_dependents?: number
}

export interface RepairResponse {
  ok: boolean
  removed_materials: string[]
  removed_digests: string[]
  remaining_missing: string[]
}

export interface CreateLessonBody {
  id?: string
  title: Text
  module?: string
  module_title?: Text
  summary?: Text
  markdown?: string
  lang?: Lang
  concepts?: string[]
  minutes?: number
}

export interface UpdateLessonBody {
  new_id?: string
  title?: Text
  module?: string
  summary?: Text
  markdown?: string
  lang?: Lang
  content?: Partial<Record<Lang, string>>
  concepts?: string[]
  minutes?: number
}

export interface GlossaryTermInput {
  id?: string
  term: Text
  definition: Text
  lessons?: string[]
  source?: string
}

export interface RecordInput {
  id?: string
  title?: string
  date?: string
  markdown: string
}

export interface ReferenceInput {
  slug?: string
  new_slug?: string
  title?: string
  lang?: Lang
  markdown: string
}

// ---------------------------------------------------------------- search & syllabus order

export interface CourseSearchHit {
  file: string
  page?: number
  title?: string
  snippet: string
  score: number
}

export interface CourseSearchResponse {
  hits: CourseSearchHit[]
}

export interface SyllabusOrderModule {
  id: string
  lessons: string[]
}

export interface SyllabusOrderBody {
  modules: SyllabusOrderModule[]
}

// ---------------------------------------------------------------- app chat

export interface ChatToolDef {
  name: string
  description: string
  parameters: Record<string, unknown>
}

export interface ChatToolCall {
  id: string
  name: string
  arguments: Record<string, unknown>
}

export interface ChatWireMessage {
  role: 'user' | 'assistant' | 'tool'
  content: string
  tool_call_id?: string
  name?: string
  tool_calls?: ChatToolCall[]
}

export interface ChatTurnRequest {
  messages: ChatWireMessage[]
  context: Record<string, unknown>
  tools: ChatToolDef[]
  provider?: string
  model?: string
  thread_id?: string
  session_id?: string
  resume?: boolean
  full_messages?: ChatWireMessage[]
}

export interface ChatUsage {
  input_tokens: number
  output_tokens: number
  cache_read_tokens?: number
}

export type ChatStreamEvent =
  | { type: 'thinking'; text: string; delta: boolean; duration_ms?: number | null }
  | { type: 'activity'; kind: string; text: string; phase: string }
  | { type: 'delta'; text: string }
  | { type: 'tool_call'; id: string; name: string; arguments: Record<string, unknown> }
  | { type: 'usage'; input_tokens: number; output_tokens: number; cache_read_tokens: number }
  | { type: 'session'; provider: string; session_id: string | null; resumed?: boolean; reset?: boolean }
  | { type: 'done' }
  | { type: 'error'; message: string; code?: string }

export interface ReleaseAssetInfo {
  name: string
  url: string
  size: number
  sha256?: string | null
  kind: 'installer' | 'appimage' | 'archive' | string
}

export interface UpdateStatus {
  status: 'up_to_date' | 'update_available' | 'offline' | 'error'
  current_version: string
  latest_version?: string | null
  release_url?: string | null
  published_at?: string | null
  notes?: string | null
  asset?: ReleaseAssetInfo | null
  fallback_asset?: ReleaseAssetInfo | null
  os: string
  arch: string
  error?: string | null
}
