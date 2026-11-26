// Shared CRUD lifecycle helper: optimistic updates, dependency cascade confirmation,
// and server-side staged Undo toasts.
import { api, ApiError } from '~/api/client'
import type { DeleteResponse, DependentRef } from '~/api/types'
import { i18n } from '~/i18n'
import { confirmDialog } from '~/stores/confirm'
import { reportError, toast } from '~/stores/toasts'

export interface DeleteWithUndoOptions {
  /** Human label for the deleted item, shown in toasts and confirm dialogs. */
  label: string
  /** Performs the API delete; called with `force = false` first, then `true` after cascade confirmation. */
  action: (force: boolean) => Promise<DeleteResponse>
  /** Optional confirmation before irreversible deletes. */
  confirmBefore?: {
    title: string
    description?: string
    confirmLabel?: string
  }
  /** Immediate optimistic removal from local state (< 1 ms feedback). */
  onOptimistic?: () => void
  /** Rollback local state if the request fails or the user cancels cascade confirmation. */
  onRollback?: () => void
  /** Called after server-side Undo succeeds so local state stays fresh. */
  onRestored?: () => unknown
  /** Called after final deletion succeeds. */
  onDeleted?: (res: DeleteResponse) => unknown
}

function summarizeDependents(deps: DependentRef[]): string {
  const max = 6
  const lines = deps.slice(0, max).map((d) => `• ${d.label || d.id}`)
  if (deps.length > max) {
    lines.push(i18n.global.t('lifecycle.andMore', { n: deps.length - max }))
  }
  return lines.join('\n')
}

export async function runDeleteWithUndo(opts: DeleteWithUndoOptions): Promise<boolean> {
  const t = i18n.global.t
  if (opts.confirmBefore) {
    const ok = await confirmDialog({
      title: opts.confirmBefore.title,
      description: opts.confirmBefore.description,
      confirmLabel: opts.confirmBefore.confirmLabel ?? t('lifecycle.delete'),
      danger: true,
    })
    if (!ok) return false
  }

  opts.onOptimistic?.()
  let res: DeleteResponse
  try {
    res = await opts.action(false)
  } catch (e) {
    if (e instanceof ApiError && e.code === 'HAS_DEPENDENTS' && e.dependents?.length) {
      opts.onRollback?.()
      const count = e.dependents.length
      const confirmed = await confirmDialog({
        title: t('lifecycle.hasDependentsTitle', { label: opts.label }),
        description: `${e.message}\n${summarizeDependents(e.dependents)}`,
        confirmLabel: t('lifecycle.deleteAnyway', { n: count }, count),
        danger: true,
      })
      if (!confirmed) return false
      opts.onOptimistic?.()
      try {
        res = await opts.action(true)
      } catch (e2) {
        opts.onRollback?.()
        reportError(e2)
        return false
      }
    } else {
      opts.onRollback?.()
      reportError(e)
      return false
    }
  }

  await opts.onDeleted?.(res)

  if (res.undo_token) {
    const token = res.undo_token
    toast(
      {
        kind: 'info',
        title: t('lifecycle.deletedToast', { label: opts.label }),
        link: {
          label: t('ux.undo'),
          action: () => {
            void api
              .undo(token)
              .then(async () => {
                await opts.onRestored?.()
                toast({ kind: 'ok', title: t('lifecycle.restoredToast', { label: opts.label }) })
              })
              .catch((err) => reportError(err, t('lifecycle.undoFailed')))
          },
        },
      },
      14_000,
    )
  } else if (!res.already_deleted) {
    toast({ kind: 'ok', title: t('lifecycle.deletedToast', { label: opts.label }) })
  }
  return true
}
