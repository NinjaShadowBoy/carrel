/**
 * Cross-browser, strictly non-blocking FLIP morph coordinator between
 * library course cards (`pages/index.vue`) and the course header (`pages/c/[id].vue`).
 *
 * Uses pure Web Animations API (`element.animate`) instead of blocking
 * `router.beforeResolve` on `document.startViewTransition`, so navigation
 * always commits immediately on Firefox, Chromium, Safari, and WebKitGTK.
 */

export interface MorphRect {
  left: number
  top: number
  width: number
  height: number
}

export interface MorphSnapshot {
  courseId: string
  direction: 'enter' | 'exit'
  shell: MorphRect
  icon: MorphRect | null
  title: MorphRect | null
  bg: string
  borderColor: string
  radius: string
  capturedAt: number
}

const EASE_OUT_QUINT = 'cubic-bezier(0.22, 1, 0.36, 1)'
const MORPH_MS = 200
const SNAPSHOT_TTL_MS = 240

let pendingSnapshot: MorphSnapshot | null = null
let morphClassTimer: number | null = null

function markMorphActive(): void {
  if (typeof document === 'undefined' || typeof window === 'undefined') return
  document.documentElement.classList.add('crl-morphing')
  if (morphClassTimer !== null) window.clearTimeout(morphClassTimer)
  morphClassTimer = window.setTimeout(() => {
    document.documentElement.classList.remove('crl-morphing')
    morphClassTimer = null
  }, MORPH_MS + 60)
}

function readRect(el: Element | null): MorphRect | null {
  if (!el || typeof el.getBoundingClientRect !== 'function') return null
  const r = el.getBoundingClientRect()
  if (r.width < 1 || r.height < 1) return null
  return { left: r.left, top: r.top, width: r.width, height: r.height }
}

function escapeAttr(val: string): string {
  if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
    return CSS.escape(val)
  }
  return val.replace(/["\\]/g, '\\$&')
}

function findPart(courseId: string, part: 'shell' | 'icon' | 'title'): HTMLElement | null {
  if (typeof document === 'undefined') return null
  const parts = document.querySelectorAll<HTMLElement>(`[data-morph-${part}="${escapeAttr(courseId)}"]`)
  return Array.from(parts).find(el => !el.closest('.crl-page-leave-active')) ?? null
}

export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return true
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches
}

/** Captures the currently mounted source element's geometry before route commit. */
export function captureCourseMorph(courseId: string, direction: 'enter' | 'exit'): void {
  pendingSnapshot = null
  if (!courseId || prefersReducedMotion()) return
  const shellEl = findPart(courseId, 'shell')
  const shell = readRect(shellEl)
  if (!shell || !shellEl) return
  const cs = window.getComputedStyle(shellEl)
  pendingSnapshot = {
    courseId,
    direction,
    shell,
    icon: readRect(findPart(courseId, 'icon')),
    title: readRect(findPart(courseId, 'title')),
    bg: cs.backgroundColor || 'var(--surface)',
    borderColor: cs.borderTopColor || 'var(--rule)',
    radius: direction === 'enter' ? cs.borderRadius || '14px' : '0px',
    capturedAt: Date.now(),
  }
  markMorphActive()
}

export function consumeMorphSnapshot(courseId: string): MorphSnapshot | null {
  const snap = pendingSnapshot
  pendingSnapshot = null
  if (!snap || snap.courseId !== courseId) return null
  if (Date.now() - snap.capturedAt > SNAPSHOT_TTL_MS) return null
  return snap
}

function animateFlip(
  el: HTMLElement | null,
  from: MorphRect | null,
  duration = MORPH_MS,
): void {
  if (!el || !from || typeof el.animate !== 'function') return
  const to = readRect(el)
  if (!to) return
  const dx = from.left - to.left
  const dy = from.top - to.top
  // Never stretch a line of type across the width of its container.
  const text = el.hasAttribute('data-morph-title')
  const sx = text ? Math.max(.85, Math.min(1.16, from.height / to.height)) : from.width / to.width
  const sy = text ? sx : from.height / to.height
  if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 && Math.abs(sx - 1) < 0.01 && Math.abs(sy - 1) < 0.01) {
    return
  }
  try {
    if (typeof el.getAnimations === 'function') {
      for (const a of el.getAnimations()) {
        if (a.id === 'crl-morph') a.cancel()
      }
    }
    const anim = el.animate(
      [
        { transformOrigin: 'top left', transform: `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})` },
        { transformOrigin: 'top left', transform: 'translate3d(0, 0, 0) scale(1, 1)' },
      ],
      { duration, easing: EASE_OUT_QUINT, fill: 'backwards' },
    )
    if (anim) anim.id = 'crl-morph'
  } catch {
    // Animation failures must never disrupt navigation.
  }
}

function spawnShellGhost(snap: MorphSnapshot, to: MorphRect): void {
  if (typeof document === 'undefined') return
  const ghost = document.createElement('div')
  ghost.setAttribute('aria-hidden', 'true')
  Object.assign(ghost.style, {
    position: 'fixed',
    left: `${snap.shell.left}px`,
    top: `${snap.shell.top}px`,
    width: `${snap.shell.width}px`,
    height: `${snap.shell.height}px`,
    background: 'transparent',
    border: `1px solid ${snap.borderColor}`,
    borderRadius: snap.radius,
    pointerEvents: 'none',
    zIndex: '45',
    boxSizing: 'border-box',
    transformOrigin: 'top left',
    willChange: 'transform, opacity',
  })
  document.body.appendChild(ghost)

  const remove = () => {
    ghost.remove()
  }

  if (typeof ghost.animate !== 'function') {
    remove()
    return
  }

  const dx = to.left - snap.shell.left
  const dy = to.top - snap.shell.top
  const sx = to.width / snap.shell.width
  const sy = to.height / snap.shell.height

  try {
    const anim = ghost.animate(
      [
        {
          transform: 'translate3d(0, 0, 0) scale(1, 1)',
          opacity: '0.7',
        },
        {
          transform: `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})`,
          opacity: '0',
        },
      ],
      { duration: MORPH_MS, easing: EASE_OUT_QUINT, fill: 'forwards' },
    )
    anim.onfinish = remove
    anim.oncancel = remove
    window.setTimeout(remove, MORPH_MS + 120)
  } catch {
    remove()
  }
}

/** Called synchronously by the destination mount hook, before its first paint.
 * A slow route or an absent card skips the effect instead of replaying it later. */
export function playCourseMorph(courseId?: string): void {
  const snap = consumeMorphSnapshot(courseId ?? pendingSnapshot?.courseId ?? '')
  if (!snap || prefersReducedMotion()) return
  const shell = findPart(snap.courseId, 'shell')
  if (!shell) return
  if (snap.direction === 'exit') shell.scrollIntoView?.({ block: 'nearest', behavior: 'instant' })
  const rect = readRect(shell)
  if (!rect) return
  markMorphActive()
  spawnShellGhost(snap, rect)
  animateFlip(findPart(snap.courseId, 'icon'), snap.icon)
  animateFlip(findPart(snap.courseId, 'title'), snap.title, 180)
}
