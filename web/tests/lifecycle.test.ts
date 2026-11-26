import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { api, ApiError, net, setNoLibraryHandler } from '~/api/client'
import { runDeleteWithUndo } from '~/composables/useLifecycle'
import { useUiStore } from '~/stores/ui'

describe('Lifecycle, concurrency, offline, and optimistic UX', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
    net.offline = false
    net.browserOffline = false
    setNoLibraryHandler(() => {})
  })

  it('provides optimistic UI feedback in < 100ms even when API takes 350ms, and supports server Undo', async () => {
    const items = [{ id: 'a' }, { id: 'b' }]
    let optimisticMs = -1
    let restored = false
    const startedAt = performance.now()

    vi.spyOn(api, 'undo').mockResolvedValueOnce({
      ok: true,
      restored: { kind: 'record', course: 'C', id: 'a', label: 'Item A' },
    })

    const done = runDeleteWithUndo({
      label: 'Item A',
      onOptimistic: () => {
        optimisticMs = performance.now() - startedAt
        items.splice(0, 1)
      },
      onRollback: () => {
        items.unshift({ id: 'a' })
      },
      action: () =>
        new Promise((resolve) =>
          setTimeout(() => resolve({ ok: true, undo_token: 'u-123', expires_at: 9_999_999_999 }), 350),
        ),
      onRestored: () => {
        restored = true
        items.unshift({ id: 'a' })
      },
    })

    // Optimistic update must apply synchronously (< 100ms) while request is still pending
    expect(optimisticMs).toBeGreaterThanOrEqual(0)
    expect(optimisticMs).toBeLessThan(100)
    expect(items).toEqual([{ id: 'b' }])

    const ok = await done
    expect(ok).toBe(true)

    // Undo toast must be present and clicking it invokes POST /api/undo/{token}
    const ui = useUiStore()
    const undoToast = ui.toasts.find((t) => t.link?.label)
    expect(undoToast).toBeTruthy()
    undoToast!.link!.action()
    await vi.waitFor(() => expect(restored).toBe(true))
    expect(api.undo).toHaveBeenCalledWith('u-123')
    expect(items).toEqual([{ id: 'a' }, { id: 'b' }])
  })

  it('rolls back optimistic delete and asks cascade confirmation on 409 HAS_DEPENDENTS', async () => {
    const ui = useUiStore()
    const items = ['lesson-1']
    let calls = 0
    let seenRolledBack = false
    let dialogDesc = ''

    vi.spyOn(ui, 'confirmDialog').mockImplementationOnce(async (req) => {
      seenRolledBack = items.length === 1 && items[0] === 'lesson-1'
      dialogDesc = typeof req === 'string' ? req : (req.description ?? '')
      return true
    })

    const ok = await runDeleteWithUndo({
      label: 'Lesson 1',
      onOptimistic: () => {
        items.length = 0
      },
      onRollback: () => {
        items.push('lesson-1')
      },
      action: async (force) => {
        calls++
        if (!force) {
          throw new ApiError(409, 'Lesson is referenced', 'req-1', {
            code: 'HAS_DEPENDENTS',
            dependents: [{ kind: 'glossary_term', id: 't1', label: 'Glossary term: Alpha' }],
          })
        }
        return { ok: true, removed_dependents: 1 }
      },
    })

    expect(seenRolledBack).toBe(true)
    expect(dialogDesc).toContain('Glossary term: Alpha')
    expect(ok).toBe(true)
    expect(calls).toBe(2)
    expect(items).toEqual([])
  })

  it('handles 409 STALE_VERSION without triggering no-library redirect and shows Refresh toast', async () => {
    const onNoLibrary = vi.fn()
    setNoLibraryHandler(onNoLibrary)

    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          error: 'This item changed elsewhere.',
          code: 'STALE_VERSION',
          message: 'This item changed elsewhere.',
          hint: 'Refresh to load the latest changes.',
          current_etag: '"v1-fresh"',
        }),
        { status: 409, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    let caught: unknown = null
    try {
      await api.updateCourse('C', { title: 'Stale Edit' })
    } catch (e) {
      caught = e
    }
    expect(caught).toBeInstanceOf(ApiError)
    const apiErr = caught as ApiError
    expect(apiErr.status).toBe(409)
    expect(apiErr.code).toBe('STALE_VERSION')
    expect(apiErr.currentEtag).toBe('"v1-fresh"')
    expect(onNoLibrary).not.toHaveBeenCalled()

    const refreshed = vi.fn()
    const ui = useUiStore()
    ui.reportError(apiErr, 'Save failed', refreshed)
    const conflictToast = ui.toasts.find((t) => t.link?.label === 'Refresh')
    expect(conflictToast).toBeTruthy()
    conflictToast!.link!.action()
    expect(refreshed).toHaveBeenCalledTimes(1)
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

  it('keeps accessible semantic controls across lifecycle UI components', async () => {
    const fs = await import('node:fs')
    const path = await import('node:path')
    const root = path.resolve(import.meta.dirname, '..', 'app')
    const checked = [
      'components/AppHeader.vue',
      'components/JobsDrawer.vue',
      'components/MaterialsPanel.vue',
      'components/lesson/ThreadCard.vue',
      'pages/c/[id]/settings.vue',
      'pages/c/[id]/glossary.vue',
      'pages/c/[id]/practice.vue',
    ]
    for (const rel of checked) {
      const src = fs.readFileSync(path.join(root, rel), 'utf8')
      // Guard against non-accessible clickable divs/spans without keyboard roles
      expect(src).not.toMatch(/<div[^>]+@click=/)
      expect(src).not.toMatch(/<span[^>]+@click=/)
      // Icon-only delete buttons must carry accessible labels
      if (src.includes('i-lucide-trash-2')) {
        expect(src).toMatch(/aria-label|lifecycle\.delete|lifecycle\.clear|threads\.delete|common\.remove/)
      }
    }
  })
})
