// Typed client for the Carrel HTTP API (docs/api.md).
import { reactive } from 'vue'
import { reportClientError } from '../lib/diag'
import type { AnalyticsQuery, AnalyticsReport } from './analytics'
import type {
  AppInfo,
  Attempt,
  CourseCandidate,
  CourseCard,
  CourseDetail,
  Course,
  CreateLessonBody,
  DebugLogsResponse,
  DeleteResponse,
  DependentRef,
  DiagramVariantsManifest,
  DigestFile,
  MaterialRole,
  MaterialsOverview,
  DirListing,
  OfflineManifest,
  DeviceInfo,
  DeviceScope,
  Pairing,
  NewInvite,
  RemoteStatus,
  ExamExport,
  ExamSummary,
  Glossary,
  GlossaryTerm,
  GlossaryTermInput,
  ImportResult,
  Inspected,
  Job,
  Lang,
  LearningRecord,
  LessonDetail,
  LessonProgress,
  MaterialsListing,
  NewAttempt,
  NewCourse,
  NewJob,
  NewThread,
  PackageKind,
  PendingPackage,
  ProgressUpdate,
  RecordInput,
  ReferenceEntry,
  ReferenceInput,
  ReferenceSheet,
  RepairResponse,
  Settings,
  SubmitBody,
  Text,
  Thread,
  ProviderTest,
  GuestsList,
  UndoResponse,
  UpdateLessonBody,
  UsageReport,
} from './types'

export const API_BASE = 'api'

export interface ApiErrorExtra {
  code?: string
  hint?: string
  dependents?: DependentRef[]
  currentEtag?: string
}

export class ApiError extends Error {
  status: number
  requestId?: string
  code?: string
  hint?: string
  dependents?: DependentRef[]
  currentEtag?: string
  constructor(status: number, message: string, requestId?: string, extra?: ApiErrorExtra) {
    super(message)
    this.status = status
    this.requestId = requestId
    this.code = extra?.code
    this.hint = extra?.hint
    this.dependents = extra?.dependents
    this.currentEtag = extra?.currentEtag
    this.name = 'ApiError'
  }
}

const enc = encodeURIComponent

/** Called when the backend answers 409 NO_LIBRARY. */
let onNoLibrary: (() => void) | null = null
export function setNoLibraryHandler(fn: () => void) {
  onNoLibrary = fn
}

/** offline: last answer came from SW cache or browser reports offline. */
export const net = reactive({ offline: false, browserOffline: false })
if (typeof window !== 'undefined') {
  net.browserOffline = typeof navigator !== 'undefined' && navigator.onLine === false
  window.addEventListener('online', () => {
    net.browserOffline = false
  })
  window.addEventListener('offline', () => {
    net.browserOffline = true
  })
}

/** Called when the backend answers 401 (a phone that is not paired). */
let onUnpaired: (() => void) | null = null
export function setUnpairedHandler(fn: () => void) {
  onUnpaired = fn
}

// Per-entity ETag cache for optimistic concurrency (If-Match).
const etagCache = new Map<string, string>()

function etagKey(path: string): string {
  const clean = path.split('?')[0]!
  if (clean === 'app' || clean === 'app/settings') return 'app/settings'
  const glossaryTerm = clean.match(/^(courses\/[^/]+\/glossary)\/terms(?:\/[^/]+)?$/)
  if (glossaryTerm) return glossaryTerm[1]!
  return clean
}

export function getCachedEtag(path: string): string | undefined {
  return etagCache.get(etagKey(path))
}

export function clearEtags() {
  etagCache.clear()
}

// In-flight GET deduplication and short-lived prefetch cache (10 s).
const inflightGets = new Map<string, Promise<unknown>>()
const prefetchCache = new Map<string, { at: number; data: unknown }>()
const PREFETCH_TTL_MS = 10_000

export function clearPrefetchCache() {
  prefetchCache.clear()
}

interface RequestOptions {
  skipIfMatch?: boolean
  ifMatch?: string
}

async function request<T>(method: string, path: string, body?: unknown, opts?: RequestOptions): Promise<T> {
  // Reject mutating writes immediately when offline so edits are never silently lost.
  if (method !== 'GET' && path !== 'debug/client-error' && (net.offline || net.browserOffline)) {
    throw new ApiError(0, 'You are currently offline; changes cannot be saved until reconnected.', undefined, {
      code: 'OFFLINE',
      hint: 'Check that Carrel is running and your connection is restored, then try again.',
    })
  }

  // Deduplicate concurrent identical GETs and serve fresh prefetches.
  if (method === 'GET') {
    const cached = prefetchCache.get(path)
    if (cached && Date.now() - cached.at < PREFETCH_TTL_MS) {
      prefetchCache.delete(path)
      return cached.data as T
    }
    const pending = inflightGets.get(path)
    if (pending) return pending as Promise<T>
  } else {
    // Any mutation invalidates prefetched reads.
    prefetchCache.clear()
  }

  const run = async (): Promise<T> => {
    // X-Carrel marks a write as sent by this app: the phone listener refuses
    // writes without it, and a cross-site form cannot set it.
    const headers: Record<string, string> = { Accept: 'application/json' }
    if (method !== 'GET') headers['X-Carrel'] = '1'
    if ((method === 'PUT' || method === 'DELETE') && !opts?.skipIfMatch) {
      const tag = opts?.ifMatch ?? etagCache.get(etagKey(path))
      if (tag) headers['If-Match'] = tag
    }
    const init: RequestInit = { method, headers }
    if (body instanceof FormData || body instanceof Blob) {
      init.body = body
    } else if (body !== undefined || method === 'POST' || method === 'PUT') {
      init.headers = { ...init.headers, 'Content-Type': 'application/json' }
      init.body = JSON.stringify(body ?? {})
    }
    let res: Response
    try {
      res = await fetch(`${API_BASE}/${path}`, init)
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e)
      if (path !== 'debug/client-error' && (typeof navigator === 'undefined' || navigator.onLine !== false)) {
        reportClientError({ kind: 'api', message: `${method} ${path}: 0 ${msg}` })
      }
      throw new ApiError(0, msg, undefined, {
        code: 'NETWORK_ERROR',
        hint: 'Carrel could not be reached. It will reconnect automatically once available.',
      })
    }
    const reqId = res.headers.get('X-Request-Id') ?? undefined
    net.offline = res.headers.get('X-Carrel-Offline') === '1'
    const respEtag = res.headers.get('ETag')
    if (res.ok && respEtag) {
      etagCache.set(etagKey(path), respEtag)
    }
    const text = await res.text()
    let data: unknown = null
    if (text) {
      try {
        data = JSON.parse(text)
      } catch {
        data = text
      }
    }
    if (!res.ok) {
      const obj = data && typeof data === 'object' ? (data as Record<string, unknown>) : null
      const code = typeof obj?.code === 'string' ? obj.code : undefined
      const hint = typeof obj?.hint === 'string' ? obj.hint : undefined
      const dependents = Array.isArray(obj?.dependents) ? (obj.dependents as DependentRef[]) : undefined
      const currentEtag = typeof obj?.current_etag === 'string' ? obj.current_etag : undefined
      if (currentEtag) etagCache.set(etagKey(path), currentEtag)
      const msg =
        (typeof obj?.message === 'string' && obj.message) ||
        (typeof obj?.error === 'string' && obj.error) ||
        res.statusText ||
        `HTTP ${res.status}`
      if (res.status === 409 && (code === 'NO_LIBRARY' || msg === 'no library open')) onNoLibrary?.()
      if (res.status === 401) onUnpaired?.()
      if (res.status >= 500 && path !== 'debug/client-error') {
        reportClientError({
          kind: 'api',
          message: `${method} ${path}: ${res.status} ${msg}`,
          request_id: reqId,
        })
      }
      throw new ApiError(res.status, msg, reqId, { code, hint, dependents, currentEtag })
    }
    return data as T
  }

  if (method === 'GET') {
    const p = run().finally(() => inflightGets.delete(path))
    inflightGets.set(path, p)
    return p
  }
  return run()
}

const get = <T>(p: string) => request<T>('GET', p)
const post = <T>(p: string, b: unknown = {}, opts?: RequestOptions) => request<T>('POST', p, b, opts)
const put = <T>(p: string, b: unknown, opts?: RequestOptions) => request<T>('PUT', p, b, opts)
const del = <T>(p: string, opts?: RequestOptions) => request<T>('DELETE', p, undefined, opts)

/** Warm a GET endpoint in the background (e.g. on link hover/focus). */
export function prefetchPath(path: string) {
  if (net.offline || net.browserOffline) return
  if (prefetchCache.has(path) || inflightGets.has(path)) return
  void get(path)
    .then((data) => {
      prefetchCache.set(path, { at: Date.now(), data })
    })
    .catch(() => {
      /* best-effort prefetch */
    })
}

/** Import options as query params: `overwrite` is sent only when it is on. */
function importQuery(o: { target: string; name?: string; overwrite?: boolean }): string {
  const q = [`target=${enc(o.target)}`]
  if (o.name) q.push(`name=${enc(o.name)}`)
  if (o.overwrite) q.push('overwrite=1')
  return q.join('&')
}

const c = (id: string) => `courses/${enc(id)}`
const l = (id: string, lid: string) => `${c(id)}/lessons/${enc(lid)}`
const a = (id: string, aid: string) => `${c(id)}/exam/attempts/${enc(aid)}`

/** The study pages a phone keeps for offline reading, as request paths. The
 * api calls below use the same paths, so saved copies match later reads. */
export const studyPaths = {
  app: () => 'app',
  courses: () => 'courses',
  course: (id: string) => c(id),
  glossary: (id: string) => `${c(id)}/glossary`,
  references: (id: string) => `${c(id)}/reference`,
  reference: (id: string, slug: string, lang?: Lang) => `${c(id)}/reference/${enc(slug)}${lang ? `?lang=${lang}` : ''}`,
  lesson: (id: string, lid: string) => l(id, lid),
  examSummary: (id: string) => `${c(id)}/exam/summary`,
  offline: (id: string) => `${c(id)}/offline`,
}
/** Absolute-path form of a request path, as fetch sends it. */
export const apiUrl = (path: string) => `${API_BASE}/${path}`

/** URL of a course file, keeping a `#page=N` style fragment. */
export function courseFileUrl(course: string, path: string): string {
  const hash = path.indexOf('#')
  const p = hash >= 0 ? path.slice(0, hash) : path
  const frag = hash >= 0 ? path.slice(hash) : ''
  return `${API_BASE}/${c(course)}/file?path=${enc(p)}${frag}`
}

/** URL of a `.carrel` export; the server names the downloaded file. */
export function exportUrl(course: string, kind: PackageKind, lesson?: string): string {
  return `${API_BASE}/${c(course)}/export?kind=${kind}${lesson ? `&lesson=${enc(lesson)}` : ''}`
}

/** Starts a download. A plain navigation keeps the server's file name. */
export function downloadUrl(url: string) {
  if (urlHooks.download?.(url)) return
  window.location.href = url
}

/** Dev hook: the mock layer serves lesson assets as data URLs (images bypass fetch). */
export const urlHooks: {
  asset?: (course: string, lesson: string, path: string) => string
  download?: (url: string) => boolean
} = {}

export function lessonAssetUrl(course: string, lesson: string, path: string): string {
  if (urlHooks.asset) return urlHooks.asset(course, lesson, path)
  return `${API_BASE}/${l(course, lesson)}/asset?path=${enc(path)}`
}

export function examAssetUrl(course: string, path: string): string {
  return `${API_BASE}/${c(course)}/exam/asset?path=${enc(path)}`
}

export const api = {
  polishText: (req: { text: string; kind?: string; lang?: string; course_id?: string }) =>
    post<{ text: string }>('ai/polish', req),
  // undo
  undo: (token: string) => post<UndoResponse>(`undo/${enc(token)}`),
  finalizeUndo: (token: string) => del<{ ok: boolean }>(`undo/${enc(token)}`, { skipIfMatch: true }),

  // app
  app: (refresh = false) => get<AppInfo>(refresh ? 'app?refresh=1' : 'app'),
  saveSettings: (s: Partial<Settings>, opts?: RequestOptions) => put<AppInfo>('app/settings', s, opts),
  resetSettings: () => del<DeleteResponse & { settings: Settings }>('app/settings'),
  openLibrary: (path: string, create = false, force = false) =>
    post<AppInfo>('app/library', { path, create, force }),
  closeLibrary: (force = false) =>
    del<{ ok: boolean }>(`app/library${force ? '?force=true' : ''}`, { skipIfMatch: true }),
  removeRecentLibrary: (path: string) =>
    del<{ ok: boolean; removed: boolean; recent_libraries: string[] }>(
      `app/library/recent?path=${enc(path)}`,
      { skipIfMatch: true },
    ),
  dirs: (path = '') => get<DirListing>(`fs/dirs?path=${enc(path)}`),
  installPlantuml: () => post<Job>('tools/plantuml/install'),
  installD2: () => post<Job>('tools/d2/install'),
  installPdf: () => post<Job>('tools/pdf/install'),
  installOpenCode: () => post<Job>('tools/opencode/install'),
  installKilo: () => post<Job>('tools/kilo/install'),
  uninstallTool: (name: string) =>
    del<{ ok: boolean; tool: string; removed: boolean }>(`tools/${enc(name)}`, { skipIfMatch: true }),
  testProvider: (id: string) => post<ProviderTest>(`providers/${enc(id)}/test`),
  signIn: (id: string) => post<null>(`providers/${enc(id)}/signin`),

  // phone access (docs/api.md, "Phone access")
  remote: (refresh = false) => get<RemoteStatus>(refresh ? 'remote?refresh=1' : 'remote'),
  saveRemote: (b: { enabled?: boolean; port?: number; hosts?: string[]; local_only?: boolean }) =>
    put<RemoteStatus>('remote', b, { skipIfMatch: true }),
  newPairing: (scope: DeviceScope, learner?: string) => post<Pairing>('remote/pairing', learner ? { scope, learner } : { scope }),
  cancelPairing: () => del<null>('remote/pairing', { skipIfMatch: true }),
  /** an invite link code: single use, valid 7 days, shown once */
  newInvite: (scope: DeviceScope, learner?: string) => post<NewInvite>('remote/invites', learner ? { scope, learner } : { scope }),
  cancelInvite: (id: string) => del<RemoteStatus>(`remote/invites/${enc(id)}`, { skipIfMatch: true }),
  /** opens the public guest address (job tools.funnel) */
  openFunnel: () => post<Job>('remote/tailscale/funnel', { on: true }),
  closeFunnel: () => post<RemoteStatus>('remote/tailscale/funnel', { on: false }),
  renameDevice: (id: string, name: string) =>
    put<RemoteStatus>(`remote/devices/${enc(id)}`, { name }, { skipIfMatch: true }),
  revokeDevice: (id: string) => del<RemoteStatus>(`remote/devices/${enc(id)}`, { skipIfMatch: true }),
  /** the guests and what they keep on this PC */
  guests: () => get<GuestsList>('remote/guests'),
  /** revokes the guest's devices and deletes their progress */
  removeGuest: (learner: string) => del<{ ok: true }>(`remote/guests/${enc(learner)}`, { skipIfMatch: true }),
  /** installs Tailscale, signs in, turns on the HTTPS address (job tools.tailscale) */
  setupTailscale: () => post<Job>('remote/tailscale/setup'),
  pair: (code: string, name: string) => post<DeviceInfo>('remote/pair', { code, name }),
  unpair: () => del<null>('remote/session', { skipIfMatch: true }),

  // courses
  courses: () => get<CourseCard[]>('courses'),
  candidates: () => get<CourseCandidate[]>('courses/candidates'),
  createCourse: (body: NewCourse) => post<CourseDetail>('courses', body),
  course: (id: string) => get<CourseDetail>(studyPaths.course(id)),
  prefetchCourse: (id: string) => prefetchPath(studyPaths.course(id)),
  updateCourse: (id: string, body: Partial<Course> & { mission?: string; folder?: string }) =>
    put<CourseDetail>(c(id), body),
  deleteCourse: (id: string, opts?: { force?: boolean; delete_folder?: boolean }) => {
    const q: string[] = []
    if (opts?.force) q.push('force=true')
    if (opts?.delete_folder) q.push('delete_folder=true')
    return del<DeleteResponse>(`${c(id)}${q.length ? `?${q.join('&')}` : ''}`, { skipIfMatch: !!opts?.force })
  },
  repairCourse: (id: string) => post<RepairResponse>(`${c(id)}/repair`),
  materials: (id: string, path = '') => get<MaterialsListing>(`${c(id)}/materials?path=${enc(path)}`),
  glossary: (id: string) => get<Glossary>(studyPaths.glossary(id)),
  createGlossaryTerm: (id: string, body: GlossaryTermInput) =>
    post<GlossaryTerm>(`${c(id)}/glossary/terms`, body),
  updateGlossaryTerm: (id: string, tid: string, body: Partial<GlossaryTermInput>) =>
    put<GlossaryTerm>(`${c(id)}/glossary/terms/${enc(tid)}`, body),
  deleteGlossaryTerm: (id: string, tid: string) =>
    del<DeleteResponse>(`${c(id)}/glossary/terms/${enc(tid)}`),
  digests: (id: string) => get<DigestFile[]>(`${c(id)}/digests`),
  deleteDigest: (id: string, path: string) =>
    del<DeleteResponse>(`${c(id)}/digests?path=${enc(path)}`, { skipIfMatch: true }),
  files: (id: string) => get<MaterialsOverview>(`${c(id)}/files`),
  setFileRole: (id: string, path: string, role: MaterialRole | '') =>
    put<MaterialsOverview>(`${c(id)}/files/role`, { path, role }, { skipIfMatch: true }),
  prepareDigests: (id: string) => post<{ jobs: string[] }>(`${c(id)}/digests`),
  resources: (id: string) => get<{ markdown: string }>(`${c(id)}/resources`),
  updateResources: (id: string, markdown: string) =>
    put<{ markdown: string }>(`${c(id)}/resources`, { markdown }),
  deleteResources: (id: string) => del<DeleteResponse>(`${c(id)}/resources`),
  records: (id: string) => get<LearningRecord[]>(`${c(id)}/records`),
  createRecord: (id: string, body: RecordInput) => post<LearningRecord>(`${c(id)}/records`, body),
  updateRecord: (id: string, rid: string, body: Partial<RecordInput>) =>
    put<LearningRecord>(`${c(id)}/records/${enc(rid)}`, body),
  deleteRecord: (id: string, rid: string) => del<DeleteResponse>(`${c(id)}/records/${enc(rid)}`),
  references: (id: string) => get<ReferenceEntry[]>(studyPaths.references(id)),
  reference: (id: string, slug: string, lang?: Lang) => get<ReferenceSheet>(studyPaths.reference(id, slug, lang)),
  createReference: (id: string, body: ReferenceInput) => post<ReferenceSheet>(`${c(id)}/reference`, body),
  updateReference: (id: string, slug: string, body: ReferenceInput) =>
    put<ReferenceSheet>(`${c(id)}/reference/${enc(slug)}`, body),
  deleteReference: (id: string, slug: string, lang?: Lang) =>
    del<DeleteResponse>(`${c(id)}/reference/${enc(slug)}${lang ? `?lang=${lang}` : ''}`),
  /** what a phone saves to read the course offline */
  offlineManifest: (id: string) => get<OfflineManifest>(studyPaths.offline(id)),

  // lessons & modules
  lesson: (id: string, lid: string) => get<LessonDetail>(studyPaths.lesson(id, lid)),
  prefetchLesson: (id: string, lid: string) => prefetchPath(studyPaths.lesson(id, lid)),
  createLesson: (id: string, body: CreateLessonBody) => post<LessonDetail>(`${c(id)}/lessons`, body),
  updateLesson: (id: string, lid: string, body: UpdateLessonBody) =>
    put<LessonDetail>(l(id, lid), body),
  deleteLesson: (id: string, lid: string, force = false) =>
    del<DeleteResponse>(`${l(id, lid)}${force ? '?force=true' : ''}`, { skipIfMatch: force }),
  updateModule: (id: string, mid: string, body: { title: Text }) =>
    put<CourseDetail>(`${c(id)}/syllabus/modules/${enc(mid)}`, body, { skipIfMatch: true }),
  deleteModule: (id: string, mid: string, force = false) =>
    del<DeleteResponse>(`${c(id)}/syllabus/modules/${enc(mid)}${force ? '?force=true' : ''}`, {
      skipIfMatch: true,
    }),
  saveProgress: (id: string, lid: string, body: ProgressUpdate) =>
    put<LessonProgress>(`${l(id, lid)}/progress`, body, { skipIfMatch: true }),
  createThread: (id: string, lid: string, body: NewThread) => post<Thread>(`${l(id, lid)}/threads`, body),
  updateThread: (id: string, lid: string, tid: string, text: string, messageIndex?: number) =>
    put<Thread>(
      `${l(id, lid)}/threads/${enc(tid)}`,
      messageIndex != null ? { text, message_index: messageIndex } : { text },
      { skipIfMatch: true },
    ),
  replyThread: (id: string, lid: string, tid: string, text: string) =>
    post<Thread>(`${l(id, lid)}/threads/${enc(tid)}/messages`, { text }),
  deleteThread: (id: string, lid: string, tid: string) =>
    del<DeleteResponse>(`${l(id, lid)}/threads/${enc(tid)}`, { skipIfMatch: true }),
  resetTutor: (id: string, lid: string) => del<{ ok: true }>(`${l(id, lid)}/tutor`, { skipIfMatch: true }),
  diagramVariants: (course: string, lesson: string, name: string) =>
    get<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/variants`),
  redrawDiagram: (course: string, lesson: string, name: string, body: { preset: string; note?: string; lang?: Lang }) =>
    post<Job>(`${l(course, lesson)}/diagrams/${enc(name)}/redraw`, body),
  setActiveDiagramVariant: (course: string, lesson: string, name: string, active: string) =>
    put<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/active`, { active }, { skipIfMatch: true }),
  deleteDiagramVariant: (course: string, lesson: string, name: string, vid: string) =>
    del<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/variants/${enc(vid)}`, { skipIfMatch: true }),
  drillDiagram: (course: string, lesson: string, name: string) =>
    post<Attempt>(`${l(course, lesson)}/diagrams/${enc(name)}/drill`),
  cacheDiagramSvg: (
    course: string,
    body: { scope: 'lesson' | 'exam'; lesson?: string; name: string; svg: string },
  ) => put<{ ok: boolean }>(`${c(course)}/diagrams/cache`, body, { skipIfMatch: true }),

  // exam
  examSummary: (id: string) => get<ExamSummary>(studyPaths.examSummary(id)),
  /** marks syllabus lessons as skipped (or not) */
  setSkipped: (id: string, lessons: string[], skip: boolean) =>
    put<{ skipped: string[] }>(`${c(id)}/skipped`, { lessons, skip }, { skipIfMatch: true }),
  createAttempt: (id: string, body: NewAttempt) => post<Attempt>(`${c(id)}/exam/attempts`, body),
  attempt: (id: string, aid: string) => get<Attempt>(a(id, aid)),
  updateAttemptDraft: (id: string, aid: string, body: SubmitBody) =>
    put<Attempt>(a(id, aid), body),
  deleteAttempt: (id: string, aid: string, force = false) =>
    del<DeleteResponse>(`${a(id, aid)}${force ? '?force=true' : ''}`, { skipIfMatch: force }),
  startAttempt: (id: string, aid: string) => post<Attempt>(`${a(id, aid)}/start`),
  submitAttempt: (id: string, aid: string, body: SubmitBody) => post<Attempt>(`${a(id, aid)}/submit`, body),
  abandonAttempt: (id: string, aid: string) => post<{ ok: boolean }>(`${a(id, aid)}/abandon`),
  contest: (id: string, aid: string, n: number, note: string) =>
    post<Attempt>(`${a(id, aid)}/contest`, { n, note }),
  listScans: (id: string, aid: string) => get<{ files: string[] }>(`${a(id, aid)}/scans`),
  uploadScans: (id: string, aid: string, files: File[]) => {
    const fd = new FormData()
    for (const f of files) fd.append('files[]', f, f.name)
    return post<{ files: string[] }>(`${a(id, aid)}/scans`, fd)
  },
  deleteScan: (id: string, aid: string, file: string) =>
    del<DeleteResponse>(`${a(id, aid)}/scans/${enc(file)}`, { skipIfMatch: true }),
  grade: (id: string, aid: string) => post<Job>(`${a(id, aid)}/grade`),
  examExport: (id: string) => get<ExamExport>(`${c(id)}/exam/export`),
  examImport: (id: string, bundle: unknown) => post<{ added: number }>(`${c(id)}/exam/import`, bundle),

  // packages (.carrel): owner only, a paired device gets 403
  inspectPackage: (file: File) => request<Inspected>('POST', 'import/inspect', file),
  importPackage: (file: File, o: { target: string; name?: string; overwrite?: boolean }) =>
    request<ImportResult>('POST', `import?${importQuery(o)}`, file),
  pendingImports: () => get<PendingPackage[]>('imports/pending'),
  importPending: (o: { path: string; target?: string; name?: string; overwrite?: boolean }) =>
    post<ImportResult>('imports/pending/import', o),
  deletePendingImport: (path: string) =>
    del<DeleteResponse>(`imports/pending?path=${enc(path)}`, { skipIfMatch: true }),

  // jobs
  startJob: (body: NewJob) => post<Job>('jobs', body),
  jobs: (course?: string) => get<Job[]>(`jobs${course ? `?course=${enc(course)}` : ''}`),
  job: (jid: string) => get<Job>(`jobs/${enc(jid)}`),
  cancelJob: (jid: string) => post<Job>(`jobs/${enc(jid)}/cancel`),
  deleteJob: (jid: string, force = false) =>
    del<DeleteResponse>(`jobs/${enc(jid)}${force ? '?force=true' : ''}`, { skipIfMatch: true }),
  clearFinishedJobs: () => del<{ ok: boolean; removed: number }>('jobs', { skipIfMatch: true }),
  /** runs a failed or cancelled AI task again, with a hand-off of the failed run;
   * provider/model "" = the settings */
  changelog: () => get<{ version: string; markdown: string }>('changelog'),
  /** token usage summed per course, provider and task type */
  usage: () => get<UsageReport>('usage'),
  /** cost, time and tokens over time, sliced by course, category, task, provider or model */
  analytics: (params: AnalyticsQuery = {}) => {
    const q: string[] = []
    for (const [key, value] of Object.entries(params)) if (value) q.push(`${key}=${enc(value)}`)
    return get<AnalyticsReport>(`analytics${q.length ? `?${q.join('&')}` : ''}`)
  },
  /** technical details for a problem report or idea email (?job= adds a task) */
  report: (job?: string) => get<{ to: string; tag: string; details: string }>(`report${job ? `?job=${enc(job)}` : ''}`),
  resumeJob: (jid: string, body: { provider?: string; model?: string } = {}) => post<Job>(`jobs/${enc(jid)}/resume`, body),
  /** generate a custom 24x24 monochrome SVG icon for a course using the fast AI model */
  generateIcon: (body: { title: string; short?: string; prompt?: string; course_id?: string }) =>
    post<{ icon: string }>('icons/generate', body),
  /** recent structured server & client logs (owner only) */
  debugLogs: (params?: { level?: string; component?: string; limit?: number }) => {
    const q: string[] = []
    if (params?.level) q.push(`level=${enc(params.level)}`)
    if (params?.component) q.push(`component=${enc(params.component)}`)
    if (params?.limit != null) q.push(`limit=${enc(String(params.limit))}`)
    return get<DebugLogsResponse>(`debug/logs${q.length ? `?${q.join('&')}` : ''}`)
  },
}

export const EVENTS_URL = `${API_BASE}/events`
