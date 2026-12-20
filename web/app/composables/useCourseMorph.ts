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
const MORPH_MS = 360
const SNAPSHOT_TTL_MS = 1800

let pendingSnapshot: MorphSnapshot | null = null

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
  return document.querySelector<HTMLElement>(`[data-morph-${part}="${escapeAttr(courseId)}"]`)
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
  const sx = from.width / to.width
  const sy = from.height / to.height
  if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 && Math.abs(sx - 1) < 0.01 && Math.abs(sy - 1) < 0.01) {
    return
  }
  try {
    el.animate(
      [
        { transformOrigin: 'top left', transform: `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})` },
        { transformOrigin: 'top left', transform: 'translate3d(0, 0, 0) scale(1, 1)' },
      ],
      { duration, easing: EASE_OUT_QUINT },
    )
  } catch {
    // Animation failures must never disrupt navigation.
  }
}

function spawnShellGhost(snap: MorphSnapshot, to: MorphRect, toRadius: string): void {
  if (typeof document === 'undefined') return
  const ghost = document.createElement('div')
  ghost.setAttribute('aria-hidden', 'true')
  Object.assign(ghost.style, {
    position: 'fixed',
    left: `${snap.shell.left}px`,
    top: `${snap.shell.top}px`,
    width: `${snap.shell.width}px`,
    height: `${snap.shell.height}px`,
    background: snap.bg,
    border: `1px solid ${snap.borderColor}`,
    borderRadius: snap.radius,
    pointerEvents: 'none',
    zIndex: '60',
    boxSizing: 'border-box',
    transformOrigin: 'top left',
    willChange: 'transform, opacity, border-radius',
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
          borderRadius: snap.radius,
          opacity: '0.96',
        },
        {
          transform: `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})`,
          borderRadius: toRadius,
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

/**
 * Plays the FLIP morph onto the newly mounted destination elements.
 * Retries a couple of animation frames so async route chunks can paint first.
 */
export function playCourseMorph(courseId: string): void {
  if (prefersReducedMotion()) {
    pendingSnapshot = null
    return
  }
  const snap = consumeMorphSnapshot(courseId)
  if (!snap) return

  let attempts = 0
  const maxAttempts = 12

  const tryPlay = () => {
    attempts += 1
    const shellEl = findPart(courseId, 'shell')
    const shellRect = readRect(shellEl)
    if (!shellEl || !shellRect) {
      if (attempts < maxAttempts) requestAnimationFrame(tryPlay)
      return
    }

    const cs = window.getComputedStyle(shellEl)
    const toRadius = snap.direction === 'enter' ? '0px' : cs.borderRadius || '14px'

    // Expand/shrink floating shell ghost from source rect to destination rect.
    spawnShellGhost(snap, shellRect, toRadius)

    // Glide icon and title seamlessly into their destination coordinates.
    animateFlip(findPart(courseId, 'icon'), snap.icon)
    animateFlip(findPart(courseId, 'title'), snap.title, 300)

    // Subtle lift-in on destination page body or target card so the morph feels grounded.
    const bodyEl =
      snap.direction === 'enter'
        ? document.querySelector<HTMLElement>('.tab-page')
        : null
    if (bodyEl && typeof bodyEl.animate === 'function') {
      try {
        bodyEl.animate(
          [
            { opacity: 0.25, transform: 'translate3d(0, 10px, 0)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0)' },
          ],
          { duration: 300, easing: EASE_OUT_QUINT },
        )
      } catch {
        // Ignore animation errors.
      }
    } else if (snap.direction === 'exit' && typeof shellEl.animate === 'function') {
      try {
        shellEl.scrollIntoView({ block: 'nearest', behavior: 'instant' as ScrollBehavior })
        shellEl.animate(
          [
            { opacity: 0.4, transform: 'scale(0.985)' },
            { opacity: 1, transform: 'scale(1)' },
          ],
          { duration: 280, easing: EASE_OUT_QUINT },
        )
      } catch {
        // Ignore animation errors.
      }
    }
  }

  requestAnimationFrame(tryPlay)
}
