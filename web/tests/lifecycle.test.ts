import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { api, ApiError, net, setNoLibraryHandler } from '~/api/client'
import { safeHttpUrl } from '~/lib/paths'
import { confirmDependents } from '~/stores/confirm'
import { useUiStore } from '~/stores/ui'

describe('Lifecycle, cascade confirmation, offline, and safe URLs', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
    net.offline = false
    net.browserOffline = false
    setNoLibraryHandler(() => {})
  })

  it('asks cascade confirmation with dependent labels on 409 HAS_DEPENDENTS', async () => {
    const ui = useUiStore()
    let dialogTitle = ''
    let dialogDesc = ''
    let dialogConfirm = ''

    vi.spyOn(ui, 'confirmDialog').mockImplementationOnce(async (req) => {
      if (typeof req !== 'string') {
        dialogTitle = req.title
        dialogDesc = req.description ?? ''
        dialogConfirm = req.confirmLabel ?? ''
      }
      return true
    })

    const err = new ApiError(409, 'Lesson is referenced', 'req-1', {
      code: 'HAS_DEPENDENTS',
      dependents: [
        { kind: 'glossary_term', id: 't1', label: 'Glossary term: Alpha' },
        { kind: 'exam_item', id: 'q1', label: 'Exam item: Q1' },
      ],
    })

    const ok = await confirmDependents('Lesson 1', err)
    expect(ok).toBe(true)
    expect(dialogTitle).toContain('Lesson 1')
    expect(dialogDesc).toContain('Glossary term: Alpha')
    expect(dialogDesc).toContain('Exam item: Q1')
    expect(dialogConfirm).toContain('2')
  })

  it('truncates long dependent lists in cascade confirmation', async () => {
    const ui = useUiStore()
    let dialogDesc = ''

    vi.spyOn(ui, 'confirmDialog').mockImplementationOnce(async (req) => {
      dialogDesc = typeof req === 'string' ? req : (req.description ?? '')
      return false
    })

    const err = new ApiError(409, 'Referenced', 'req-2', {
      code: 'HAS_DEPENDENTS',
      dependents: Array.from({ length: 8 }, (_, i) => ({
        kind: 'item',
        id: `i-${i}`,
        label: `Dependent ${i + 1}`,
      })),
    })

    const ok = await confirmDependents('Module A', err)
    expect(ok).toBe(false)
    expect(dialogDesc).toContain('Dependent 6')
    expect(dialogDesc).not.toContain('Dependent 7')
    expect(dialogDesc).toContain('2')
  })

  it('rejects mutations immediately when offline instead of silently dropping writes', async () => {
    net.browserOffline = true
    const fetchSpy = vi.spyOn(globalThis, 'fetch')

    let caught: unknown = null
    try {
      await api.saveSettings({ theme: 'dark' })
    } catch (e) {
      caught = e
    }
    expect(caught).toBeInstanceOf(ApiError)
    expect((caught as ApiError).code).toBe('OFFLINE')
    expect(fetchSpy).not.toHaveBeenCalled()
  })

  it('only allows http(s) URLs in safeHttpUrl', () => {
    expect(safeHttpUrl('https://example.com/doc')).toBe('https://example.com/doc')
    expect(safeHttpUrl('http://localhost:8080/x')).toBe('http://localhost:8080/x')
    expect(safeHttpUrl('javascript:alert(1)')).toBeNull()
    expect(safeHttpUrl('data:text/html,<script>alert(1)</script>')).toBeNull()
    expect(safeHttpUrl('')).toBeNull()
    expect(safeHttpUrl(undefined)).toBeNull()
  })

  it('ensures no direct fetch calls bypass api/client.ts in components/pages', async () => {
    const fs = await import('node:fs')
    const path = await import('node:path')
    const appDir = path.resolve(process.cwd(), 'app')
    const files = [
      'pages/c/[id]/sources.vue',
      'pages/c/[id]/practice.vue',
      'pages/c/[id]/glossary.vue',
      'pages/c/[id]/reference/[[slug]].vue',
      'pages/c/[id]/settings.vue',
      'pages/c/[id]/index.vue',
      'pages/c/[id]/lessons/[lid].vue',
      'pages/index.vue',
      'pages/settings.vue',
      'components/MaterialsPanel.vue',
      'components/JobsDrawer.vue',
      'components/exam/ExamReview.vue',
      'components/lesson/ThreadCard.vue',
    ]
    for (const rel of files) {
      const text = fs.readFileSync(path.join(appDir, rel), 'utf8')
      expect(text).not.toContain('runDeleteWithUndo')
      expect(text).not.toMatch(/\bfetch\s*\(/)
    }
  })

  it('keeps zero leftover If-Match or ETag cache references in api/client.ts', async () => {
    const fs = await import('node:fs')
    const path = await import('node:path')
    const clientSrc = fs.readFileSync(path.resolve(process.cwd(), 'app/api/client.ts'), 'utf8')
    expect(clientSrc).not.toContain('etagCache')
    expect(clientSrc).not.toContain('If-Match')
    expect(clientSrc).not.toContain('finalizeUndo')
  })
})
