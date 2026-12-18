// Installable app on a paired phone. The service worker (pwa/sw.js) keeps
// the app shell, so the installed app opens and explains when the PC is
// unreachable. It runs only on a paired device in a secure context (HTTPS
// through Tailscale); the PC never registers it.
import { reactive } from 'vue'
import { store } from './storage'
import { reportClientError } from './diag'
import { forgetAll } from '../stores/offline'

const PAIRED_KEY = 'carrel.paired_device'

interface InstallPromptEvent extends Event {
  prompt(): Promise<void>
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>
}

export const pwa = reactive({
  /** Chrome's deferred install prompt (Android, desktop) */
  prompt: null as InstallPromptEvent | null,
  /** running as the installed app */
  standalone:
    (typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia('(display-mode: standalone)').matches) ||
    (typeof navigator !== 'undefined' && (navigator as Navigator & { standalone?: boolean }).standalone === true),
  /** iPhone or iPad Safari: install through Share > Add to Home Screen */
  ios: /iPhone|iPad|iPod/.test(navigator.userAgent),
  /** service workers and installing need HTTPS (or localhost) */
  secure: window.isSecureContext,
})

// The event fires early, before any screen asks for it.
window.addEventListener('beforeinstallprompt', (e) => {
  e.preventDefault()
  pwa.prompt = e as InstallPromptEvent
})
window.addEventListener('appinstalled', () => {
  pwa.prompt = null
  pwa.standalone = true
})

export async function installApp() {
  const p = pwa.prompt
  if (!p) return
  pwa.prompt = null
  await p.prompt()
}

let registered = false

/** Called once the app knows it runs on a paired device. */
export function onPairedDevice() {
  store.set(PAIRED_KEY, true)
  if (registered || !import.meta.env.PROD || !('serviceWorker' in navigator) || !window.isSecureContext) return
  registered = true
  navigator.serviceWorker.register('./sw.js').catch((err: unknown) => {
    registered = false
    // A missing or broken sw.js leaves the phone without its offline shell.
    reportClientError({
      kind: 'pwa',
      message: `sw register: ${err instanceof Error ? err.message : String(err)}`,
    })
  })
}

/** Called when this device unpairs itself. */
export async function onUnpairedDevice() {
  registered = false
  store.del(PAIRED_KEY)
  // A revoked phone keeps no copy of the study data.
  await forgetAll()
  if (!('serviceWorker' in navigator)) return
  const regs = await navigator.serviceWorker.getRegistrations().catch(() => [])
  await Promise.all(regs.map((r) => r.unregister()))
}

/** This browser was a paired device: an unreachable backend means the PC. */
export const wasPairedDevice = () => store.get<boolean>(PAIRED_KEY) === true
