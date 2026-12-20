import { ref } from 'vue'
import { api } from '../api/client'
import { i18n } from '../i18n'
import { confirmDialog } from '../stores/confirm'
import { reportError, toast } from '../stores/toasts'

const quitting = ref(false)
const quitRequested = ref(false)

export function useQuitApp() {
  async function quitApp() {
    if (quitting.value) return
    const t = i18n.global.t
    if (!(await confirmDialog({ title: t('settings.confirmQuit'), confirmLabel: t('settings.quit'), danger: true }))) {
      return
    }
    quitting.value = true
    try {
      await api.shutdownApp()
      quitRequested.value = true
      toast({ kind: 'info', title: t('settings.quitting') })
    } catch (e) {
      reportError(e)
    } finally {
      quitting.value = false
    }
  }

  return { quitting, quitRequested, quitApp }
}
