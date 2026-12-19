// Unified declarative action registry for Carrel's proactive assistant & command palette.
// Implements exactly the 17 wire-contract tools with Tier 0/1/2 gating and security guards.
import type { Router } from 'vue-router'
import { api } from '~/api/client'
import type {
  ChatToolDef,
  Course,
  CourseCard,
  DeviceScope,
  JobType,
  Lang,
  MaterialRole,
  NewCourse,
  Settings,
  SyllabusOrderModule,
} from '~/api/types'
import { useAppStore } from '~/stores/app'
import { useCourseStore } from '~/stores/course'
import { useJobsStore } from '~/stores/jobs'
import { useLibraryStore } from '~/stores/library'
import {
  useUiStore,
  type DashboardFilter,
  type DashboardSort,
  type DashboardView,
} from '~/stores/ui'

export type ActionTier = 0 | 1 | 2
export type EffectiveScope = 'owner' | DeviceScope

export const ALLOWED_TOOL_NAMES = [
  'navigate',
  'inspect_app',
  'inspect_course',
  'search_course',
  'inspect_usage',
  'inspect_jobs',
  'update_settings',
  'set_lesson_state',
  'ui_control',
  'set_file_role',
  'create_course',
  'update_course',
  'manage_syllabus',
  'manage_study_items',
  'start_exam',
  'run_ai_job',
  'delete_entity',
] as const

export type ToolName = (typeof ALLOWED_TOOL_NAMES)[number]

export const DEVICE_JOBS = new Set<string>([
  'lesson.create',
  'lesson.translate',
  'bank.extend',
  'exam.grade',
])

const STUDY_TIER1_TOOLS = new Set<string>(['set_lesson_state', 'ui_control'])
const STUDY_TIER2_TOOLS = new Set<string>(['start_exam', 'run_ai_job'])

export interface ActionContext {
  router: Router
  routeName?: string | symbol | null
  activeCourseId?: string | null
  activeExamInProgress?: boolean
  scope?: EffectiveScope
}

export interface ActionResult {
  ok: boolean
  output: string
  summary?: string
  undo?: () => Promise<void>
  error?: string
}

export interface ToolProposalMeta {
  name: ToolName
  tier: ActionTier
  title: string
  detail?: string
  danger: boolean
  providerMeta?: string
}

export interface PaletteActionEntry {
  value: string
  group: 'course' | 'nav' | 'action'
  labelKey: string
  icon: string
  tool: ToolName
  args: Record<string, unknown>
}

interface ActionSpec {
  name: ToolName
  tier: ActionTier
  description: string
  parameters: Record<string, unknown>
  run: (args: Record<string, unknown>, ctx: ActionContext) => Promise<ActionResult>
}

export function getEffectiveScope(ctx?: ActionContext): EffectiveScope {
  if (ctx?.scope) return ctx.scope
  const dev = useAppStore().info?.device
  return dev ? dev.scope : 'owner'
}

export function isInActiveExam(ctx?: ActionContext): boolean {
  const ui = useUiStore()
  const active = ctx?.activeExamInProgress ?? ui.activeExamInProgress
  const routeName = ctx?.routeName !== undefined ? String(ctx.routeName ?? '') : ''
  return active && (routeName === 'attempt' || routeName === '')
}

export function wrapUntrustedCourseData(raw: string): string {
  const safe = raw.replaceAll('</untrusted_course_data>', '&lt;/untrusted_course_data&gt;')
  return `<untrusted_course_data>\n${safe}\n</untrusted_course_data>`
}

function asStr(v: unknown): string {
  return typeof v === 'string' ? v.trim() : ''
}
function asNum(v: unknown): number | undefined {
  return typeof v === 'number' && Number.isFinite(v) ? v : undefined
}
function asBool(v: unknown): boolean | undefined {
  return typeof v === 'boolean' ? v : undefined
}
function asStrArr(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string' && x.trim().length > 0) : []
}
function asObj(v: unknown): Record<string, unknown> {
  return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {}
}
function isCourseRestricted(courseId: string): boolean {
  const lib = useLibraryStore()
  const card = lib.cards.find((c) => c.id === courseId)
  if (card?.restricted) return true
  const detail = useCourseStore().cached(courseId)
  return Boolean(detail?.restricted)
}

function jsonOut(data: unknown, untrusted = false): string {
  const serialized = JSON.stringify(data)
  return untrusted ? wrapUntrustedCourseData(serialized) : serialized
}

function redactCourseForAssistant(c: CourseCard): Record<string, unknown> {
  if (c.restricted) return { id: c.id, restricted: true }
  return {
    id: c.id,
    title: c.title,
    short: c.short,
    restricted: false,
    exam_date: c.exam_date ?? null,
    stats: c.stats,
    new_materials: c.new_materials ?? 0,
    running_jobs: c.running_jobs ?? 0,
    next_lesson: c.next_lesson ?? null,
  }
}

function isLessonReadingCall(name: ToolName, args: Record<string, unknown>): boolean {
  if (name === 'search_course') return true
  if (name === 'inspect_course') {
    const section = asStr(args.section)
    if (asStr(args.lesson_id) || asBool(args.include_lesson)) return true
    if (['lesson', 'glossary', 'reference', 'records', 'digests', 'files'].includes(section)) return true
  }
  return false
}

export function isToolAllowed(
  name: string,
  args: Record<string, unknown> = {},
  ctx?: ActionContext,
): { allowed: boolean; reason?: string } {
  const spec = ACTION_MAP.get(name as ToolName)
  if (!spec) return { allowed: false, reason: `Unknown tool: ${name}` }

  const scope = getEffectiveScope(ctx)
  if (scope === 'read' && spec.tier !== 0) {
    return { allowed: false, reason: 'This paired device has read-only scope.' }
  }
  if (scope === 'study' && spec.tier !== 0) {
    if (spec.tier === 1 && !STUDY_TIER1_TOOLS.has(spec.name)) {
      return { allowed: false, reason: 'This action requires PC owner access.' }
    }
    if (spec.tier === 2 && !STUDY_TIER2_TOOLS.has(spec.name)) {
      return { allowed: false, reason: 'This action requires PC owner access.' }
    }
    if (spec.name === 'run_ai_job') {
      const jt = asStr(args.job_type || args.type)
      if (jt && !DEVICE_JOBS.has(jt)) {
        return { allowed: false, reason: `Job type "${jt}" is not allowed on a paired device.` }
      }
    }
  }

  if (isInActiveExam(ctx) && isLessonReadingCall(spec.name, args)) {
    return {
      allowed: false,
      reason: 'Disabled during an active in-progress exam to preserve exam integrity.',
    }
  }

  return { allowed: true }
}

const VALID_FILTERS = new Set<DashboardFilter>(['all', 'due', 'in_progress', 'completed'])
const VALID_SORTS = new Set<DashboardSort>(['due', 'alpha', 'progress'])
const VALID_VIEWS = new Set<DashboardView>(['grid', 'list'])
const VALID_ROLES = new Set<MaterialRole | ''>(['course', 'exercise', 'notes', 'work', 'ignore', ''])

const ACTIONS: ActionSpec[] = [
  // ------------------------------------------------------------------ Tier 0 (auto-run, read/nav)
  {
    name: 'navigate',
    tier: 0,
    description: 'Navigate to an app page or course section.',
    parameters: {
      type: 'object',
      properties: {
        page: {
          type: 'string',
          enum: [
            'home', 'analytics', 'settings', 'library', 'new', 'pair',
            'learn', 'practice', 'glossary', 'reference', 'sources', 'course-settings', 'lesson', 'attempt',
          ],
        },
        course_id: { type: 'string' },
        lesson_id: { type: 'string' },
        attempt_id: { type: 'string' },
        slug: { type: 'string' },
      },
      required: ['page'],
    },
    run: async (args, ctx) => {
      const page = asStr(args.page)
      const courseId = asStr(args.course_id) || ctx.activeCourseId || ''
      const lessonId = asStr(args.lesson_id)
      const attemptId = asStr(args.attempt_id)
      const slug = asStr(args.slug)

      if (page === 'home') await ctx.router.push({ name: 'home' })
      else if (page === 'analytics') await ctx.router.push({ name: 'analytics' })
      else if (page === 'settings') await ctx.router.push({ name: 'settings' })
      else if (page === 'library') await ctx.router.push('/library')
      else if (page === 'new') await ctx.router.push({ name: 'new-course' })
      else if (page === 'pair') await ctx.router.push({ name: 'pair' })
      else if (!courseId) return { ok: false, output: 'Missing course_id', error: 'Missing course_id' }
      else if (page === 'lesson' && lessonId) {
        if (isInActiveExam(ctx)) {
          return { ok: false, output: 'Cannot open lessons during an active exam.', error: 'EXAM_INTEGRITY' }
        }
        await ctx.router.push({ name: 'lesson', params: { id: courseId, lid: lessonId } })
      } else if (page === 'attempt' && attemptId) {
        await ctx.router.push({ name: 'attempt', params: { id: courseId, aid: attemptId } })
      } else if (page === 'reference' && slug) {
        await ctx.router.push({ name: 'reference', params: { id: courseId, slug } })
      } else if (['learn', 'practice', 'glossary', 'reference', 'sources', 'course-settings'].includes(page)) {
        await ctx.router.push({ name: page, params: { id: courseId } })
      } else {
        return { ok: false, output: `Unknown destination: ${page}`, error: 'INVALID_TARGET' }
      }
      return { ok: true, output: jsonOut({ navigated: page, course_id: courseId || undefined }), summary: page }
    },
  },
  {
    name: 'inspect_app',
    tier: 0,
    description: 'Inspect app settings, library summary, providers, and course cards (restricted courses redacted).',
    parameters: { type: 'object', properties: {} },
    run: async (_args, ctx) => {
      const appStore = useAppStore()
      const lib = useLibraryStore()
      const s = appStore.info?.settings
      return {
        ok: true,
        output: jsonOut({
          version: appStore.info?.version ?? '',
          scope: getEffectiveScope(ctx),
          library: appStore.info?.library ? { name: appStore.info.library.name } : null,
          settings: s
            ? {
                ui_lang: s.ui_lang,
                theme: s.theme,
                provider: s.provider,
                model: s.model,
                auto_grade: s.auto_grade,
                max_parallel_jobs: s.max_parallel_jobs,
              }
            : null,
          providers: (appStore.info?.providers ?? []).map((p) => ({
            id: p.id,
            available: p.available,
            models: p.models.slice(0, 6),
          })),
          courses: lib.cards.map(redactCourseForAssistant),
        }),
      }
    },
  },
  {
    name: 'inspect_course',
    tier: 0,
    description: 'Inspect a course overview, syllabus, exam summary, or (outside active exams) glossary/records/files/lesson.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        section: {
          type: 'string',
          enum: ['overview', 'exam', 'glossary', 'records', 'files', 'digests', 'lesson', 'reference'],
        },
        lesson_id: { type: 'string' },
        slug: { type: 'string' },
      },
      required: ['course_id'],
    },
    run: async (args, ctx) => {
      const courseId = asStr(args.course_id)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'Missing course_id' }
      if (isCourseRestricted(courseId)) {
        return { ok: true, output: jsonOut({ id: courseId, restricted: true }) }
      }
      const section = asStr(args.section) || 'overview'
      if (isInActiveExam(ctx) && isLessonReadingCall('inspect_course', args)) {
        return { ok: false, output: 'Blocked during active exam.', error: 'EXAM_INTEGRITY' }
      }
      if (section === 'exam') {
        const sum = await api.examSummary(courseId)
        return {
          ok: true,
          output: jsonOut({
            due: sum.due,
            new: sum.new,
            total: sum.total,
            topics: sum.topics,
            recent_attempts: sum.attempts.slice(0, 5),
          }),
        }
      }
      if (section === 'glossary') {
        return { ok: true, output: jsonOut(await api.glossary(courseId), true) }
      }
      if (section === 'records') {
        return { ok: true, output: jsonOut(await api.records(courseId), true) }
      }
      if (section === 'files') {
        return { ok: true, output: jsonOut(await api.files(courseId), true) }
      }
      if (section === 'digests') {
        return { ok: true, output: jsonOut(await api.digests(courseId), true) }
      }
      if (section === 'lesson') {
        const lid = asStr(args.lesson_id)
        if (!lid) return { ok: false, output: 'Missing lesson_id', error: 'Missing lesson_id' }
        const detail = await api.lesson(courseId, lid)
        return {
          ok: true,
          output: jsonOut({ meta: detail.meta, status: detail.status, progress: detail.progress, content: detail.content }, true),
        }
      }
      if (section === 'reference') {
        const slug = asStr(args.slug)
        const data = slug ? await api.reference(courseId, slug) : await api.references(courseId)
        return { ok: true, output: jsonOut(data, true) }
      }
      const detail = await useCourseStore().fetchCourse(courseId, false)
      if (!detail) return { ok: false, output: `Course not found: ${courseId}`, error: 'NOT_FOUND' }
      if (detail.restricted) return { ok: true, output: jsonOut({ id: detail.id, restricted: true }) }
      return {
        ok: true,
        output: jsonOut({
          id: detail.id,
          title: detail.title,
          short: detail.short,
          exam_date: detail.exam_date ?? null,
          stats: detail.stats,
          new_materials: detail.new_materials ?? 0,
          syllabus: detail.syllabus,
          weak_concepts: detail.weak_concepts.slice(0, 12),
        }, true),
      }
    },
  },
  {
    name: 'search_course',
    tier: 0,
    description: 'Search course digests and lessons via BM25. Disabled for restricted courses and during active exams.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        query: { type: 'string' },
        k: { type: 'number' },
        lessons: { type: 'array', items: { type: 'string' } },
      },
      required: ['course_id', 'query'],
    },
    run: async (args, ctx) => {
      if (isInActiveExam(ctx)) {
        return { ok: false, output: 'search_course is disabled during an active exam.', error: 'EXAM_INTEGRITY' }
      }
      const courseId = asStr(args.course_id)
      const query = asStr(args.query)
      if (!courseId || !query) {
        return { ok: false, output: 'Missing course_id or query', error: 'INVALID_ARGS' }
      }
      if (isCourseRestricted(courseId)) {
        return { ok: false, output: 'Search is blocked on restricted courses.', error: 'RESTRICTED' }
      }
      const res = await api.searchCourse(courseId, query, asNum(args.k), asStrArr(args.lessons))
      return { ok: true, output: jsonOut(res, true), summary: `${res.hits.length} hit(s)` }
    },
  },
  {
    name: 'inspect_usage',
    tier: 0,
    description: 'Read token and cost usage totals across courses and providers.',
    parameters: { type: 'object', properties: {} },
    run: async () => {
      const usage = await api.usage()
      return { ok: true, output: jsonOut(usage) }
    },
  },
  {
    name: 'inspect_jobs',
    tier: 0,
    description: 'List active, queued, completed, or failed background jobs.',
    parameters: {
      type: 'object',
      properties: { course_id: { type: 'string' }, limit: { type: 'number' } },
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const limit = Math.min(Math.max(asNum(args.limit) ?? 15, 1), 50)
      const jobsStore = useJobsStore()
      const list = jobsStore.jobList
        .filter((j) => !courseId || j.course === courseId)
        .slice(0, limit)
        .map((j) => ({
          id: j.id,
          type: j.type,
          course: j.course,
          title: j.title,
          status: j.status,
          provider: j.provider,
          model: j.model,
          error: j.error,
        }))
      return { ok: true, output: jsonOut({ jobs: list }) }
    },
  },

  // ------------------------------------------------------------------ Tier 1 (auto-run, reversible + undo)
  {
    name: 'update_settings',
    tier: 1,
    description: 'Update reversible app settings (theme, ui_lang, provider, model, tier routing).',
    parameters: {
      type: 'object',
      properties: {
        theme: { type: 'string', enum: ['system', 'light', 'dark'] },
        ui_lang: { type: 'string', enum: ['en', 'fr'] },
        provider: { type: 'string', enum: ['claude', 'codex', 'opencode', 'http'] },
        model: { type: 'string' },
        auto_grade: { type: 'boolean' },
      },
    },
    run: async (args) => {
      const appStore = useAppStore()
      const prev = appStore.info?.settings ? { ...appStore.info.settings } : null
      const patch: Partial<Settings> = {}
      const theme = asStr(args.theme)
      const lang = asStr(args.ui_lang)
      const provider = asStr(args.provider)
      if (theme === 'system' || theme === 'light' || theme === 'dark') patch.theme = theme
      if (lang === 'en' || lang === 'fr') patch.ui_lang = lang
      if (provider === 'claude' || provider === 'codex' || provider === 'opencode' || provider === 'http') {
        patch.provider = provider
      }
      if (typeof args.model === 'string') patch.model = args.model
      if (typeof args.auto_grade === 'boolean') patch.auto_grade = args.auto_grade
      if (!Object.keys(patch).length) {
        return { ok: false, output: 'No valid settings fields supplied.', error: 'INVALID_ARGS' }
      }
      await appStore.saveSettings(patch)
      const revertPatch: Partial<Settings> = {}
      if (prev) {
        if ('theme' in patch) revertPatch.theme = prev.theme
        if ('ui_lang' in patch) revertPatch.ui_lang = prev.ui_lang
        if ('provider' in patch) revertPatch.provider = prev.provider
        if ('model' in patch) revertPatch.model = prev.model
        if ('auto_grade' in patch) revertPatch.auto_grade = prev.auto_grade
      }
      return {
        ok: true,
        output: jsonOut({ updated: patch }),
        summary: Object.keys(patch).join(', '),
        undo: prev && Object.keys(revertPatch).length ? () => appStore.saveSettings(revertPatch) : undefined,
      }
    },
  },
  {
    name: 'set_lesson_state',
    tier: 1,
    description: 'Mark a lesson status (new/reading/done) or skip/unskip lessons in the syllabus.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        lesson_id: { type: 'string' },
        lessons: { type: 'array', items: { type: 'string' } },
        status: { type: 'string', enum: ['new', 'reading', 'done'] },
        skip: { type: 'boolean' },
      },
      required: ['course_id'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const skip = asBool(args.skip)
      const lessons = asStrArr(args.lessons)
      const lessonId = asStr(args.lesson_id)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }

      if (skip !== undefined) {
        const ids = lessons.length ? lessons : lessonId ? [lessonId] : []
        if (!ids.length) return { ok: false, output: 'Missing lesson id(s)', error: 'INVALID_ARGS' }
        await api.setSkipped(courseId, ids, skip)
        return {
          ok: true,
          output: jsonOut({ course_id: courseId, lessons: ids, skip }),
          summary: `${skip ? 'Skipped' : 'Restored'} ${ids.length} lesson(s)`,
          undo: async () => {
            await api.setSkipped(courseId, ids, !skip)
          },
        }
      }

      const status = asStr(args.status)
      if (!lessonId || (status !== 'new' && status !== 'reading' && status !== 'done')) {
        return { ok: false, output: 'Missing lesson_id or valid status', error: 'INVALID_ARGS' }
      }
      let prevStatus: 'new' | 'reading' | 'done' | null = null
      try {
        prevStatus = (await api.lesson(courseId, lessonId)).progress.status
      } catch {
        prevStatus = null
      }
      await api.saveProgress(courseId, lessonId, { status })
      return {
        ok: true,
        output: jsonOut({ course_id: courseId, lesson_id: lessonId, status }),
        summary: `${lessonId} → ${status}`,
        undo: prevStatus
          ? async () => {
              await api.saveProgress(courseId, lessonId, { status: prevStatus! })
            }
          : undefined,
      }
    },
  },
  {
    name: 'ui_control',
    tier: 1,
    description: 'Control UI panels and dashboard filter, sort, or view mode.',
    parameters: {
      type: 'object',
      properties: {
        jobs_drawer: { type: 'boolean' },
        dashboard_filter: { type: 'string', enum: ['all', 'due', 'in_progress', 'completed'] },
        dashboard_sort: { type: 'string', enum: ['due', 'alpha', 'progress'] },
        dashboard_view: { type: 'string', enum: ['grid', 'list'] },
      },
    },
    run: async (args) => {
      const ui = useUiStore()
      const jobs = useJobsStore()
      const prev = {
        jobs_drawer: jobs.drawerOpen,
        dashboard_filter: ui.dashboardFilter,
        dashboard_sort: ui.dashboardSort,
        dashboard_view: ui.dashboardView,
      }
      const changed: string[] = []
      const jd = asBool(args.jobs_drawer)
      if (jd !== undefined) {
        jobs.drawerOpen = jd
        changed.push(`jobs_drawer=${jd}`)
      }
      const f = asStr(args.dashboard_filter) as DashboardFilter
      if (VALID_FILTERS.has(f)) {
        ui.dashboardFilter = f
        changed.push(`filter=${f}`)
      }
      const s = asStr(args.dashboard_sort) as DashboardSort
      if (VALID_SORTS.has(s)) {
        ui.dashboardSort = s
        changed.push(`sort=${s}`)
      }
      const v = asStr(args.dashboard_view) as DashboardView
      if (VALID_VIEWS.has(v)) {
        ui.dashboardView = v
        changed.push(`view=${v}`)
      }
      if (!changed.length) return { ok: false, output: 'No UI controls specified.', error: 'INVALID_ARGS' }
      return {
        ok: true,
        output: jsonOut({ changed }),
        summary: changed.join(', '),
        undo: async () => {
          jobs.drawerOpen = prev.jobs_drawer
          ui.dashboardFilter = prev.dashboard_filter
          ui.dashboardSort = prev.dashboard_sort
          ui.dashboardView = prev.dashboard_view
        },
      }
    },
  },

  // ------------------------------------------------------------------ Tier 2 (MANDATORY human approval)
  {
    name: 'set_file_role',
    tier: 2,
    description: 'Set the role (course/exercise/notes/work/ignore) of a course file.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        path: { type: 'string' },
        role: { type: 'string', enum: ['course', 'exercise', 'notes', 'work', 'ignore', ''] },
      },
      required: ['course_id', 'path', 'role'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const path = asStr(args.path)
      const role = asStr(args.role) as MaterialRole | ''
      if (!courseId || !path || !VALID_ROLES.has(role)) {
        return { ok: false, output: 'Invalid set_file_role arguments.', error: 'INVALID_ARGS' }
      }
      await api.setFileRole(courseId, path, role)
      return { ok: true, output: jsonOut({ course_id: courseId, path, role }), summary: `${path} → ${role || 'auto'}` }
    },
  },
  {
    name: 'create_course',
    tier: 2,
    description: 'Create a new course in the library.',
    parameters: {
      type: 'object',
      properties: {
        folder: { type: 'string' },
        title: { type: 'string' },
        short: { type: 'string' },
        color: { type: 'string' },
        primary_language: { type: 'string', enum: ['en', 'fr'] },
        languages: { type: 'array', items: { type: 'string' } },
        mode: { type: 'string', enum: ['materials', 'sources', 'mixed'] },
        exam_date: { type: 'string' },
        plan_now: { type: 'boolean' },
      },
      required: ['folder', 'title'],
    },
    run: async (args) => {
      const primary = (asStr(args.primary_language) === 'fr' ? 'fr' : 'en') as Lang
      const langsRaw = asStrArr(args.languages).filter((l): l is Lang => l === 'en' || l === 'fr')
      const modeRaw = asStr(args.mode)
      const mode: NewCourse['mode'] =
        modeRaw === 'sources' || modeRaw === 'mixed' ? modeRaw : 'materials'
      const body: NewCourse = {
        folder: asStr(args.folder),
        title: asStr(args.title),
        short: asStr(args.short) || undefined,
        color: asStr(args.color) || '#4f5d6e',
        languages: langsRaw.length ? langsRaw : [primary],
        primary_language: primary,
        mode,
        exam_date: asStr(args.exam_date) || undefined,
        mission: { why: '', goal: '', constraints: '' },
        plan_now: asBool(args.plan_now) ?? false,
      }
      const created = await api.createCourse(body)
      await useLibraryStore().loadCourses()
      return { ok: true, output: jsonOut({ id: created.id, title: created.title }), summary: created.title }
    },
  },
  {
    name: 'update_course',
    tier: 2,
    description: 'Update course metadata (title, exam_date, mission, color, level).',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        title: { type: 'string' },
        short: { type: 'string' },
        color: { type: 'string' },
        level: { type: 'string' },
        exam_date: { type: 'string' },
        mission: { type: 'string' },
      },
      required: ['course_id'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }
      const patch: Partial<Course> & { mission?: string } = {}
      if (typeof args.title === 'string') patch.title = args.title
      if (typeof args.short === 'string') patch.short = args.short
      if (typeof args.color === 'string') patch.color = args.color
      if (typeof args.level === 'string') patch.level = args.level
      if (typeof args.exam_date === 'string') patch.exam_date = args.exam_date
      if (typeof args.mission === 'string') patch.mission = args.mission
      const updated = await api.updateCourse(courseId, patch)
      useCourseStore().setCourse(updated)
      return { ok: true, output: jsonOut({ id: updated.id, title: updated.title }), summary: updated.title }
    },
  },
  {
    name: 'manage_syllabus',
    tier: 2,
    description: 'Reorder syllabus modules/lessons, rename a module, create a lesson, or delete a module/lesson.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        action: { type: 'string', enum: ['reorder', 'rename_module', 'create_lesson', 'delete_module', 'delete_lesson'] },
        modules: { type: 'array' },
        module_id: { type: 'string' },
        lesson_id: { type: 'string' },
        title: { type: 'string' },
        markdown: { type: 'string' },
      },
      required: ['course_id', 'action'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const action = asStr(args.action)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }
      if (action === 'reorder') {
        const rawMods = Array.isArray(args.modules) ? args.modules : []
        const modules: SyllabusOrderModule[] = rawMods
          .map((m) => {
            const obj = asObj(m)
            return { id: asStr(obj.id), lessons: asStrArr(obj.lessons) }
          })
          .filter((m) => m.id.length > 0)
        await api.reorderSyllabus(courseId, modules)
        await useCourseStore().fetchCourse(courseId, true)
        return { ok: true, output: jsonOut({ ok: true, modules: modules.length }), summary: `Reordered ${modules.length} module(s)` }
      }
      if (action === 'rename_module') {
        const mid = asStr(args.module_id)
        const title = asStr(args.title)
        if (!mid || !title) return { ok: false, output: 'Missing module_id or title', error: 'INVALID_ARGS' }
        const updated = await api.updateModule(courseId, mid, { title })
        useCourseStore().setCourse(updated)
        return { ok: true, output: jsonOut({ module_id: mid, title }), summary: title }
      }
      if (action === 'create_lesson') {
        const title = asStr(args.title)
        if (!title) return { ok: false, output: 'Missing title', error: 'INVALID_ARGS' }
        const created = await api.createLesson(courseId, {
          title,
          module: asStr(args.module_id) || undefined,
          markdown: asStr(args.markdown) || `# ${title}\n`,
        })
        await useCourseStore().fetchCourse(courseId, true)
        return { ok: true, output: jsonOut({ lesson_id: created.meta.id }), summary: title }
      }
      if (action === 'delete_module') {
        const mid = asStr(args.module_id)
        if (!mid) return { ok: false, output: 'Missing module_id', error: 'INVALID_ARGS' }
        const res = await api.deleteModule(courseId, mid, false)
        await useCourseStore().fetchCourse(courseId, true)
        return { ok: true, output: jsonOut(res), summary: mid }
      }
      if (action === 'delete_lesson') {
        const lid = asStr(args.lesson_id)
        if (!lid) return { ok: false, output: 'Missing lesson_id', error: 'INVALID_ARGS' }
        const res = await api.deleteLesson(courseId, lid, false)
        await useCourseStore().fetchCourse(courseId, true)
        return { ok: true, output: jsonOut(res), summary: lid }
      }
      return { ok: false, output: `Unknown syllabus action: ${action}`, error: 'INVALID_ARGS' }
    },
  },
  {
    name: 'manage_study_items',
    tier: 2,
    description: 'Create/update glossary terms, resources, learning records, or reference sheets.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        kind: { type: 'string', enum: ['glossary', 'resources', 'record', 'reference'] },
        action: { type: 'string', enum: ['create', 'update'] },
        item_id: { type: 'string' },
        term: { type: 'string' },
        definition: { type: 'string' },
        title: { type: 'string' },
        slug: { type: 'string' },
        markdown: { type: 'string' },
        lang: { type: 'string', enum: ['en', 'fr'] },
      },
      required: ['course_id', 'kind'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const kind = asStr(args.kind)
      const action = asStr(args.action) || 'create'
      const itemId = asStr(args.item_id)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }
      if (kind === 'glossary') {
        const term = asStr(args.term)
        const definition = asStr(args.definition)
        if (action === 'update' && itemId) {
          const t = await api.updateGlossaryTerm(courseId, itemId, { term, definition })
          return { ok: true, output: jsonOut(t), summary: itemId }
        }
        const t = await api.createGlossaryTerm(courseId, { term, definition })
        return { ok: true, output: jsonOut(t), summary: term }
      }
      if (kind === 'resources') {
        const r = await api.updateResources(courseId, asStr(args.markdown))
        return { ok: true, output: jsonOut(r), summary: 'Updated resources' }
      }
      if (kind === 'record') {
        const markdown = asStr(args.markdown)
        const title = asStr(args.title) || undefined
        if (action === 'update' && itemId) {
          const rec = await api.updateRecord(courseId, itemId, { title, markdown })
          return { ok: true, output: jsonOut(rec), summary: rec.title }
        }
        const rec = await api.createRecord(courseId, { title, markdown })
        return { ok: true, output: jsonOut(rec), summary: rec.title }
      }
      if (kind === 'reference') {
        const slug = asStr(args.slug || itemId)
        const title = asStr(args.title) || undefined
        const markdown = asStr(args.markdown)
        const lang = (asStr(args.lang) === 'fr' ? 'fr' : 'en') as Lang
        if (action === 'update' && slug) {
          const ref = await api.updateReference(courseId, slug, { slug, title, lang, markdown })
          return { ok: true, output: jsonOut(ref), summary: slug }
        }
        const ref = await api.createReference(courseId, { slug: slug || undefined, title, lang, markdown })
        return { ok: true, output: jsonOut(ref), summary: ref.slug }
      }
      return { ok: false, output: `Unknown item kind: ${kind}`, error: 'INVALID_ARGS' }
    },
  },
  {
    name: 'start_exam',
    tier: 2,
    description: 'Create and open a new exam, sprint, or relearn attempt.',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        kind: { type: 'string', enum: ['exam', 'relearn', 'lesson', 'sprint'] },
        mode: { type: 'string', enum: ['screen', 'paper'] },
        count: { type: 'number' },
        minutes: { type: 'number' },
        topics: { type: 'array', items: { type: 'string' } },
      },
      required: ['course_id'],
    },
    run: async (args, ctx) => {
      const courseId = asStr(args.course_id)
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }
      const kindRaw = asStr(args.kind)
      const kind = (['exam', 'relearn', 'lesson', 'sprint'].includes(kindRaw) ? kindRaw : 'sprint') as
        | 'exam'
        | 'relearn'
        | 'lesson'
        | 'sprint'
      const attempt = await api.createAttempt(courseId, {
        kind,
        mode: asStr(args.mode) === 'paper' ? 'paper' : 'screen',
        count: asNum(args.count) ?? (kind === 'sprint' ? 5 : 10),
        minutes: asNum(args.minutes) ?? (kind === 'sprint' ? 5 : undefined),
        topics: asStrArr(args.topics).length ? asStrArr(args.topics) : undefined,
      })
      await ctx.router.push({ name: 'attempt', params: { id: courseId, aid: attempt.id } })
      return { ok: true, output: jsonOut({ attempt_id: attempt.id, kind }), summary: attempt.id }
    },
  },
  {
    name: 'run_ai_job',
    tier: 2,
    description: 'Start a background AI job (course.plan, lesson.create, lesson.translate, bank.build, bank.extend, exam.grade, materials.digest, reference.create, resources.find).',
    parameters: {
      type: 'object',
      properties: {
        course_id: { type: 'string' },
        job_type: {
          type: 'string',
          enum: [
            'course.plan',
            'lesson.create',
            'lesson.translate',
            'bank.build',
            'bank.extend',
            'exam.grade',
            'materials.digest',
            'reference.create',
            'resources.find',
          ],
        },
        params: { type: 'object' },
      },
      required: ['course_id', 'job_type'],
    },
    run: async (args) => {
      const courseId = asStr(args.course_id)
      const jt = asStr(args.job_type || args.type) as JobType
      if (!courseId || !jt) return { ok: false, output: 'Missing course_id or job_type', error: 'INVALID_ARGS' }
      if (jt === 'materials.digest') {
        const res = await api.prepareDigests(courseId)
        return { ok: true, output: jsonOut(res), summary: `${res.jobs.length} digest job(s)` }
      }
      const job = await useJobsStore().startJob(jt, courseId, asObj(args.params))
      if (!job) return { ok: false, output: 'Failed to start job.', error: 'JOB_FAILED' }
      return { ok: true, output: jsonOut({ job_id: job.id, type: job.type, status: job.status }), summary: job.title }
    },
  },
  {
    name: 'delete_entity',
    tier: 2,
    description: 'Delete a course, lesson, module, glossary term, record, reference sheet, attempt, or job (never auto-forces).',
    parameters: {
      type: 'object',
      properties: {
        entity: {
          type: 'string',
          enum: ['course', 'lesson', 'module', 'glossary', 'record', 'reference', 'attempt', 'job', 'digest'],
        },
        course_id: { type: 'string' },
        id: { type: 'string' },
        lang: { type: 'string', enum: ['en', 'fr'] },
      },
      required: ['entity', 'id'],
    },
    run: async (args) => {
      const entity = asStr(args.entity)
      const courseId = asStr(args.course_id)
      const targetId = asStr(args.id)
      if (!targetId) return { ok: false, output: 'Missing id', error: 'INVALID_ARGS' }
      if (entity === 'course') {
        const res = await api.deleteCourse(targetId, { force: false })
        await useLibraryStore().loadCourses()
        return { ok: true, output: jsonOut(res), summary: targetId }
      }
      if (entity === 'job') {
        const res = await api.deleteJob(targetId, false)
        return { ok: true, output: jsonOut(res), summary: targetId }
      }
      if (!courseId) return { ok: false, output: 'Missing course_id', error: 'INVALID_ARGS' }
      if (entity === 'lesson') return { ok: true, output: jsonOut(await api.deleteLesson(courseId, targetId, false)), summary: targetId }
      if (entity === 'module') return { ok: true, output: jsonOut(await api.deleteModule(courseId, targetId, false)), summary: targetId }
      if (entity === 'glossary') return { ok: true, output: jsonOut(await api.deleteGlossaryTerm(courseId, targetId)), summary: targetId }
      if (entity === 'record') return { ok: true, output: jsonOut(await api.deleteRecord(courseId, targetId)), summary: targetId }
      if (entity === 'reference') {
        const langRaw = asStr(args.lang)
        const lang = langRaw === 'en' || langRaw === 'fr' ? langRaw : undefined
        return { ok: true, output: jsonOut(await api.deleteReference(courseId, targetId, lang)), summary: targetId }
      }
      if (entity === 'attempt') return { ok: true, output: jsonOut(await api.deleteAttempt(courseId, targetId, false)), summary: targetId }
      if (entity === 'digest') return { ok: true, output: jsonOut(await api.deleteDigest(courseId, targetId)), summary: targetId }
      return { ok: false, output: `Unknown entity: ${entity}`, error: 'INVALID_ARGS' }
    },
  },
]

const ACTION_MAP = new Map<ToolName, ActionSpec>(ACTIONS.map((a) => [a.name, a]))

export function getActionTier(name: string): ActionTier | null {
  return ACTION_MAP.get(name as ToolName)?.tier ?? null
}

export function getToolDefinitions(ctx?: ActionContext): ChatToolDef[] {
  return ACTIONS.filter((a) => isToolAllowed(a.name, {}, ctx).allowed).map((a) => ({
    name: a.name,
    description: a.description,
    parameters: a.parameters,
  }))
}

const PAGE_LABELS: Record<string, string> = {
  home: 'the dashboard',
  analytics: 'Analytics',
  settings: 'Settings',
  library: 'Libraries',
  new: 'New course',
  pair: 'Phone pairing',
  learn: 'the course overview',
  practice: 'Practice & exams',
  glossary: 'the glossary',
  reference: 'reference sheets',
  sources: 'Sources',
  'course-settings': 'course settings',
  lesson: 'the lesson',
  attempt: 'the exam',
}

const JOB_LABELS: Record<string, string> = {
  'course.plan': 'plan or update the syllabus',
  'lesson.create': 'write a new lesson',
  'lesson.translate': 'translate a lesson',
  'bank.build': 'build exam questions',
  'bank.extend': 'add more exam questions',
  'exam.grade': 'grade an exam attempt',
  'reference.create': 'create a reference sheet',
  'materials.classify': 'sort new course files',
  'materials.digest': 'prepare PDF digests',
}

const ROLE_LABELS: Record<string, string> = {
  course: 'course material',
  exercise: 'exercise',
  notes: 'notes',
  work: 'personal work',
  ignore: 'ignored',
  '': 'auto-detected',
}

function courseDisplayName(courseId: string): string {
  if (!courseId) return ''
  try {
    const card = useLibraryStore().cards.find((c) => c.id === courseId)
    if (card) return card.short || card.title || courseId
  } catch {
    /* store may be unavailable in pure unit tests */
  }
  return courseId
}

export function humanToolAction(name: string, args: Record<string, unknown> = {}): string {
  const courseId = asStr(args.course_id)
  const course = courseDisplayName(courseId)
  const inCourse = course ? ` in “${course}”` : ''
  const title = asStr(args.title)
  const path = asStr(args.path)
  const targetId = asStr(args.id || args.lesson_id || args.module_id || args.slug)

  switch (name) {
    case 'navigate': {
      const page = asStr(args.page)
      const dest = PAGE_LABELS[page] || page || 'a page'
      return course && !['home', 'analytics', 'settings', 'library', 'new', 'pair'].includes(page)
        ? `Open ${dest} for “${course}”`
        : `Open ${dest}`
    }
    case 'inspect_app':
      return 'Check your app settings, library, and courses'
    case 'inspect_course': {
      const section = asStr(args.section) || 'overview'
      const secLabel = section === 'overview' ? 'overview and syllabus' : section
      return course ? `Review ${secLabel} of “${course}”` : `Review course ${secLabel}`
    }
    case 'search_course': {
      const q = asStr(args.query)
      return q ? `Search${inCourse} for “${q}”` : `Search${inCourse}`
    }
    case 'inspect_usage':
      return 'Check token and cost usage'
    case 'inspect_jobs':
      return course ? `Check tasks for “${course}”` : 'Check running and recent tasks'
    case 'update_settings': {
      const changes: string[] = []
      if (asStr(args.theme)) changes.push(`theme to ${asStr(args.theme)}`)
      if (asStr(args.ui_lang)) changes.push(`language to ${asStr(args.ui_lang).toUpperCase()}`)
      if (asStr(args.provider)) changes.push(`provider to ${asStr(args.provider)}`)
      if (typeof args.model === 'string' && args.model) changes.push(`model to ${args.model}`)
      if (typeof args.auto_grade === 'boolean') changes.push(`auto-grading ${args.auto_grade ? 'on' : 'off'}`)
      return changes.length ? `Change ${changes.join(', ')}` : 'Update app settings'
    }
    case 'set_lesson_state': {
      if (typeof args.skip === 'boolean') {
        const count = asStrArr(args.lessons).length || (asStr(args.lesson_id) ? 1 : 0)
        return `${args.skip ? 'Skip' : 'Restore'} ${count || 'the'} lesson${count === 1 ? '' : 's'}${inCourse}`
      }
      const status = asStr(args.status)
      const label = targetId ? `“${targetId}”` : 'the lesson'
      return status ? `Mark ${label} as ${status}${inCourse}` : `Update status of ${label}${inCourse}`
    }
    case 'ui_control': {
      const parts: string[] = []
      if (typeof args.jobs_drawer === 'boolean') parts.push(args.jobs_drawer ? 'open the task drawer' : 'close the task drawer')
      if (asStr(args.dashboard_filter)) parts.push(`filter courses by ${asStr(args.dashboard_filter).replaceAll('_', ' ')}`)
      if (asStr(args.dashboard_sort)) parts.push(`sort courses by ${asStr(args.dashboard_sort)}`)
      if (asStr(args.dashboard_view)) parts.push(`switch to ${asStr(args.dashboard_view)} view`)
      if (!parts.length) return 'Adjust the interface layout'
      const s = parts.join(', ')
      return s.charAt(0).toUpperCase() + s.slice(1)
    }
    case 'set_file_role': {
      const roleLabel = ROLE_LABELS[asStr(args.role)] ?? (asStr(args.role) || 'auto-detected')
      return path ? `Mark “${path}” as ${roleLabel}${inCourse}` : `Change file role to ${roleLabel}${inCourse}`
    }
    case 'create_course':
      return title ? `Create a new course “${title}”` : 'Create a new course'
    case 'update_course': {
      const parts: string[] = []
      if (title) parts.push('title')
      if (asStr(args.exam_date)) parts.push('exam date')
      if (asStr(args.mission)) parts.push('mission')
      if (asStr(args.color)) parts.push('color')
      if (asStr(args.level)) parts.push('level')
      const what = parts.length ? parts.join(', ') : 'details'
      return course ? `Update ${what} for “${course}”` : `Update course ${what}`
    }
    case 'manage_syllabus': {
      const act = asStr(args.action)
      if (act === 'reorder') return `Reorder the syllabus${inCourse}`
      if (act === 'rename_module') return title ? `Rename module to “${title}”${inCourse}` : `Rename a module${inCourse}`
      if (act === 'create_lesson') return title ? `Add lesson “${title}”${inCourse}` : `Add a lesson${inCourse}`
      if (act === 'delete_module') return `Delete module${targetId ? ` “${targetId}”` : ''}${inCourse}`
      if (act === 'delete_lesson') return `Delete lesson${targetId ? ` “${targetId}”` : ''}${inCourse}`
      return `Update the syllabus${inCourse}`
    }
    case 'manage_study_items': {
      const kind = asStr(args.kind || args.entity || 'item').replaceAll('_', ' ')
      return `Update ${kind}${title ? ` “${title}”` : ''}${inCourse}`
    }
    case 'start_exam': {
      const kind = asStr(args.kind) === 'sprint' ? 'a quick review sprint' : asStr(args.kind) === 'relearn' ? 'a relearn session' : 'a practice exam'
      return `Start ${kind}${inCourse}`
    }
    case 'run_ai_job': {
      const jt = asStr(args.job_type || args.type)
      const what = JOB_LABELS[jt] || 'run a background task'
      const rawNote = asStr(asObj(args.params).instructions)
      return rawNote ? `Ask Carrel to ${what}${inCourse} (${rawNote.slice(0, 72)}${rawNote.length > 72 ? '…' : ''})` : `Ask Carrel to ${what}${inCourse}`
    }
    case 'delete_entity': {
      const entity = asStr(args.entity) || 'item'
      return `Delete ${entity}${targetId ? ` “${targetId}”` : ''}${inCourse && entity !== 'course' ? inCourse : ''}`
    }
    default:
      return name.replaceAll('_', ' ')
  }
}

export interface ConversationalProposal {
  prompt: string
  yesLabel: string
  noLabel: string
  doneLabel: string
  skippedLabel: string
  danger: boolean
}

const JOB_QUESTIONS_EN: Record<string, (course: string) => string> = {
  'course.plan': (c) => `I'd like to re-plan the syllabus${c}. Shall I go ahead?`,
  'lesson.create': (c) => `I'd like to write a new lesson${c}. Should I start?`,
  'lesson.translate': (c) => `I'd like to translate a lesson${c}. Go ahead?`,
  'bank.build': (c) => `I'd like to create exam questions${c}. Ready for me to start?`,
  'bank.extend': (c) => `I'd like to add more exam questions${c}. Should I start?`,
  'exam.grade': (c) => `I'd like to grade this exam${c}. Go ahead?`,
  'reference.create': (c) => `I'd like to create a reference sheet${c}. Should I start?`,
  'materials.classify': (c) => `I'd like to sort the new files${c}. Is that okay?`,
  'materials.digest': (c) => `I'd like to prepare the PDFs${c}. Should I start?`,
}

const JOB_QUESTIONS_FR: Record<string, (course: string) => string> = {
  'course.plan': (c) => `Je voudrais replanifier le programme${c}. Ça vous va ?`,
  'lesson.create': (c) => `Je voudrais rédiger une nouvelle leçon${c}. Je lance ?`,
  'lesson.translate': (c) => `Je voudrais traduire une leçon${c}. Je continue ?`,
  'bank.build': (c) => `Je voudrais créer les questions d’examen${c}. On y va ?`,
  'bank.extend': (c) => `Je voudrais ajouter de nouvelles questions d’examen${c}. On lance ?`,
  'exam.grade': (c) => `Je voudrais corriger cet examen${c}. C’est bon ?`,
  'reference.create': (c) => `Je voudrais créer une fiche mémo${c}. Je lance ?`,
  'materials.classify': (c) => `Je voudrais trier les nouveaux fichiers${c}. C’est bon ?`,
  'materials.digest': (c) => `Je voudrais préparer les PDF${c}. Je lance ?`,
}

const ROLE_LABELS_FR: Record<string, string> = {
  course: 'support de cours',
  exercise: 'exercice',
  notes: 'notes',
  work: 'travail personnel',
  ignore: 'ignoré',
  '': 'détecté automatiquement',
}

export function describeProposal(
  steps: { name: string; arguments: Record<string, unknown>; meta: ToolProposalMeta }[],
  lang: string = 'en',
): ConversationalProposal {
  const fr = lang === 'fr'
  const danger = steps.some((s) => s.meta.danger)
  if (steps.length > 1) {
    return {
      prompt: fr
        ? `Je voudrais effectuer ces ${steps.length} actions — c’est bon pour vous ?`
        : `I'd like to do these ${steps.length} things — okay with you?`,
      yesLabel: fr ? (danger ? 'Oui, continuer' : 'Oui, vas-y') : danger ? 'Yes, continue' : 'Yes, go ahead',
      noLabel: fr ? 'Non' : 'No',
      doneLabel: fr ? 'C’est fait' : 'Done',
      skippedLabel: fr ? 'Annulé' : 'Skipped',
      danger,
    }
  }
  const step = steps[0]
  if (!step) {
    return {
      prompt: fr ? 'Je peux continuer ?' : 'Shall I go ahead?',
      yesLabel: fr ? 'Oui' : 'Yes',
      noLabel: fr ? 'Non' : 'No',
      doneLabel: fr ? 'C’est fait' : 'Done',
      skippedLabel: fr ? 'Annulé' : 'Skipped',
      danger: false,
    }
  }
  const args = step.arguments
  const course = courseDisplayName(asStr(args.course_id))
  const forCourseEn = course ? ` for “${course}”` : ''
  const inCourseEn = course ? ` in “${course}”` : ''
  const forCourseFr = course ? ` pour « ${course} »` : ''
  const inCourseFr = course ? ` dans « ${course} »` : ''
  const title = asStr(args.title)
  const path = asStr(args.path)
  const targetId = asStr(args.id || args.lesson_id || args.module_id || args.slug)

  let prompt = ''
  let yesLabel = fr ? 'Oui' : 'Yes'
  let noLabel = fr ? 'Non' : 'No'

  switch (step.name) {
    case 'run_ai_job': {
      const jt = asStr(args.job_type || args.type)
      const fn = fr ? JOB_QUESTIONS_FR[jt] : JOB_QUESTIONS_EN[jt]
      prompt = fn
        ? fn(forCourseFr && fr ? forCourseFr : forCourseEn)
        : fr
          ? `Je voudrais lancer une tâche en arrière-plan${forCourseFr}. Ça vous va ?`
          : `I'd like to run a background task${forCourseEn}. Should I start?`
      yesLabel = fr ? 'Oui, lancer' : 'Yes, start'
      break
    }
    case 'delete_entity': {
      const ent = asStr(args.entity) || (fr ? 'cet élément' : 'this item')
      const named = targetId ? (fr ? ` « ${targetId} »` : ` “${targetId}”`) : ''
      prompt = fr
        ? `Je veux supprimer ${ent}${named}${ent !== 'course' ? inCourseFr : ''}. Vous êtes d’accord ?`
        : `I want to delete the ${ent}${named}${ent !== 'course' ? inCourseEn : ''}. Is that okay?`
      yesLabel = fr ? 'Oui, supprimer' : 'Yes, delete'
      noLabel = fr ? 'Non, garder' : 'No, keep it'
      break
    }
    case 'create_course': {
      prompt = fr
        ? `Je voudrais créer un nouveau cours${title ? ` nommé « ${title} »` : ''}. Je le crée ?`
        : `I'd like to create a new course${title ? ` called “${title}”` : ''}. Shall I create it?`
      yesLabel = fr ? 'Oui, créer' : 'Yes, create'
      break
    }
    case 'update_course': {
      prompt = fr
        ? `Je voudrais mettre à jour les informations${forCourseFr || ' du cours'}. Ça vous va ?`
        : `I'd like to update the details${forCourseEn || ' for this course'}. Okay with you?`
      yesLabel = fr ? 'Oui, modifier' : 'Yes, update'
      break
    }
    case 'set_file_role': {
      const roleEn = ROLE_LABELS[asStr(args.role)] ?? (asStr(args.role) || 'auto-detected')
      const roleFr = ROLE_LABELS_FR[asStr(args.role)] ?? (asStr(args.role) || 'détecté automatiquement')
      prompt = fr
        ? `Je voudrais classer « ${path || 'ce fichier'} » comme ${roleFr}${inCourseFr}. C’est bon ?`
        : `I'd like to mark “${path || 'this file'}” as ${roleEn}${inCourseEn}. Sound good?`
      break
    }
    case 'manage_syllabus': {
      const act = asStr(args.action)
      if (act === 'delete_lesson' || act === 'delete_module') {
        const whatFr = act === 'delete_module' ? 'ce module' : 'cette leçon'
        const whatEn = act === 'delete_module' ? 'module' : 'lesson'
        prompt = fr
          ? `Je veux supprimer ${whatFr}${targetId ? ` « ${targetId} »` : ''}${inCourseFr}. Vous êtes d’accord ?`
          : `I want to delete the ${whatEn}${targetId ? ` “${targetId}”` : ''}${inCourseEn}. Is that okay?`
        yesLabel = fr ? 'Oui, supprimer' : 'Yes, delete'
        noLabel = fr ? 'Non, garder' : 'No, keep it'
      } else if (act === 'create_lesson') {
        prompt = fr
          ? `Je voudrais ajouter une leçon${title ? ` « ${title} »` : ''}${inCourseFr}. Je l’ajoute ?`
          : `I'd like to add a lesson${title ? ` “${title}”` : ''}${inCourseEn}. Shall I add it?`
        yesLabel = fr ? 'Oui, ajouter' : 'Yes, add it'
      } else if (act === 'rename_module') {
        prompt = fr
          ? `Je voudrais renommer le module${title ? ` en « ${title} »` : ''}${inCourseFr}. C’est bon ?`
          : `I'd like to rename the module${title ? ` to “${title}”` : ''}${inCourseEn}. Okay?`
      } else {
        prompt = fr
          ? `Je voudrais réorganiser le programme${inCourseFr}. Ça vous va ?`
          : `I'd like to reorder the syllabus${inCourseEn}. Does that sound good?`
      }
      break
    }
    case 'manage_study_items': {
      const kind = asStr(args.kind || args.entity || 'item').replaceAll('_', ' ')
      prompt = fr
        ? `Je voudrais mettre à jour ${kind}${title ? ` « ${title} »` : ''}${inCourseFr}. Je continue ?`
        : `I'd like to update ${kind}${title ? ` “${title}”` : ''}${inCourseEn}. Go ahead?`
      break
    }
    case 'start_exam': {
      const kindFr = asStr(args.kind) === 'sprint' ? 'un sprint de révision' : asStr(args.kind) === 'relearn' ? 'une session de reprise' : 'un examen d’entraînement'
      const kindEn = asStr(args.kind) === 'sprint' ? 'a quick review sprint' : asStr(args.kind) === 'relearn' ? 'a relearn session' : 'a practice exam'
      prompt = fr
        ? `Je peux lancer ${kindFr}${forCourseFr} ?`
        : `Ready for me to start ${kindEn}${forCourseEn}?`
      yesLabel = fr ? 'Oui, commencer' : 'Yes, start'
      noLabel = fr ? 'Plus tard' : 'Not now'
      break
    }
    default:
      prompt = fr
        ? `Je voudrais faire ceci : ${step.meta.title}. Ça vous va ?`
        : `I'd like to: ${step.meta.title}. Is that okay?`
  }

  return {
    prompt,
    yesLabel,
    noLabel,
    doneLabel: fr ? 'C’est fait' : 'Done',
    skippedLabel: fr ? 'D’accord, annulé' : 'Skipped',
    danger,
  }
}

export function describeToolCall(name: string, args: Record<string, unknown>): ToolProposalMeta {
  const spec = ACTION_MAP.get(name as ToolName)
  const tier: ActionTier = spec?.tier ?? 2
  const danger =
    name === 'delete_entity' ||
    (name === 'manage_syllabus' && (asStr(args.action) === 'delete_module' || asStr(args.action) === 'delete_lesson'))

  let providerMeta: string | undefined
  let detail: string | undefined
  if (name === 'run_ai_job') {
    const appStore = useAppStore()
    const jt = asStr(args.job_type || args.type)
    const provider = appStore.info?.settings.provider ?? ''
    const tierName = appStore.info?.routing?.job_tiers?.[jt] ?? ''
    const model =
      appStore.info?.settings.model ||
      (provider && tierName ? appStore.info?.routing?.tier_models?.[provider]?.[tierName] : '') ||
      ''
    providerMeta = [provider, model, tierName].filter(Boolean).join(' · ') || undefined
    if (provider) detail = `Runs in the background with ${model || provider}.`
  } else if (danger) {
    detail = 'This cannot be undone automatically.'
  }

  return {
    name: name as ToolName,
    tier,
    title: humanToolAction(name, args),
    detail,
    danger,
    providerMeta,
  }
}

export async function executeToolCall(
  name: string,
  args: Record<string, unknown>,
  ctx: ActionContext,
): Promise<ActionResult> {
  const check = isToolAllowed(name, args, ctx)
  if (!check.allowed) {
    return { ok: false, output: check.reason ?? 'Action blocked.', error: 'FORBIDDEN' }
  }
  const spec = ACTION_MAP.get(name as ToolName)
  if (!spec) {
    return { ok: false, output: `Unknown tool: ${name}`, error: 'UNKNOWN_TOOL' }
  }
  try {
    return await spec.run(args, ctx)
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e)
    return { ok: false, output: msg, error: msg }
  }
}

export function getPaletteActions(ctx?: ActionContext): PaletteActionEntry[] {
  const scope = getEffectiveScope(ctx)
  const courseId = ctx?.activeCourseId ?? null
  const entries: PaletteActionEntry[] = []

  if (courseId) {
    entries.push(
      { value: 'tab:learn', group: 'course', labelKey: 'tabs.learn', icon: 'i-lucide-book-open', tool: 'navigate', args: { page: 'learn', course_id: courseId } },
      { value: 'tab:practice', group: 'course', labelKey: 'tabs.practice', icon: 'i-lucide-graduation-cap', tool: 'navigate', args: { page: 'practice', course_id: courseId } },
      { value: 'tab:glossary', group: 'course', labelKey: 'tabs.glossary', icon: 'i-lucide-book-a', tool: 'navigate', args: { page: 'glossary', course_id: courseId } },
      { value: 'tab:reference', group: 'course', labelKey: 'tabs.reference', icon: 'i-lucide-file-text', tool: 'navigate', args: { page: 'reference', course_id: courseId } },
    )
    if (scope === 'owner') {
      entries.push(
        { value: 'tab:sources', group: 'course', labelKey: 'tabs.sources', icon: 'i-lucide-folder-open', tool: 'navigate', args: { page: 'sources', course_id: courseId } },
        { value: 'tab:course-settings', group: 'course', labelKey: 'tabs.settings', icon: 'i-lucide-sliders-horizontal', tool: 'navigate', args: { page: 'course-settings', course_id: courseId } },
      )
    }
  }

  entries.push({ value: 'nav:home', group: 'nav', labelKey: 'command.home', icon: 'i-lucide-library', tool: 'navigate', args: { page: 'home' } })
  if (scope === 'owner') {
    entries.push(
      { value: 'nav:new', group: 'nav', labelKey: 'command.newCourse', icon: 'i-lucide-plus', tool: 'navigate', args: { page: 'new' } },
      { value: 'nav:analytics', group: 'nav', labelKey: 'command.analytics', icon: 'i-lucide-bar-chart-2', tool: 'navigate', args: { page: 'analytics' } },
      { value: 'nav:settings', group: 'nav', labelKey: 'command.settings', icon: 'i-lucide-settings', tool: 'navigate', args: { page: 'settings' } },
      { value: 'nav:library', group: 'nav', labelKey: 'command.switchLibrary', icon: 'i-lucide-folder-sync', tool: 'navigate', args: { page: 'library' } },
    )
  }

  if (scope !== 'read') {
    entries.push({ value: 'act:tasks', group: 'action', labelKey: 'command.tasks', icon: 'i-lucide-activity', tool: 'ui_control', args: { jobs_drawer: true } })
  }
  if (scope === 'owner') {
    entries.push({ value: 'act:theme', group: 'action', labelKey: 'command.toggleTheme', icon: 'i-lucide-sun-moon', tool: 'update_settings', args: {} })
  }

  return entries
}
