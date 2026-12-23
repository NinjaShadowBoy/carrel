import { pairingCode } from '~/lib/pairing'
import { watchEffect } from 'vue'
import { createAgent, registerTools } from '@ui-sdk/vue/agent'
import { setUnpairedHandler } from '~/api/client'
import { setLocale } from '~/i18n'
import { installDiagnostics } from '~/lib/diag'
import { onUnpairedDevice } from '~/lib/pwa'
import { useAppStore } from '~/stores/app'
import { useJobsStore } from '~/stores/jobs'
import { useUiStore } from '~/stores/ui'

export default defineNuxtPlugin((nuxtApp) => {
  const appStore = useAppStore()
  const jobsStore = useJobsStore()
  const uiStore = useUiStore()
  const router = useRouter()

  installDiagnostics(nuxtApp.vueApp)

  watchEffect(() => {
    appStore.applyTheme()
    if (appStore.info) setLocale(appStore.info.settings.ui_lang)
  })

  setUnpairedHandler(() => {
    if (appStore.unpaired) return
    appStore.unpaired = true
    appStore.info = null
    void onUnpairedDevice()
    const cur = router.currentRoute.value
    if (cur.matched.length && cur.name !== 'pair') void router.replace({ name: 'pair', query: { code: pairingCode(location.href) || undefined } })
  })

  // Register @ui-sdk/vue agent handle + WebMCP tools (gates destructive actions via confirmDialog).
  if (typeof window !== 'undefined') {
    const agent = createAgent({
      allow: (step) => (step.confirm ? uiStore.confirmDialog(step.confirm) : true),
    })
    ;(window as Window & { __carrelAgent?: typeof agent }).__carrelAgent = agent
    registerTools(agent, {
      allow: () => true,
    })
  }

  jobsStore.connectEvents()
  void jobsStore.loadJobs()
})
