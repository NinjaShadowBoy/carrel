// Typed client for the Carrel HTTP API (docs/api.md).
import { ApiError, net } from './transport'
export { ApiError, net, type ApiErrorExtra } from './transport'
import { reportClientError } from '../lib/diag'
import type { AnalyticsQuery, AnalyticsReport } from './analytics'
import type {
  AppInfo,
  Attempt,
  ChatStreamEvent,
  ChatTurnRequest,
  CourseCandidate,
  CourseCard,
  CourseDetail,
  CourseSearchResponse,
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
  RemoteStatus,
  ExamExport,
  ExamSummary,
  ExecResult,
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
  SandboxStatus,
  Settings,
  SubmitBody,
  SyllabusOrderModule,
  Text,
  Thread,
  // #slice quotas
  ProviderId,
  // #end quotas
  ProviderTest,
  // #slice quotas
  QuotaWindow,
  // #end quotas
  UpdateLessonBody,
  UsageReport,
} from './types'

export const API_BASE = 'api'

const enc = encodeURIComponent

/** Called when the backend answers 409 NO_LIBRARY. */
let onNoLibrary: (() => void) | null = null
export function setNoLibraryHandler(fn: () => void) {
  onNoLibrary = fn
}

/** Called when the backend answers 401 (a phone that is not paired). */
let onUnpaired: (() => void) | null = null
export function setUnpairedHandler(fn: () => void) {
  onUnpaired = fn
}

// In-flight GET deduplication and short-lived prefetch cache (10 s).
const inflightGets = new Map<string, Promise<unknown>>()
const prefetchCache = new Map<string, { at: number; data: unknown }>()
const PREFETCH_TTL_MS = 10_000
let mutationEpoch = 0

export function clearPrefetchCache() {
  mutationEpoch++
  prefetchCache.clear()
  inflightGets.clear()
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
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
    // Any mutation invalidates prefetched reads and any in-flight prefetches.
    clearPrefetchCache()
  }

  const run = async (): Promise<T> => {
    // X-Carrel marks a write as sent by this app: the phone listener refuses
    // writes without it, and a cross-site form cannot set it.
    const headers: Record<string, string> = { Accept: 'application/json' }
    if (method !== 'GET') headers['X-Carrel'] = '1'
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
      throw new ApiError(res.status, msg, reqId, { code, hint, dependents })
    }
    return data as T
  }

  if (method === 'GET') {
    const p = run().finally(() => {
      if (inflightGets.get(path) === p) inflightGets.delete(path)
    })
    inflightGets.set(path, p)
    return p
  }
  return run().finally(() => clearPrefetchCache())
}

const get = <T>(p: string) => request<T>('GET', p)
const post = <T>(p: string, b: unknown = {}) => request<T>('POST', p, b)
const put = <T>(p: string, b: unknown) => request<T>('PUT', p, b)
const del = <T>(p: string) => request<T>('DELETE', p)

/** Warm a GET endpoint in the background (e.g. on link hover/focus). */
export function prefetchPath(path: string) {
  if (net.offline || net.browserOffline) return
  if (prefetchCache.has(path) || inflightGets.has(path)) return
  const epoch = mutationEpoch
  void get(path)
    .then((data) => {
      if (epoch === mutationEpoch) {
        prefetchCache.set(path, { at: Date.now(), data })
      }
    })
    .catch(() => {
      /* best-effort prefetch */
    })
}

// #slice packages
/** Import options as query params: `overwrite` is sent only when it is on. */
function importQuery(o: { target: string; name?: string; overwrite?: boolean }): string {
  const q = [`target=${enc(o.target)}`]
  if (o.name) q.push(`name=${enc(o.name)}`)
  if (o.overwrite) q.push('overwrite=1')
  return q.join('&')
}
// #end packages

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

// #slice packages
/** URL of a `.carrel` export; the server names the downloaded file. */
export function exportUrl(course: string, kind: PackageKind, lesson?: string): string {
  return `${API_BASE}/${c(course)}/export?kind=${kind}${lesson ? `&lesson=${enc(lesson)}` : ''}`
}
// #end packages

// #slice notebook
export type NotebookExportFormat = 'txt' | 'md'
/** URL of a Gemini Notebook (NotebookLM) single-file course export. */
export function notebookExportUrl(course: string, format: NotebookExportFormat = 'txt'): string {
  return `${API_BASE}/${c(course)}/export/notebook?format=${format}`
}

/** Downloads a Gemini Notebook dump via fetch so HTTP errors throw ApiError instead of saving JSON. */
export async function downloadNotebookExport(course: string, format: NotebookExportFormat = 'txt'): Promise<string> {
  if (net.offline || net.browserOffline) {
    throw new ApiError(0, 'You are currently offline; export requires a connection.', undefined, { code: 'OFFLINE' })
  }
  const accept = format === 'md' ? 'text/markdown, application/json' : 'text/plain, application/json'
  const res = await fetch(notebookExportUrl(course, format), { headers: { Accept: accept } })
  if (!res.ok) {
    const reqId = res.headers.get('X-Request-Id') ?? undefined
    const body = (await res.json().catch(() => null)) as Record<string, unknown> | null
    const msg = (typeof body?.message === 'string' && body.message) || (typeof body?.error === 'string' && body.error) || res.statusText || `HTTP ${res.status}`
    throw new ApiError(res.status, msg, reqId, { code: typeof body?.code === 'string' ? body.code : undefined, hint: typeof body?.hint === 'string' ? body.hint : undefined })
  }
  const disp = res.headers.get('Content-Disposition') ?? ''
  const filename = /filename="([^"]+)"/i.exec(disp)?.[1] ?? `${course}-notebooklm.${format}`
  const blobUrl = URL.createObjectURL(await res.blob())
  try {
    const link = document.createElement('a')
    link.href = blobUrl
    link.download = filename
    document.body.appendChild(link)
    link.click()
    link.remove()
  } finally {
    setTimeout(() => URL.revokeObjectURL(blobUrl), 1000)
  }
  return filename
}
// #end notebook

/** Starts a download. A plain navigation keeps the server's file name. */
export function downloadUrl(url: string) { window.location.href = url }
export const lessonAssetUrl = (course: string, lesson: string, path: string) => `${API_BASE}/${l(course, lesson)}/asset?path=${enc(path)}`
export const examAssetUrl = (course: string, path: string) => `${API_BASE}/${c(course)}/exam/asset?path=${enc(path)}`

export const api = {
  // #slice rewards
  studyDays: () => get<import('./types').StudyDays>('study-days'),
  // #end rewards
  polishText: (req: { text: string; kind?: string; lang?: string; course_id?: string }) =>
    post<{ text: string }>('ai/polish', req),

  // app
  app: (refresh = false) => get<AppInfo>(refresh ? 'app?refresh=1' : 'app'),
  saveSettings: (s: Partial<Settings>) => put<AppInfo>('app/settings', s),
  resetSettings: () => del<DeleteResponse & { settings: Settings }>('app/settings'),
  openLibrary: (path: string, create = false, force = false) => post<AppInfo>('app/library', { path, create, force }),
  closeLibrary: (force = false) => del<{ ok: boolean }>(`app/library${force ? '?force=true' : ''}`),
  shutdownApp: () => post<{ ok: boolean }>('app/shutdown'),
  removeRecentLibrary: (path: string) => del<{ ok: boolean; removed: boolean; recent_libraries: string[] }>(`app/library/recent?path=${enc(path)}`),
  dirs: (path = '') => get<DirListing>(`fs/dirs?path=${enc(path)}`),
  // #slice quotas
  providerQuotas: () => get<Partial<Record<ProviderId, QuotaWindow[]>>>('providers/quotas'),
  refreshProviderQuota: (provider: ProviderId) => post<QuotaWindow[]>(`providers/${enc(provider)}/quota`),
  // #end quotas
  installD2: () => post<Job>('tools/d2/install'),
  installPlantuml: () => post<Job>('tools/plantuml/install'),
  /** Keeps the SVG a browser engine drew, so the next reader gets it at once. */
  cacheDiagramSvg: (course: string, body: { scope: 'lesson' | 'exam'; lesson?: string; name: string; svg: string }) =>
    put<{ ok: boolean }>(`${c(course)}/diagrams/cache`, body),
  installPdf: () => post<Job>('tools/pdf/install'),
  installOpenCode: () => post<Job>('tools/opencode/install'),
  pullSandboxPreset: (preset: string) => post<{ ok: boolean; preset: string; image?: string }>('tools/sandbox/pull', { preset }),
  recheckSandbox: async (): Promise<SandboxStatus> => {
    try {
      return await post<SandboxStatus>('sandbox/recheck')
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 405)) {
        const info = await get<AppInfo>('app?refresh=1')
        return (
          info.tools?.sandbox ?? {
            available: false,
            runtime: null,
            daemon_running: false,
            cached_presets: [],
            presets: [],
          }
        )
      }
      throw e
    }
  },
  uninstallTool: (name: string) => del<{ ok: boolean; tool: string; removed: boolean }>(`tools/${enc(name)}`),
  testProvider: (id: string) => post<ProviderTest>(`providers/${enc(id)}/test`),
  signIn: (id: string) => post<null>(`providers/${enc(id)}/signin`),

  // phone access (docs/api.md, "Phone access")
  remote: (refresh = false) => get<RemoteStatus>(refresh ? 'remote?refresh=1' : 'remote'),
  saveRemote: (b: { enabled?: boolean; port?: number; hosts?: string[]; local_only?: boolean }) => put<RemoteStatus>('remote', b),
  newPairing: (scope: DeviceScope) => post<Pairing>('remote/pairing', { scope }),
  cancelPairing: () => del<null>('remote/pairing'),
  renameDevice: (id: string, name: string) => put<RemoteStatus>(`remote/devices/${enc(id)}`, { name }),
  revokeDevice: (id: string) => del<RemoteStatus>(`remote/devices/${enc(id)}`),
  pair: (code: string, name: string) => post<DeviceInfo>('remote/pair', { code, name }),
  unpair: () => del<null>('remote/session'),

  // courses
  courses: () => get<CourseCard[]>('courses'),
  candidates: () => get<CourseCandidate[]>('courses/candidates'),
  createCourse: (body: NewCourse) => post<CourseDetail>('courses', body),
  course: (id: string) => get<CourseDetail>(studyPaths.course(id)),
  prefetchCourse: (id: string) => prefetchPath(studyPaths.course(id)),
  updateCourse: (id: string, body: Partial<Course> & { mission?: string; folder?: string }) => put<CourseDetail>(c(id), body),
  deleteCourse: (id: string, opts?: { force?: boolean; delete_folder?: boolean }) => {
    const q: string[] = []
    if (opts?.force) q.push('force=true')
    if (opts?.delete_folder) q.push('delete_folder=true')
    return del<DeleteResponse>(`${c(id)}${q.length ? `?${q.join('&')}` : ''}`)
  },
  repairCourse: (id: string) => post<RepairResponse>(`${c(id)}/repair`),
  searchCourse: (id: string, q: string, k?: number, lessons?: string[]) => {
    const params = [`q=${enc(q)}`]
    if (k != null) params.push(`k=${enc(String(k))}`)
    if (lessons?.length) params.push(`lessons=${enc(lessons.join(','))}`)
    return get<CourseSearchResponse>(`${c(id)}/search?${params.join('&')}`)
  },
  materials: (id: string, path = '') => get<MaterialsListing>(`${c(id)}/materials?path=${enc(path)}`),
  glossary: (id: string) => get<Glossary>(studyPaths.glossary(id)),
  createGlossaryTerm: (id: string, body: GlossaryTermInput) => post<GlossaryTerm>(`${c(id)}/glossary/terms`, body),
  updateGlossaryTerm: (id: string, tid: string, body: Partial<GlossaryTermInput>) => put<GlossaryTerm>(`${c(id)}/glossary/terms/${enc(tid)}`, body),
  deleteGlossaryTerm: (id: string, tid: string) => del<DeleteResponse>(`${c(id)}/glossary/terms/${enc(tid)}`),
  digests: (id: string) => get<DigestFile[]>(`${c(id)}/digests`),
  deleteDigest: (id: string, path: string) => del<DeleteResponse>(`${c(id)}/digests?path=${enc(path)}`),
  files: (id: string) => get<MaterialsOverview>(`${c(id)}/files`),
  uploadCourseFiles: (id: string, files: File[], opts?: { role?: MaterialRole | ''; folder?: string }) => {
    const fd = new FormData()
    if (opts?.role) fd.append('role', opts.role)
    if (opts?.folder) fd.append('folder', opts.folder)
    for (const f of files) fd.append('files[]', f, f.name)
    return post<{ files: { path: string; size: number }[] }>(`${c(id)}/files`, fd)
  },
  setFileRole: (id: string, path: string, role: MaterialRole | '') => put<MaterialsOverview>(`${c(id)}/files/role`, { path, role }),
  prepareDigests: (id: string) => post<{ jobs: string[] }>(`${c(id)}/digests`),
  resources: (id: string) => get<{ markdown: string }>(`${c(id)}/resources`),
  updateResources: (id: string, markdown: string) => put<{ markdown: string }>(`${c(id)}/resources`, { markdown }),
  deleteResources: (id: string) => del<DeleteResponse>(`${c(id)}/resources`),
  records: (id: string) => get<LearningRecord[]>(`${c(id)}/records`),
  createRecord: (id: string, body: RecordInput) => post<LearningRecord>(`${c(id)}/records`, body),
  updateRecord: (id: string, rid: string, body: Partial<RecordInput>) => put<LearningRecord>(`${c(id)}/records/${enc(rid)}`, body),
  deleteRecord: (id: string, rid: string) => del<DeleteResponse>(`${c(id)}/records/${enc(rid)}`),
  references: (id: string) => get<ReferenceEntry[]>(studyPaths.references(id)),
  reference: (id: string, slug: string, lang?: Lang) => get<ReferenceSheet>(studyPaths.reference(id, slug, lang)),
  createReference: (id: string, body: ReferenceInput) => post<ReferenceSheet>(`${c(id)}/reference`, body),
  updateReference: (id: string, slug: string, body: ReferenceInput) => put<ReferenceSheet>(`${c(id)}/reference/${enc(slug)}`, body),
  deleteReference: (id: string, slug: string, lang?: Lang) => del<DeleteResponse>(`${c(id)}/reference/${enc(slug)}${lang ? `?lang=${lang}` : ''}`),
  /** what a phone saves to read the course offline */
  offlineManifest: (id: string) => get<OfflineManifest>(studyPaths.offline(id)),

  // lessons & modules
  lesson: (id: string, lid: string) => get<LessonDetail>(studyPaths.lesson(id, lid)),
  prefetchLesson: (id: string, lid: string) => prefetchPath(studyPaths.lesson(id, lid)),
  createLesson: (id: string, body: CreateLessonBody) => post<LessonDetail>(`${c(id)}/lessons`, body),
  updateLesson: (id: string, lid: string, body: UpdateLessonBody) =>
    put<LessonDetail>(l(id, lid), body),
  deleteLesson: (id: string, lid: string, force = false) =>
    del<DeleteResponse>(`${l(id, lid)}${force ? '?force=true' : ''}`),
  updateModule: (id: string, mid: string, body: { title: Text }) =>
    put<CourseDetail>(`${c(id)}/syllabus/modules/${enc(mid)}`, body),
  deleteModule: (id: string, mid: string, force = false) =>
    del<DeleteResponse>(`${c(id)}/syllabus/modules/${enc(mid)}${force ? '?force=true' : ''}`),
  reorderSyllabus: (id: string, modules: SyllabusOrderModule[]) =>
    put<{ ok: true }>(`${c(id)}/syllabus/order`, { modules }),
  saveProgress: (id: string, lid: string, body: ProgressUpdate) =>
    put<LessonProgress>(`${l(id, lid)}/progress`, body),
  createThread: (id: string, lid: string, body: NewThread) => post<Thread>(`${l(id, lid)}/threads`, body),
  updateThread: (id: string, lid: string, tid: string, text: string, messageIndex?: number) =>
    put<Thread>(
      `${l(id, lid)}/threads/${enc(tid)}`,
      messageIndex != null ? { text, message_index: messageIndex } : { text },
    ),
  replyThread: (id: string, lid: string, tid: string, text: string) =>
    post<Thread>(`${l(id, lid)}/threads/${enc(tid)}/messages`, { text }),
  deleteThread: (id: string, lid: string, tid: string) =>
    del<DeleteResponse>(`${l(id, lid)}/threads/${enc(tid)}`),
  resetTutor: (id: string, lid: string) => del<{ ok: true }>(`${l(id, lid)}/tutor`),
  diagramVariants: (course: string, lesson: string, name: string) =>
    get<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/variants`),
  redrawDiagram: (course: string, lesson: string, name: string, body: { preset: string; note?: string; lang?: Lang }) =>
    post<Job>(`${l(course, lesson)}/diagrams/${enc(name)}/redraw`, body),
  setActiveDiagramVariant: (course: string, lesson: string, name: string, active: string) =>
    put<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/active`, { active }),
  deleteDiagramVariant: (course: string, lesson: string, name: string, vid: string) =>
    del<DiagramVariantsManifest>(`${l(course, lesson)}/diagrams/${enc(name)}/variants/${enc(vid)}`),
  drillDiagram: (course: string, lesson: string, name: string) =>
    post<Attempt>(`${l(course, lesson)}/diagrams/${enc(name)}/drill`),

  // exam
  examSummary: (id: string) => get<ExamSummary>(studyPaths.examSummary(id)),
  /** marks syllabus lessons as skipped (or not) */
  setSkipped: (id: string, lessons: string[], skip: boolean) =>
    put<{ skipped: string[] }>(`${c(id)}/skipped`, { lessons, skip }),
  createAttempt: (id: string, body: NewAttempt) => post<Attempt>(`${c(id)}/exam/attempts`, body),
  attempt: (id: string, aid: string) => get<Attempt>(a(id, aid)),
  updateAttemptDraft: (id: string, aid: string, body: SubmitBody) =>
    put<Attempt>(a(id, aid), body),
  deleteAttempt: (id: string, aid: string, force = false) =>
    del<DeleteResponse>(`${a(id, aid)}${force ? '?force=true' : ''}`),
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
    del<DeleteResponse>(`${a(id, aid)}/scans/${enc(file)}`),
  grade: (id: string, aid: string) => post<Job>(`${a(id, aid)}/grade`),
  runExamCode: (id: string, aid: string, item: number, code: string) =>
    post<ExecResult>(`${a(id, aid)}/run`, { item, code }),
  examExport: (id: string) => get<ExamExport>(`${c(id)}/exam/export`),
  examImport: (id: string, bundle: unknown) => post<{ added: number }>(`${c(id)}/exam/import`, bundle),

  // #slice packages
  // packages (.carrel): owner only, a paired device gets 403
  inspectPackage: (file: File) => request<Inspected>('POST', 'import/inspect', file),
  importPackage: (file: File, o: { target: string; name?: string; overwrite?: boolean }) => request<ImportResult>('POST', `import?${importQuery(o)}`, file),
  pendingImports: () => get<PendingPackage[]>('imports/pending'),
  importPending: (o: { path: string; target?: string; name?: string; overwrite?: boolean }) => post<ImportResult>('imports/pending/import', o),
  deletePendingImport: (path: string) => del<DeleteResponse>(`imports/pending?path=${enc(path)}`),
  // #end packages

  // jobs
  startJob: (body: NewJob) => post<Job>('jobs', body),
  jobs: (course?: string) => get<Job[]>(`jobs${course ? `?course=${enc(course)}` : ''}`),
  job: (jid: string) => get<Job>(`jobs/${enc(jid)}`),
  cancelJob: (jid: string) => post<Job>(`jobs/${enc(jid)}/cancel`),
  deleteJob: (jid: string, force = false) => del<DeleteResponse>(`jobs/${enc(jid)}${force ? '?force=true' : ''}`),
  clearFinishedJobs: () => del<{ ok: boolean; removed: number }>('jobs'),
  // #slice changelog
  changelog: () => get<{ version: string; markdown: string }>('changelog'),
  // #end changelog
  // #slice analytics
  usage: () => get<UsageReport>('usage'),
  analytics: (params: AnalyticsQuery = {}) => {
    const q = Object.entries(params).filter(([, v]) => Boolean(v)).map(([k, v]) => `${k}=${enc(String(v))}`)
    return get<AnalyticsReport>(`analytics${q.length ? `?${q.join('&')}` : ''}`)
  },
  // #end analytics
  report: (job?: string) => get<{ to: string; tag: string; details: string }>(`report${job ? `?job=${enc(job)}` : ''}`),
  /** Runs a failed or cancelled AI task again; empty provider/model uses settings. */
  resumeJob: (jid: string, body: { provider?: string; model?: string } = {}) => post<Job>(`jobs/${enc(jid)}/resume`, body),
  debugLogs: (params?: { level?: string; component?: string; limit?: number }) => {
    const q = Object.entries(params ?? {}).filter(([, v]) => v != null && v !== '').map(([k, v]) => `${k}=${enc(String(v))}`)
    return get<DebugLogsResponse>(`debug/logs${q.length ? `?${q.join('&')}` : ''}`)
  },
}

export const EVENTS_URL = `${API_BASE}/events`

// #slice assistant
/** Streams a chat turn via POST /api/chat/turn using fetch + ReadableStream SSE parsing. */
export async function streamChatTurn(
  body: ChatTurnRequest,
  onEvent: (ev: ChatStreamEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  if (net.offline || net.browserOffline) {
    throw new ApiError(0, 'You are currently offline; assistant requests require a connection.', undefined, {
      code: 'OFFLINE',
      hint: 'Check that Carrel is running and your connection is restored, then try again.',
    })
  }
  const res = await fetch(`${API_BASE}/chat/turn`, {
    method: 'POST',
    headers: {
      Accept: 'text/event-stream',
      'Content-Type': 'application/json',
      'X-Carrel': '1',
    },
    body: JSON.stringify(body),
    signal,
  })
  if (!res.ok) {
    const reqId = res.headers.get('X-Request-Id') ?? undefined
    const text = await res.text()
    let data: Record<string, unknown> | null = null
    if (text) {
      try {
        const parsed: unknown = JSON.parse(text)
        if (parsed && typeof parsed === 'object') data = parsed as Record<string, unknown>
      } catch {
        data = null
      }
    }
    const msg =
      (typeof data?.message === 'string' && data.message) ||
      (typeof data?.error === 'string' && data.error) ||
      res.statusText ||
      `HTTP ${res.status}`
    throw new ApiError(res.status, msg, reqId, {
      code: typeof data?.code === 'string' ? data.code : undefined,
      hint: typeof data?.hint === 'string' ? data.hint : undefined,
    })
  }
  if (!res.body) {
    throw new ApiError(0, 'Streaming response body is empty', undefined, { code: 'EMPTY_STREAM' })
  }
  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  let buffer = ''
  let eventName = ''
  let dataLines: string[] = []

  const flush = () => {
    if (!dataLines.length) {
      eventName = ''
      return
    }
    const raw = dataLines.join('\n')
    const name = eventName || 'message'
    eventName = ''
    dataLines = []
    if (!raw) return
    let parsed: Record<string, unknown> = {}
    try {
      const val: unknown = JSON.parse(raw)
      if (val && typeof val === 'object') parsed = val as Record<string, unknown>
    } catch {
      if (name === 'error') onEvent({ type: 'error', message: raw })
      return
    }
    if (name === 'thinking') {
      onEvent({
        type: 'thinking',
        text: typeof parsed.text === 'string' ? parsed.text : '',
        delta: Boolean(parsed.delta),
        duration_ms: typeof parsed.duration_ms === 'number' ? parsed.duration_ms : null,
      })
    } else if (name === 'activity') {
      onEvent({
        type: 'activity',
        kind: typeof parsed.kind === 'string' ? parsed.kind : 'info',
        text: typeof parsed.text === 'string' ? parsed.text : '',
        phase: typeof parsed.phase === 'string' ? parsed.phase : 'info',
      })
    } else if (name === 'delta') {
      onEvent({ type: 'delta', text: typeof parsed.text === 'string' ? parsed.text : '' })
    } else if (name === 'tool_call') {
      const rawArgs = parsed.arguments
      let args: Record<string, unknown> = {}
      if (typeof rawArgs === 'string') {
        try {
          const p: unknown = JSON.parse(rawArgs)
          if (p && typeof p === 'object' && !Array.isArray(p)) args = p as Record<string, unknown>
        } catch {
          args = {}
        }
      } else if (rawArgs && typeof rawArgs === 'object' && !Array.isArray(rawArgs)) {
        args = rawArgs as Record<string, unknown>
      }
      onEvent({
        type: 'tool_call',
        id: typeof parsed.id === 'string' ? parsed.id : '',
        name: typeof parsed.name === 'string' ? parsed.name : '',
        arguments: args,
      })
    } else if (name === 'usage') {
      onEvent({
        type: 'usage',
        input_tokens: typeof parsed.input_tokens === 'number' ? parsed.input_tokens : 0,
        output_tokens: typeof parsed.output_tokens === 'number' ? parsed.output_tokens : 0,
        cache_read_tokens: typeof parsed.cache_read_tokens === 'number' ? parsed.cache_read_tokens : 0,
      })
    } else if (name === 'session') {
      onEvent({
        type: 'session',
        provider: typeof parsed.provider === 'string' ? parsed.provider : '',
        session_id: typeof parsed.session_id === 'string' ? parsed.session_id : null,
        resumed: Boolean(parsed.resumed),
        reset: Boolean(parsed.reset),
      })
    } else if (name === 'done') {
      onEvent({ type: 'done' })
    } else if (name === 'error') {
      onEvent({
        type: 'error',
        message: typeof parsed.message === 'string' ? parsed.message : 'Assistant stream error',
        code: typeof parsed.code === 'string' ? parsed.code : undefined,
      })
    }
  }

  try {
    while (true) {
      const { value, done } = await reader.read()
      if (done) break
      buffer += decoder.decode(value, { stream: true })
      const lines = buffer.split(/\r?\n/)
      buffer = lines.pop() ?? ''
      for (const line of lines) {
        if (line === '') {
          flush()
        } else if (line.startsWith(':')) {
          // comment / heartbeat
        } else if (line.startsWith('event:')) {
          eventName = line.slice(6).trim()
        } else if (line.startsWith('data:')) {
          dataLines.push(line.slice(5).replace(/^ /, ''))
        }
      }
    }
    buffer += decoder.decode()
    if (buffer.trim()) {
      for (const line of buffer.split(/\r?\n/)) {
        if (line.startsWith('event:')) eventName = line.slice(6).trim()
        else if (line.startsWith('data:')) dataLines.push(line.slice(5).replace(/^ /, ''))
      }
    }
    flush()
  } finally {
    reader.releaseLock()
  }
}

/** Best-effort cleanup of a thread's server-side isolated CLI session dir. */
export async function deleteChatThread(threadId: string): Promise<void> {
  if (!threadId || net.offline || net.browserOffline || typeof fetch === 'undefined') return
  try {
    await fetch(`${API_BASE}/chat/threads/${encodeURIComponent(threadId)}`, {
      method: 'DELETE',
      headers: { 'X-Carrel': '1' },
    })
  } catch {
    /* ignore cleanup failures */
  }
}
// #end assistant

/** Check GitHub Releases for a newer Carrel version (Owner-only, cached 15 min). */
export async function checkUpdate(force = false): Promise<import('./types').UpdateStatus> {
  const qs = force ? '?force=1' : ''
  const res = await fetch(`${API_BASE}/update/check${qs}`, {
    method: 'GET',
    headers: { 'X-Carrel': '1' },
  })
  if (!res.ok) throw new Error(`HTTP ${res.status}`)
  return await res.json()
}
