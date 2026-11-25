// Dev-only in-browser mock of the Carrel API (npm run dev:mock).
// Patches window.fetch for /api/* and replaces EventSource with a local bus,
// so every screen can be exercised without the Go backend.
import type { Attempt, ImportTarget, Job, JobLogEntry, JobType, Manifest, PackageKind, Pairing, ServerEvent, Thread } from '../api/types'
import type { AnalyticsQuery } from '../api/analytics'
import { buildAnalyticsReport, filterAnalytics } from '../api/analytics'
import * as F from './fixtures'
import { urlHooks } from '../api/client'
import CHANGELOG from '../../../CHANGELOG.md?raw'

type Handler = (m: RegExpMatchArray, body: any, url: URL) => unknown | Promise<unknown>
const routes: [string, RegExp, Handler][] = []
const on = (method: string, path: string, h: Handler) =>
  routes.push([method, new RegExp('^' + path.replace(/:\w+/g, '([^/]+)') + '$'), h])

const listeners = new Set<(e: ServerEvent) => void>()
const emit = (e: ServerEvent) => setTimeout(() => listeners.forEach((l) => l(e)), 0)
const now = () => new Date().toISOString()
const dec = decodeURIComponent

class HttpError extends Error {
  status: number
  constructor(status: number, msg: string) {
    super(msg)
    this.status = status
  }
}
const course = (id: string) => {
  const c = F.courses.find((x) => x.id === dec(id))
  if (!c) throw new HttpError(404, `unknown course: ${dec(id)}`)
  return c
}

// ---------------------------------------------------------------- jobs simulation
const jobs = new Map<string, Job>(F.jobs.map((j) => [j.id, { ...j }]))
const logs = new Map<string, JobLogEntry[]>()
for (const [id, l] of Object.entries(F.jobLogs)) logs.set(id, l.map((e) => ({ t: now(), ...e })))
let seq = 100

function log(id: string, kind: JobLogEntry['kind'], text: string) {
  const entry = { t: now(), kind, text }
  logs.set(id, [...(logs.get(id) ?? []), entry])
  emit({ type: 'job.log', id, entry })
}
function update(j: Job) {
  jobs.set(j.id, j)
  emit({ type: 'job', job: { ...j } })
}
const TITLES: Record<JobType, (p: Record<string, unknown>) => string> = {
  'course.plan': () => 'Planning the course',
  'lesson.create': (p) => (p.lesson ? `Writing lesson: ${p.lesson}` : p.topic ? `Writing lesson: ${p.topic}` : 'Writing a focused lesson'),
  'lesson.translate': (p) => `Translating ${p.lesson} to ${p.to}`,
  'thread.answer': () => 'Answering your question',
  'bank.build': () => 'Writing exam questions',
  'bank.extend': () => 'Writing more exam questions',
  'exam.grade': (p) => `Grading exam ${p.attempt}`,
  'reference.create': (p) => `Reference sheet: ${p.topic}`,
  'resources.find': () => 'Finding sources',
  'materials.digest': (p) => `Preparing course file: ${p.file}`,
  'materials.classify': () => 'Sorting new course files',
  'diagram.redraw': (p) => `Redrawing diagram: ${p.name ?? ''}`,
  'tools.plantuml': () => 'Installing PlantUML',
  'tools.d2': () => 'Installing D2',
  'tools.pdf': () => 'Installing PDF tools',
}
const SCRIPT = [
  ['info', 'Started claude (opus)'],
  ['tool', 'Read study/course.json'],
  ['tool', 'Read study/syllabus.json'],
  ['text', 'Reading the course files for this part…'],
  ['tool', 'Read 5-DistributedTransactions.pdf'],
  ['tool', 'Write study/lessons/…'],
  ['tool', 'Bash carrel validate'],
  ['info', 'validate: OK'],
] as const

function runJob(type: JobType, courseId: string, params: Record<string, unknown>, ms = 9000, onDone?: (j: Job) => void): Job {
  const id = `j-${++seq}`
  const j: Job = { id, type, course: courseId, params, title: TITLES[type](params), status: 'queued', created: now(), provider: 'claude', model: 'opus' }
  update(j)
  setTimeout(() => update({ ...jobs.get(id)!, status: 'running', started: now() }), 600)
  const step = ms / (SCRIPT.length + 1)
  SCRIPT.forEach(([k, t], i) => setTimeout(() => jobs.get(id)?.status === 'running' && log(id, k, t), 800 + i * step))
  setTimeout(() => {
    const cur = jobs.get(id)!
    if (cur.status !== 'running') return
    const done: Job = { ...cur, status: 'done', finished: now(), result: { summary: 'Done in the mock: nothing was really written.', changed: [] } }
    update(done)
    onDone?.(done)
  }, ms)
  return j
}

// keep the fixture jobs alive
setInterval(() => {
  for (const j of jobs.values()) {
    if (j.id === 'j-thread-2' && j.status === 'running') log(j.id, 'text', ['Counting the forced writes per site…', 'Checking slide 25 for the log records…', 'Writing a worked example with three sites…'][Math.floor(Math.random() * 3)])
    if (j.id === 'j-plan-art' && j.status === 'running') log(j.id, 'tool', ['WebFetch nationalgallery.org.uk', 'Read study/resources.md', 'Write study/syllabus.json'][Math.floor(Math.random() * 3)])
  }
}, 4000)

// ---------------------------------------------------------------- app
on('GET', 'app', () => F.appInfo)
on('PUT', 'app/settings', (_m, b) => {
  F.appInfo.settings = { ...F.appInfo.settings, ...b }
  return F.appInfo
})
on('POST', 'app/library', (_m, b) => {
  const name = String(b.path).split(/[\\/]/).filter(Boolean).pop() ?? b.path
  F.appInfo.library = { path: b.path, name }
  F.appInfo.recent_libraries = [b.path, ...F.appInfo.recent_libraries.filter((p) => p !== b.path)].slice(0, 5)
  return F.appInfo
})
on('GET', 'fs/dirs', (_m, _b, url) => {
  const p = url.searchParams.get('path') ?? ''
  if (!p) return { path: '', parent: '', dirs: ['C:\\Users\\learner', 'C:\\', 'D:\\'] }
  const kids = ['Documents', 'Studies', 'Desktop', 'Downloads'].map((d) => `${p.replace(/\\$/, '')}\\${d}`)
  const parts = p.replace(/\\$/, '').split('\\')
  return { path: p, parent: parts.length > 1 ? parts.slice(0, -1).join('\\') || '' : '', dirs: kids }
})
on('POST', 'tools/plantuml/install', () => {
  return runJob('tools.plantuml', '', {}, 4000, () => (F.appInfo.plantuml = { ...F.appInfo.plantuml, jar: true, jar_version: '1.2025.10' }))
})
on('POST', 'tools/d2/install', () => {
  return runJob('tools.d2', '', {}, 4000, () => {
    if (F.appInfo.tools) F.appInfo.tools.d2 = { installed: true, managed: true, version: '0.7.0' }
  })
})
on('POST', 'tools/pdf/install', () => {
  return runJob('tools.pdf', '', {}, 4000, () => {
    if (F.appInfo.tools) F.appInfo.tools.pdf = { installed: true, backend: 'poppler', managed: true, version: '25.03.0', auto_installable: true }
  })
})

// ---------------------------------------------------------------- courses
on('GET', 'courses', () => F.courses.map(({ mission: _m, syllabus: _s, weak_concepts: _w, ...card }) => card))
on('GET', 'courses/candidates', () => F.candidates)
on('POST', 'courses', (_m, b) => {
  const c = {
    id: b.folder, title: b.title, short: b.short ?? '', color: b.color, icon: b.icon, languages: b.languages, primary_language: b.primary_language,
    mode: b.mode, materials: b.materials ?? [], restricted: F.candidates.find((x) => x.folder === b.folder)?.restricted ?? false,
    level: b.level, exam_date: b.exam_date, created: now(),
    stats: { lessons_planned: 0, lessons_ready: 0, lessons_done: 0, concepts: 0, due: 0, mastery: 0 },
    running_jobs: b.plan_now ? 1 : 0,
    mission: `## Why\n${b.mission.why}\n\n## Goal\n${b.mission.goal}\n\n## Constraints\n${b.mission.constraints}`,
    syllabus: { modules: [] }, weak_concepts: [],
  }
  F.courses.push(c)
  if (b.plan_now) runJob('course.plan', c.id, {}, 12000)
  return c
})
let mockGenIdx = 0
const MOCK_GENERATED_SVGS = [
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 21 7 21 17 12 22 3 17 3 7"/><circle cx="12" cy="12" r="3"/><line x1="12" y1="2" x2="12" y2="9"/><line x1="21" y1="17" x2="14.6" y2="13.5"/><line x1="3" y1="17" x2="9.4" y2="13.5"/></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="5" r="2.5"/><circle cx="5.5" cy="18" r="2.5"/><circle cx="18.5" cy="18" r="2.5"/><path d="M10.8 7.2 6.7 15.8M13.2 7.2l4.1 8.6M8 18h8"/></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5V5a2 2 0 0 1 2-2h11a1 1 0 0 1 1 1v16"/><path d="M6 17h12"/><path d="M8 7h6"/><path d="M8 11h4"/><circle cx="17.5" cy="18.5" r="2.5"/></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v18"/><path d="M3 12h18"/><circle cx="12" cy="12" r="8"/><path d="M7.5 7.5c3 2.5 6 2.5 9 0"/><path d="M7.5 16.5c3-2.5 6-2.5 9 0"/></svg>',
]
on('POST', 'icons/generate', async () => {
  await new Promise((r) => setTimeout(r, 450))
  const svg = MOCK_GENERATED_SVGS[mockGenIdx++ % MOCK_GENERATED_SVGS.length]
  return { icon: `svg:${svg}` }
})
on('POST', 'ai/polish', async (_m, b) => {
  await new Promise((r) => setTimeout(r, 350))
  const raw = typeof b.text === 'string' ? b.text : ''
  const tidy = raw
    .trim()
    .replace(/[\t ]+/g, ' ')
    .replace(/\s+([,.;:!?])/g, '$1')
    .replace(/([.!?])(?=[A-ZÀ-ÖØ-Þ])/g, '$1 ')
  return { text: tidy ? tidy[0].toLocaleUpperCase() + tidy.slice(1) : tidy }
})
on('GET', 'courses/:id', (m) => course(m[1]))
on('PUT', 'courses/:id', (m, b) => {
  const c = course(m[1])
  Object.assign(c, b)
  return c
})
on('GET', 'courses/:id/materials', (_m, _b, url) => {
  const p = url.searchParams.get('path') ?? ''
  return p
    ? { path: p, entries: [{ name: 'week-1.md', dir: false, size: 3200, ext: '.md' }] }
    : {
        path: '',
        entries: [
          { name: 'exercises', dir: true, size: 0, ext: '' },
          { name: '1-QueryEvaluation.pdf', dir: false, size: 2_400_000, ext: '.pdf' },
          { name: '4-QueryCaching.pdf', dir: false, size: 1_100_000, ext: '.pdf' },
          { name: '5-DistributedTransactions.pdf', dir: false, size: 3_800_000, ext: '.pdf' },
        ],
      }
})
on('GET', 'courses/:id/glossary', (m) => (dec(m[1]) === 'GDGE' ? F.glossary : { terms: [] }))
on('GET', 'courses/:id/resources', (m) => ({ markdown: dec(m[1]) === 'GDGE' ? F.resources : '' }))
on('GET', 'courses/:id/records', (m) => (dec(m[1]) === 'GDGE' ? F.records : []))
on('GET', 'courses/:id/reference', (m) => (dec(m[1]) === 'GDGE' ? F.references : []))
on('GET', 'courses/:id/reference/:slug', (m, _b, url) => ({ slug: m[2], lang: url.searchParams.get('lang') ?? 'en', markdown: F.referenceMd[dec(m[2])] ?? '# Missing' }))

// ---------------------------------------------------------------- lessons
const lessonOf = (m: RegExpMatchArray) => {
  const key = `${dec(m[1])}/${dec(m[2])}`
  const l = F.lessons[key]
  if (!l) throw new HttpError(404, `no lesson ${dec(m[2])}`)
  return l
}
on('GET', 'courses/:id/lessons/:lid', (m) => {
  const l = lessonOf(m)
  // One lesson left half written, for the "Finish this lesson" banner.
  return dec(m[2]) === '0003-acid-distributed' && !repaired.has(dec(m[2]))
    ? { ...l, problems: ['lessons/0003/lesson.en.md:88: quiz without id', 'lessons/0003/lesson.en.md:88: no prompt'] }
    : l
})
const repaired = new Set<string>()
on('PUT', 'courses/:id/skipped', (m, b) => {
  const c = course(m[1])
  for (const mod of c.syllabus.modules) for (const l of mod.lessons) if (b.lessons.includes(l.id)) l.skipped = b.skip || undefined
  emit({ type: 'changed', course: c.id, what: 'syllabus' })
  return { skipped: c.syllabus.modules.flatMap((x) => x.lessons.filter((l) => l.skipped).map((l) => l.id)) }
})
on('PUT', 'courses/:id/lessons/:lid/progress', (m, b) => {
  const l = lessonOf(m)
  if (b.status) {
    l.progress.status = b.status
    if (b.status === 'done') {
      l.status = 'done'
      l.progress.completed = now()
    }
  }
  for (const [k, v] of Object.entries(b.quiz ?? {})) l.progress.quiz[k] = { ...(v as object), at: now() } as never
  return l.progress
})
function answerLater(m: RegExpMatchArray, th: Thread) {
  const l = lessonOf(m)
  const j = runJob('thread.answer', dec(m[1]), { lesson: dec(m[2]), thread: th.id }, 6000, (done) => {
    th.status = 'answered'
    th.messages.push({
      role: 'tutor',
      text: `Here is another way to see it.\n\nPicture **three** sites $A$, $B$, $C$. Each one has promised to commit, so none can back out alone. Until the coordinator speaks, they wait.\n\n> [!TIP]\n> Ask yourself: *who knows the decision right now?*`,
      at: now(),
      job: done.id,
    })
    emit({ type: 'changed', course: dec(m[1]), what: 'threads', id: l.meta.id })
  })
  return j
}
on('POST', 'courses/:id/lessons/:lid/threads', (m, b) => {
  const l = lessonOf(m)
  const th: Thread = { id: `t-${Date.now().toString(36)}`, kind: b.kind, lang: b.lang, anchor: b.anchor, status: 'pending', messages: [{ role: 'learner', text: b.text, at: now() }], created: now() }
  l.threads.push(th)
  answerLater(m, th)
  return th
})
on('POST', 'courses/:id/lessons/:lid/threads/:tid/messages', (m, b) => {
  const l = lessonOf(m)
  const th = l.threads.find((t) => t.id === dec(m[3]))
  if (!th) throw new HttpError(404, 'no thread')
  th.messages.push({ role: 'learner', text: b.text, at: now() })
  th.status = 'pending'
  delete th.error
  answerLater(m, th)
  return th
})
on('DELETE', 'courses/:id/lessons/:lid/tutor', () => ({ ok: true }))
on('DELETE', 'courses/:id/lessons/:lid/threads/:tid', (m) => {
  const l = lessonOf(m)
  l.threads = l.threads.filter((t) => t.id !== dec(m[3]))
  return { ok: true }
})

// ---------------------------------------------------------------- exam
const EMPTY_SUMMARY = { course: '', topics: [], concepts: [], attempts: [], calibration: {}, due: 0, new: 0, total: 0 }
on('GET', 'courses/:id/exam/summary', (m) => (dec(m[1]) === 'GDGE' ? F.examSummary : { ...EMPTY_SUMMARY, course: dec(m[1]) }))
on('POST', 'courses/:id/exam/attempts', (_m, b) => {
  const id = `${new Date().toISOString().slice(0, 16).replace(/[-:T]/g, '').replace(/^(\d{8})/, '$1-')}-${Math.random().toString(16).slice(2, 6)}`
  const a = F.freshAttempt(id, b.kind ?? 'exam', b.lang ?? 'en', b.mode ?? 'screen', b.kind === 'relearn' ? 2 : Math.min(b.count ?? 4, 5))
  F.attempts[id] = a
  return a
})
const attemptOf = (m: RegExpMatchArray): Attempt => {
  const a = F.attempts[dec(m[2])]
  if (!a) throw new HttpError(404, 'no attempt')
  return a
}
on('GET', 'courses/:id/exam/attempts/:aid', (m) => attemptOf(m))
on('POST', 'courses/:id/exam/attempts/:aid/start', (m) => {
  const a = attemptOf(m)
  a.started ??= now()
  return a
})
on('POST', 'courses/:id/exam/attempts/:aid/submit', (m, b) => {
  const a = attemptOf(m)
  a.finished = now()
  let pending = 0
  for (const x of b.items ?? []) {
    const it = a.items.find((i) => i.n === x.n)
    if (it) {
      it.answer = x.answer
      it.grading = it.q.has_text ? { status: 'pending' } : null
      if (it.q.has_text) pending++
    }
  }
  if (a.mode === 'paper') {
    a.needs_transcription = true
    pending = a.items.length
  }
  if (a.kind === 'sprint' && pending === 0) {
    // Instant zero-token auto-grade in mock mode too.
    const ref = F.attempts['20261121-1015-sp01']
    a.status = 'graded'
    let pts = 0
    let max = 0
    a.items = a.items.map((it) => {
      const src = ref.items.find((r) => r.variant === it.variant)
      max += it.points
      if (src) {
        const matched = JSON.stringify(it.answer?.choice) === JSON.stringify(src.q.key)
        const p = matched ? it.points : 0
        pts += p
        return { ...src, n: it.n, answer: it.answer, auto: { pts: p, max: it.points }, grading: null }
      }
      return it
    })
    a.score = { pts, max, on20: max ? Math.round((2000 * pts) / max) / 100 : 0, pending_items: 0 }
    emit({ type: 'changed', course: dec(m[1]), what: 'exam' })
    return a
  }
  a.status = 'submitted'
  a.score = { pts: 0, max: a.items.reduce((s, i) => s + i.points, 0), on20: 0, pending_items: a.items.length }
  if (F.appInfo.settings.auto_grade) gradeJob(m)
  return a
})
on('POST', 'courses/:id/exam/attempts/:aid/abandon', (m) => {
  delete F.attempts[dec(m[2])]
  return { ok: true }
})
on('POST', 'courses/:id/exam/attempts/:aid/contest', (m, b) => {
  const a = attemptOf(m)
  const it = a.items.find((i) => i.n === b.n)!
  it.contest = { note: b.note, at: now() }
  a.status = 'submitted'
  gradeJob(m)
  return a
})
on('POST', 'courses/:id/exam/attempts/:aid/scans', (_m, b: FormData) => ({ files: b.getAll('files[]').map((f) => (f as File).name) }))
function gradeJob(m: RegExpMatchArray) {
  const running = [...jobs.values()].find((j) => j.type === 'exam.grade' && j.params.attempt === dec(m[2]) && (j.status === 'running' || j.status === 'queued'))
  if (running) return running
  return runJob('exam.grade', dec(m[1]), { attempt: dec(m[2]) }, 8000, () => {
    const real = F.attempts['20261113-1802-ab12']
    const a = attemptOf(m)
    a.status = 'graded'
    a.needs_transcription = false
    a.items = a.items.map((it) => {
      const src = real.items.find((r) => r.concept === it.concept) ?? real.items[0]
      return { ...src, n: it.n, answer: { ...(src.answer ?? {}), ...(it.answer ?? {}) } }
    })
    a.score = { pts: 9, max: 14, on20: 12.86, pending_items: 0 }
    emit({ type: 'changed', course: dec(m[1]), what: 'exam' })
  })
}
on('POST', 'courses/:id/exam/attempts/:aid/grade', (m) => gradeJob(m))
on('GET', 'courses/:id/exam/export', (m) => ({ course: dec(m[1]), exported: now(), progress: {}, attempts: Object.values(F.attempts) }))
on('POST', 'courses/:id/exam/import', () => ({ added: 0 }))

// ---------------------------------------------------------------- packages (.carrel)
const pkgKind = (name: string): PackageKind => (/lesson/i.test(name) ? 'lesson' : /exam|bank/i.test(name) ? 'exam' : 'course')

/** Where a package can go, with the verdicts the backend gives. */
function pkgTargets(m: Manifest) {
  const list: ImportTarget[] = F.courses.map((c) => ({
    target: c.id,
    possible: m.kind !== 'course',
    reason: m.kind === 'course' ? 'conflict: this folder is already a course' : undefined,
    lesson: m.kind === 'lesson' ? `${m.lesson}-shared` : undefined,
  }))
  list.push({
    target: 'new',
    name: m.kind === 'course' ? m.course.title : undefined,
    possible: m.kind === 'course',
    reason: m.kind === 'course' ? undefined : 'bad request: a lesson or an exam goes into a course',
  })
  return list
}

/** Import a package: write a course card, or send the changed events of the course. */
function applyImport(kind: PackageKind, target: string, name: string) {
  if (kind === 'course') {
    const title = name || 'Cours partagé'
    const id = title.toLowerCase().normalize('NFD').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'cours-partage'
    F.courses.push({
      ...F.courses[0],
      id,
      title,
      short: '',
      level: undefined,
      exam_date: undefined,
      created: now(),
      mission: '',
      syllabus: { modules: [] },
      weak_concepts: [],
      next_lesson: undefined,
      running_jobs: 0,
      new_materials: 0,
      stats: { lessons_planned: 0, lessons_ready: 0, lessons_done: 0, concepts: 0, due: 0, mastery: 0 },
    })
    emit({ type: 'changed', course: id, what: 'course' })
    return {
      course: id,
      kind,
      created: true,
      added: { terms: 0, concepts: 0, topics: 0 },
      missing_pdfs: [{ path: '1-Intro-2026bis.pdf', sha256: '1'.repeat(64), pages: 19 }],
      found_pdfs: [],
      validation: { errors: [], warnings: [] },
    }
  }
  const c = course(target)
  emit({ type: 'changed', course: c.id, what: kind === 'lesson' ? 'syllabus' : 'exam' })
  return {
    course: c.id,
    kind,
    created: false,
    lesson: kind === 'lesson' ? '0002-two-phase-commit-shared' : undefined,
    renamed_from: kind === 'lesson' ? '0002-two-phase-commit' : undefined,
    module: kind === 'lesson' ? 'commit' : undefined,
    module_added: false,
    added: kind === 'lesson' ? { terms: 2, concepts: 3, topics: 1 } : { terms: 0, concepts: 4, topics: 0 },
    missing_pdfs: kind === 'lesson' ? [{ path: '1-Intro-2026bis.pdf', sha256: '1'.repeat(64), pages: 19 }] : [],
    found_pdfs: [],
    validation: {
      errors: [],
      warnings: kind === 'lesson' ? ['study/lessons/0002-two-phase-commit-shared/lesson.fr.md: a source link points to a missing file'] : [],
    },
  }
}

on('POST', 'import/inspect', (_m, b: Blob) => {
  const name = b instanceof File ? b.name : ''
  if (/bad/i.test(name)) throw new HttpError(400, 'bad package: this file is not a zip')
  const m = F.packageManifest(pkgKind(name))
  return { manifest: m, targets: pkgTargets(m) }
})
on('POST', 'import', (_m, b: Blob, url) => {
  const name = b instanceof File ? b.name : ''
  if (/bad/i.test(name)) throw new HttpError(400, 'bad package: this file is not a zip')
  return applyImport(pkgKind(name), url.searchParams.get('target') ?? 'new', url.searchParams.get('name') ?? '')
})
on('GET', 'imports/pending', () => F.pendingPackages)
on('POST', 'imports/pending/import', (_m, b) => {
  const i = F.pendingPackages.findIndex((p) => p.path === b.path)
  if (i < 0) throw new HttpError(404, `unknown file: ${b.path}`)
  const p = F.pendingPackages[i]
  if (p.error) throw new HttpError(400, p.error)
  const r = applyImport(p.kind ?? 'course', b.target ?? 'new', b.name ?? p.title ?? p.name)
  F.pendingPackages.splice(i, 1)
  return { ...r, marked: `${p.name}.imported` }
})

// ---------------------------------------------------------------- jobs
on('POST', 'jobs', (_m, b) => runJob(b.type, b.course, b.params ?? {}))
on('GET', 'jobs', () => [...jobs.values()].sort((a, b) => (a.created < b.created ? 1 : -1)))
on('GET', 'jobs/:jid', (m) => {
  const j = jobs.get(dec(m[1]))
  if (!j) throw new HttpError(404, 'no job')
  return { ...j, log: logs.get(j.id) ?? [] }
})
on('POST', 'jobs/:jid/resume', (m, b) => {
  const j = jobs.get(dec(m[1]))!
  const r = runJob(j.type, j.course, { ...j.params, resume_of: j.id })
  const withAI = { ...r, provider: b.provider || 'claude', model: b.model || 'sonnet' }
  update(withAI)
  return withAI
})
on('GET', 'usage', () => F.usage)
on('GET', 'analytics', (_m, _b, url) => {
  const q = Object.fromEntries(url.searchParams) as AnalyticsQuery
  return buildAnalyticsReport(filterAnalytics(F.analyticsEvents(), q), q)
})
on('GET', 'report', (_m, _b, url) => ({
  to: 'carrel@alexabena.me',
  tag: '[Carrel report]',
  details:
    'Carrel dev on windows/amd64\nChosen AI: Claude Code\nAIs set up: Claude Code 2.9.1, OpenCode 1.4.0, Kilo Code 7.8.27\nInterface language: en\n' +
    (url.searchParams.get('job')
      ? '\nTask: Reference sheet: Toutes les nullités (reference.create), failed\nRan on: Claude Code, model opus\nError: carrel validate reported 2 errors in reference/nullites.fr.md: broken source link.\nLast steps:\n- tool: Write reference/nullites.fr.md\n- tool: Bash carrel validate\n- error: reference/nullites.fr.md:14: source link to a missing file\n'
      : ''),
}))
on('GET', 'changelog', () => ({ version: F.appInfo.version, markdown: CHANGELOG }))
on('POST', 'jobs/:jid/cancel', (m) => {
  const j = jobs.get(dec(m[1]))!
  const c = { ...j, status: 'cancelled' as const, finished: now() }
  update(c)
  return c
})

// ---------------------------------------------------------------- phone access
let pairing: Pairing | null = null
on('GET', 'remote', () => F.remoteStatus)
on('PUT', 'remote', (_m, b) => {
  Object.assign(F.remoteStatus, b)
  return F.remoteStatus
})
on('POST', 'remote/pairing', (_m, b) => {
  pairing = {
    code: 'JBSWY3DPEHPK3PXP',
    scope: b.scope,
    expires: new Date(Date.now() + 5 * 60000).toISOString(),
    learner: b.scope === 'guest' ? b.learner || undefined : undefined,
  }
  // a guest pairing on a new learner shows up at once in the Guests block
  if (b.scope === 'guest' && b.learner && !F.guests.some((g) => g.learner === b.learner)) {
    F.guests.push({ learner: b.learner, devices: [], ai_used_today: 0, has_data: false })
  }
  return pairing
})
on('POST', 'remote/invites', (_m, b) => {
  const inv = {
    id: 'inv-' + Math.random().toString(36).slice(2, 8),
    scope: b.scope,
    learner: b.scope === 'guest' ? b.learner || undefined : undefined,
    created: new Date().toISOString(),
    expires: new Date(Date.now() + 7 * 86_400_000).toISOString(),
  }
  F.remoteStatus.invites.unshift(inv)
  return { ...inv, code: 'k5qwmz3fjbswy3dpehpk3pxp2a' }
})
on('DELETE', 'remote/invites/:iid', (m) => {
  const id = dec(m[1])
  F.remoteStatus.invites = F.remoteStatus.invites.filter((i) => i.id !== id)
  return F.remoteStatus
})
on('POST', 'remote/tailscale/funnel', (_m, b) => {
  const ts = F.remoteStatus.tailscale
  ts.funnel = !!b.on
  ts.funnel_url = b.on ? `${ts.url?.replace(/\/$/, '')}:8443/` : undefined
  return F.remoteStatus
})
on('DELETE', 'remote/pairing', () => {
  pairing = null
  return null
})
on('DELETE', 'remote/devices/:did', (m) => {
  const id = dec(m[1])
  F.remoteStatus.devices = F.remoteStatus.devices.filter((d) => d.id !== id)
  for (const g of F.guests) g.devices = g.devices.filter((d) => d.id !== id)
  return F.remoteStatus
})
on('GET', 'remote/guests', () => ({ guests: F.guests, daily_ai: F.appInfo.settings.guest_daily_ai ?? 20 }))
on('DELETE', 'remote/guests/:learner', (m) => {
  const lr = dec(m[1])
  F.remoteStatus.devices = F.remoteStatus.devices.filter((d) => d.learner !== lr)
  const keep = F.guests.filter((g) => g.learner !== lr)
  F.guests.splice(0, F.guests.length, ...keep)
  return { ok: true }
})

// ---------------------------------------------------------------- fetch + EventSource
function asset(url: URL): Response | null {
  const m = /\/lessons\/[^/]+\/asset$/.exec(url.pathname)
  if (m) {
    const name = (url.searchParams.get('path') ?? '').replace(/^diagrams\//, '').replace(/\.svg$/, '')
    return new Response(F.diagramSvg(name), { headers: { 'Content-Type': 'image/svg+xml' } })
  }
  if (/\/file$/.test(url.pathname)) {
    return new Response(`<h1 style="font-family:sans-serif">Mock file: ${url.searchParams.get('path')}</h1>`, { headers: { 'Content-Type': 'text/html' } })
  }
  return null
}

export function installMock() {
  // ?guest=1 previews the guest side: the app runs as a paired guest device.
  if (new URLSearchParams(location.search).has('guest')) {
    F.appInfo.device = { id: 'dev-guest-preview', name: 'Guest preview', scope: 'guest', learner: 'ana', created: now(), last_seen: now() }
    F.appInfo.guest_ai_left = 12
    // the guest sees no PC paths, like the real /app behind a device cookie
    F.appInfo.library = { path: '', name: F.appInfo.library?.name ?? '' }
    F.appInfo.recent_libraries = []
  }
  urlHooks.asset = (_c, _l, path) =>
    'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(F.diagramSvg(path.replace(/^diagrams\//, '').replace(/\.svg$/, '')))
  // A package export: save a placeholder file instead of leaving the page.
  urlHooks.download = (href) => {
    const kind = new URL(href, location.href).searchParams.get('kind') ?? 'course'
    const a = document.createElement('a')
    a.href = URL.createObjectURL(new Blob([`Mock .carrel package (${kind}).`], { type: 'application/zip' }))
    a.download = `Demo - ${kind}.carrel`
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 1000)
    return true
  }
  const realFetch = window.fetch.bind(window)
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(typeof input === 'string' ? input : input instanceof URL ? input.href : input.url, location.href)
    const i = url.pathname.indexOf('/api/')
    if (i < 0) return realFetch(input, init)
    const path = url.pathname.slice(i + 5)
    const method = (init?.method ?? 'GET').toUpperCase()
    await new Promise((r) => setTimeout(r, 60 + Math.random() * 120))
    const a = method === 'GET' ? asset(url) : null
    if (a) return a
    for (const [mth, re, h] of routes) {
      if (mth !== method) continue
      const m = path.match(re)
      if (!m) continue
      try {
        const body =
          init?.body instanceof FormData || init?.body instanceof Blob
            ? init.body
            : init?.body
              ? JSON.parse(String(init.body))
              : {}
        const out = await h(m, body, url)
        return new Response(JSON.stringify(out), { headers: { 'Content-Type': 'application/json' } })
      } catch (e) {
        const status = e instanceof HttpError ? e.status : 500
        return new Response(JSON.stringify({ error: e instanceof Error ? e.message : String(e) }), { status })
      }
    }
    return new Response(JSON.stringify({ error: `mock: no route ${method} ${path}` }), { status: 404 })
  }

  class MockEventSource {
    onmessage: ((e: MessageEvent) => void) | null = null
    onopen: ((e: Event) => void) | null = null
    onerror: ((e: Event) => void) | null = null
    readyState = 1
    url: string
    private l = (e: ServerEvent) => this.onmessage?.(new MessageEvent('message', { data: JSON.stringify(e) }))
    constructor(url: string) {
      this.url = url
      listeners.add(this.l)
      setTimeout(() => this.onopen?.(new Event('open')), 50)
    }
    addEventListener() {}
    removeEventListener() {}
    close() {
      listeners.delete(this.l)
    }
  }
  ;(window as unknown as { EventSource: unknown }).EventSource = MockEventSource
  console.info('[carrel] mock API installed')
}
