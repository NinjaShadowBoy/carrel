<script setup lang="ts">
// The roaming butler. He stands quietly in the bottom-left corner (tea, a look
// around), mirrors the running AI task, bows when one finishes, and hops onto
// the lesson's highlight bar to sit while text is selected. The figure and
// its poses live in butler/ButlerFigure.vue; this component only places him:
// a crouch, a ballistic hop with the jelly stretched by the flight, a squash
// and a puff of dust on landing. Per-frame writes go to CSS variables, never
// to Vue state.
//
// He can be picked up and dropped anywhere: he dangles from the pointer, the
// jelly swinging with the drag, and the drop spot becomes his new home (kept
// per browser). A click gets a bow; a double click sends him back to the corner.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import ButlerFigure from './butler/ButlerFigure.vue'
import { POSES, jobPose, type Pose } from './butler/poses'
import { activeJobs, drawerOpen, isActive, onJob } from '../../stores/jobs'
import { mascotBar } from '../../stores/mascot'
import { useUiStore, type BarRect } from '../../stores/ui'
import { pupilOffset, type Vec } from '../../lib/mascotJelly'
import { useMediaQuery } from '../../composables/useMediaQuery'

const { t } = useI18n()
const route = useRoute()
const uiStore = useUiStore()

// Never distract during an exam, reading focus, or when opted out in Settings.
const hidden = computed(
  () =>
    !uiStore.mascotEnabled ||
    route.name === 'attempt' ||
    route.name === 'practice' ||
    route.name === 'lesson' ||
    route.name === 'reference' ||
    drawerOpen.value,
)
const quietRoute = computed(() => route.name === 'lesson' || route.name === 'reference' || route.name === 'attempt' || route.name === 'practice')

const job = computed(() => activeJobs.value.find((j) => j.status === 'running') ?? activeJobs.value[0] ?? null)
const reaction = ref<Pose | null>(null)
const idle = ref<Pose>('tea')
const flying = ref(false)
const landing = ref(false)
const dragging = ref(false)
const place = ref<'home' | 'bar'>('home')
const pose = computed<Pose>(() => {
  if (flying.value || dragging.value) return 'fly'
  if (place.value === 'bar' && mascotBar.value) return 'perch'
  if (reaction.value) return reaction.value
  if (job.value) return jobPose(job.value)
  return idle.value
})

// Idle: two cups of tea, one look around, and again.
let idleTimer = 0
watch(
  pose,
  (p) => {
    clearTimeout(idleTimer)
    if (p !== 'tea' && p !== 'look') return
    const loops = p === 'tea' ? 2 : 1
    idleTimer = window.setTimeout(() => (idle.value = p === 'tea' ? 'look' : 'tea'), POSES[p].period * loops)
  },
  { immediate: true },
)

// gaze follows the pointer only in some poses; settle it on every change
watch(pose, () => wake())

// A bow when a task finishes, an apologetic shrug when one fails.
let reactTimer = 0
onJob((j, prev) => {
  if (!prev || !isActive(prev) || isActive(j)) return
  const r: Pose | null = j.status === 'done' ? 'bow' : j.status === 'failed' ? 'oops' : null
  if (!r) return
  reaction.value = r
  clearTimeout(reactTimer)
  reactTimer = window.setTimeout(() => (reaction.value = null), POSES[r].period + 120)
})

// ------------------------------------------------------------------ placement
const host = ref<HTMLElement | null>(null)
const fig = ref<InstanceType<typeof ButlerFigure> | null>(null)
const reduced = useMediaQuery('(prefers-reduced-motion: reduce)')
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))
const vp = { w: window.innerWidth, h: window.innerHeight }
let size = 80

// a home the user dropped him at, as fractions of the free room on screen
const HOME_KEY = 'carrel.mascot.home'
const EDGE = 6
function loadHome(): Vec | null {
  try {
    const v = JSON.parse(localStorage.getItem(HOME_KEY) ?? 'null')
    return v && typeof v.x === 'number' && typeof v.y === 'number' ? { x: clamp(v.x, 0, 1), y: clamp(v.y, 0, 1) } : null
  } catch {
    return null
  }
}
let homeFrac = loadHome()
function saveHome(v: Vec | null) {
  homeFrac = v
  try {
    if (v) localStorage.setItem(HOME_KEY, JSON.stringify(v))
    else localStorage.removeItem(HOME_KEY)
  } catch {
    // private mode: he stays put until reload
  }
}
const room = () => ({ w: Math.max(1, vp.w - size - 2 * EDGE), h: Math.max(1, vp.h - size - 2 * EDGE) })
function home(): Vec {
  if (homeFrac) {
    const r = room()
    return { x: EDGE + homeFrac.x * r.w, y: EDGE + homeFrac.y * r.h }
  }
  return { x: 14, y: vp.h - size - 10 }
}
/** Sitting on the bar's right end, legs over its edge. */
function perchSpot(b: NonNullable<BarRect>): Vec {
  return {
    x: clamp(b.left + b.width - 16 - size / 2, 6, vp.w - size - 6),
    y: Math.max(6, b.top - size * 0.97),
  }
}

const pos: Vec = home()
let tilt = 0
let tiltTarget = 0
interface Flight {
  from: Vec
  to: Vec
  t0: number
  dur: number
  h: number
  launched: boolean
}
let flight: Flight | null = null
let prevPos: Vec | null = null
let prevVel: Vec = { x: 0, y: 0 }
const CROUCH = 130

function apply() {
  const el = host.value
  if (!el) return
  el.style.setProperty('--mx', `${pos.x.toFixed(1)}px`)
  el.style.setProperty('--my', `${pos.y.toFixed(1)}px`)
  el.style.setProperty('--tilt', `${tilt.toFixed(2)}deg`)
}

function goTo(to: Vec) {
  if (reduced.value || hidden.value || !host.value) {
    flight = null
    flying.value = false
    pos.x = to.x
    pos.y = to.y
    apply()
    return
  }
  const d = Math.hypot(to.x - pos.x, to.y - pos.y)
  if (d < 2 && !flight) return
  const already = flight?.launched
  flight = {
    from: { ...pos },
    to,
    // crouch first, unless already in the air
    t0: performance.now() + (already ? 0 : CROUCH),
    dur: clamp(300 + d * 0.42, 380, 780),
    h: clamp(26 + d * 0.24, 34, 160),
    launched: !!already,
  }
  if (!already) {
    prevPos = null
    prevVel = { x: 0, y: 0 }
    fig.value?.shove({ x: 0, y: 85 })
  }
  flying.value = true
  wake()
}

function land(f: Flight) {
  flight = null
  pos.x = f.to.x
  pos.y = f.to.y
  tiltTarget = 0
  prevPos = null
  flying.value = false
  fig.value?.setGrounded(true)
  fig.value?.shove({ x: 0, y: 120 })
  landing.value = true
  window.setTimeout(() => (landing.value = false), 460)
  wake()
}

const easeInOut = (u: number) => 0.5 - Math.cos(Math.PI * u) / 2

/** Move to (nx, ny) this frame; the change in velocity drives the jelly. */
function follow(nx: number, ny: number, dt: number) {
  if (prevPos) {
    const vel = { x: (nx - prevPos.x) / dt, y: (ny - prevPos.y) / dt }
    const k = 0.32 / (size / 100)
    fig.value?.drive({ x: (-(vel.x - prevVel.x) / dt) * k, y: (-(vel.y - prevVel.y) / dt) * k })
    tiltTarget = clamp(vel.x * 0.02, -14, 14)
    prevVel = vel
  }
  prevPos = { x: nx, y: ny }
  pos.x = nx
  pos.y = ny
}

// ------------------------------------------------------------------ drag
let down: Vec | null = null
let grab: Vec = { x: 0, y: 0 }
let target: Vec = { x: 0, y: 0 }
// dragged off the lesson bar: stay off it until the selection ends
let barDismissed = false

function onDown(e: PointerEvent) {
  if (e.button !== 0) return
  e.preventDefault()
  down = { x: e.clientX, y: e.clientY }
  grab = { x: e.clientX - pos.x, y: e.clientY - pos.y }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}
function onMove(e: PointerEvent) {
  if (!down) return
  if (!dragging.value) {
    if (Math.hypot(e.clientX - down.x, e.clientY - down.y) < 4) return
    startDrag()
  }
  target = {
    x: clamp(e.clientX - grab.x, EDGE, vp.w - size - EDGE),
    y: clamp(e.clientY - grab.y, EDGE, vp.h - size - EDGE),
  }
  wake()
}
function startDrag() {
  dragging.value = true
  flight = null
  flying.value = false
  clearTimeout(homeTimer)
  if (place.value === 'bar') barDismissed = true
  place.value = 'home'
  tip.value = ''
  target = { ...pos }
  prevPos = null
  prevVel = { x: 0, y: 0 }
  fig.value?.setGrounded(false)
  fig.value?.shove({ x: 0, y: -110 })
}
function onUp() {
  if (!down) return
  down = null
  if (dragging.value) drop()
  else poke()
}
function onCancel() {
  if (!down) return
  down = null
  if (dragging.value) drop()
}
function drop() {
  dragging.value = false
  // keep his trailing position instead of snapping to target, so release feels physical
  pos.x = clamp(pos.x, EDGE, vp.w - size - EDGE)
  pos.y = clamp(pos.y, EDGE, vp.h - size - EDGE)
  const impact = clamp(95 + Math.abs(prevVel.y) * 0.06, 95, 145)
  const driftX = clamp(prevVel.x * 0.05, -28, 28)
  tiltTarget = 0
  prevPos = null
  prevVel = { x: 0, y: 0 }
  fig.value?.setGrounded(true)
  fig.value?.shove({ x: driftX, y: impact })
  landing.value = true
  window.setTimeout(() => (landing.value = false), 460)
  const r = room()
  saveHome({ x: clamp((pos.x - EDGE) / r.w, 0, 1), y: clamp((pos.y - EDGE) / r.h, 0, 1) })
  apply()
  wake()
}
/** A click: a little bow, when he is free to give one. */
function poke() {
  fig.value?.shove({ x: 0, y: 82 })
  if (pose.value !== 'tea' && pose.value !== 'look') return
  reaction.value = 'bow'
  clearTimeout(reactTimer)
  reactTimer = window.setTimeout(() => (reaction.value = null), POSES.bow.period + 120)
}
let lastHover = 0
/** A subtle perk-up when the cursor visits him while idle. */
function onHover() {
  if (reduced.value || dragging.value || flying.value) return
  if (pose.value !== 'tea' && pose.value !== 'look') return
  const now = performance.now()
  if (now - lastHover < 1200) return
  lastHover = now
  fig.value?.shove({ x: 0, y: -22 })
}
/** A double click: back to the corner, and forget the dropped home. */
function resetHome() {
  saveHome(null)
  if (place.value === 'home') goTo(home())
}

// ------------------------------------------------------------------ gaze
const GAZE_POSES = new Set<Pose>(['tea', 'perch'])
const pointer: Vec = { x: -1e4, y: -1e4 }
const gaze: Vec = { x: 0, y: 0 }
function gazeStep(dt: number): boolean {
  let want: Vec = { x: 0, y: 0 }
  if (GAZE_POSES.has(pose.value) && pointer.x > -1e4) {
    const k = size / 100
    const cx = pos.x + 50 * k
    const cy = pos.y + 57.5 * k
    want = pupilOffset({ x: cx - 14, y: cy - 14, width: 28, height: 28 }, pointer, 2.2)
  }
  const lerp = reduced.value ? 1 : 1 - Math.exp(-10 * dt)
  const nx = gaze.x + (want.x - gaze.x) * lerp
  const ny = gaze.y + (want.y - gaze.y) * lerp
  const moving = Math.abs(nx - gaze.x) > 0.01 || Math.abs(ny - gaze.y) > 0.01
  gaze.x = nx
  gaze.y = ny
  host.value?.style.setProperty('--gx', gaze.x.toFixed(2))
  host.value?.style.setProperty('--gy', gaze.y.toFixed(2))
  return moving
}

function tiltStep(dt: number): boolean {
  const lerp = reduced.value ? 1 : 1 - Math.exp(-14 * dt)
  const next = tilt + (tiltTarget - tilt) * lerp
  if (Math.abs(tiltTarget - next) < 0.04) {
    tilt = tiltTarget
    return false
  }
  tilt = next
  return true
}

// ------------------------------------------------------------------ loop
let raf = 0
let last = 0
function wake() {
  if (!raf && !hidden.value) raf = requestAnimationFrame(frame)
}
function frame(now: number) {
  raf = 0
  if (hidden.value || document.hidden) {
    last = 0
    return
  }
  const dt = last ? clamp((now - last) / 1000, 0.001, 0.05) : 1 / 60
  last = now
  let more = false
  if (dragging.value) {
    // he trails the pointer a little, so the drag has weight
    more = true
    const k = reduced.value ? 1 : 1 - Math.pow(0.0004, dt)
    follow(pos.x + (target.x - pos.x) * k, pos.y + (target.y - pos.y) * k, dt)
  }
  const f = flight
  if (f) {
    more = true
    if (now >= f.t0) {
      if (!f.launched) {
        f.launched = true
        fig.value?.setGrounded(false)
        fig.value?.shove({ x: Math.sign(f.to.x - f.from.x) * 30, y: -120 })
      }
      const u = Math.min(1, (now - f.t0) / f.dur)
      const nx = f.from.x + (f.to.x - f.from.x) * easeInOut(u)
      const ny = f.from.y + (f.to.y - f.from.y) * u - f.h * 4 * u * (1 - u)
      follow(nx, ny, dt)
      if (u >= 1) {
        land(f)
      }
    }
  }
  if (tiltStep(dt)) more = true
  if (gazeStep(dt)) more = true
  apply()
  if (more) wake()
  else last = 0
}

// ------------------------------------------------------------------ targets
let homeTimer = 0
watch(mascotBar, (b) => {
  clearTimeout(homeTimer)
  if (!b) barDismissed = false
  if (dragging.value || barDismissed) return
  if (b) {
    const to = perchSpot(b)
    // already sitting there: follow the bar as the page scrolls
    if (place.value === 'bar' && !flight && Math.hypot(to.x - pos.x, to.y - pos.y) < 160) {
      pos.x = to.x
      pos.y = to.y
      apply()
      return
    }
    place.value = 'bar'
    goTo(to)
  } else if (place.value === 'bar') {
    // a short wait, so changing the selection does not send him home and back
    homeTimer = window.setTimeout(() => {
      place.value = 'home'
      goTo(home())
    }, 380)
  }
})

watch(hidden, async (h) => {
  if (h) {
    if (raf) cancelAnimationFrame(raf)
    raf = 0
    last = 0
    flight = null
    flying.value = false
    down = null
    dragging.value = false
    return
  }
  await nextTick()
  measure()
  const b = mascotBar.value
  const to = place.value === 'bar' && b ? perchSpot(b) : home()
  pos.x = to.x
  pos.y = to.y
  apply()
  wake()
})

function measure() {
  vp.w = window.innerWidth
  vp.h = window.innerHeight
  size = host.value?.offsetWidth || 80
}
function onResize() {
  measure()
  if (place.value === 'home' && !flight && !dragging.value) {
    const h = home()
    pos.x = h.x
    pos.y = h.y
    apply()
  }
}
function onPointer(e: PointerEvent) {
  pointer.x = e.clientX
  pointer.y = e.clientY
  if (GAZE_POSES.has(pose.value)) wake()
}
function onVisibility() {
  if (!document.hidden) wake()
}

// ------------------------------------------------------------------ idle tips
const TIP_AFTER = 25_000
const TIP_SHOW = 14_000
const TIP_KEYS = [1, 2, 3, 4, 5, 6].map((i) => `mascot.tip${i}`)
const lastActive = ref(Date.now())
const tip = ref('')
let tipAt = 0
let checkTimer = 0
function active() {
  lastActive.value = Date.now()
  if (tip.value) tip.value = ''
}
function tick() {
  const now = Date.now()
  if (hidden.value || quietRoute.value || job.value || mascotBar.value || dragging.value) {
    if (tip.value) tip.value = ''
    return
  }
  if (tip.value) {
    if (now - tipAt > TIP_SHOW) {
      tip.value = ''
      lastActive.value = now
    }
    return
  }
  if (now - lastActive.value > TIP_AFTER) {
    tip.value = t(TIP_KEYS[Math.floor(Math.random() * TIP_KEYS.length)])
    tipAt = now
  }
}

const ACTIVITY = ['mousemove', 'keydown', 'pointerdown', 'scroll'] as const
onMounted(() => {
  for (const ev of ACTIVITY) window.addEventListener(ev, active, { passive: true })
  window.addEventListener('pointermove', onPointer, { passive: true })
  window.addEventListener('resize', onResize, { passive: true })
  document.addEventListener('visibilitychange', onVisibility)
  checkTimer = window.setInterval(tick, 1000)
  measure()
  const h = home()
  pos.x = h.x
  pos.y = h.y
  apply()
})
onBeforeUnmount(() => {
  if (raf) cancelAnimationFrame(raf)
  for (const ev of ACTIVITY) window.removeEventListener(ev, active)
  window.removeEventListener('pointermove', onPointer)
  window.removeEventListener('resize', onResize)
  document.removeEventListener('visibilitychange', onVisibility)
  clearInterval(checkTimer)
  clearTimeout(idleTimer)
  clearTimeout(reactTimer)
  clearTimeout(homeTimer)
})
</script>

<template>
  <div v-if="!hidden" ref="host" class="mascot">
    <div v-if="tip" class="mascot-tip" aria-hidden="true">{{ tip }}</div>
    <div
      class="mascot-visual"
      :class="{ held: dragging }"
      :title="dragging ? undefined : t('mascot.dragHint')"
      @pointerenter="onHover"
      @pointerdown="onDown"
      @pointermove="onMove"
      @pointerup="onUp"
      @pointercancel="onCancel"
      @dblclick="resetHome"
    >
      <ButlerFigure ref="fig" :pose="pose" :landing="landing" />
    </div>
  </div>
</template>

<style scoped>
.mascot {
  position: fixed;
  top: 0;
  left: 0;
  z-index: 900;
  width: 80px;
  height: 80px;
  pointer-events: none;
  transform: translate(var(--mx, -200px), calc(var(--my, -200px) + var(--mascot-safe-y, 0px)));
}
.mascot-visual {
  width: 100%;
  height: 100%;
  transform: rotate(var(--tilt, 0deg));
  transform-origin: 50% 98%;
  cursor: grab;
  touch-action: none;
  user-select: none;
}
.mascot-visual.held { cursor: grabbing; }
/* only the drawn figure takes the pointer, not the empty corners of its box */
.mascot-visual :deep(svg) { pointer-events: none; }
.mascot-visual :deep(svg *) { pointer-events: visiblePainted; }

/* the idle tip */
.mascot-tip {
  position: absolute;
  left: 0;
  bottom: calc(100% + 8px);
  width: 220px;
  padding: 10px 12px;
  border: 1px solid var(--ui-border);
  border-radius: 12px;
  background: var(--ui-bg);
  color: var(--ui-text);
  box-shadow: 0 8px 24px rgb(0 0 0 / 0.14);
  font-size: 12px;
  line-height: 1.45;
  pointer-events: auto;
  animation: tip-in 0.24s cubic-bezier(0.22, 1, 0.36, 1) both;
  transform-origin: 24px 100%;
}
.mascot-tip::after {
  content: '';
  position: absolute;
  left: 22px;
  bottom: -6px;
  width: 10px;
  height: 10px;
  background: inherit;
  border-right: 1px solid var(--ui-border);
  border-bottom: 1px solid var(--ui-border);
  transform: rotate(45deg);
}
@keyframes tip-in {
  from { opacity: 0; transform: translateY(4px) scale(0.95); }
}

@media (hover: none), (pointer: coarse) {
  .mascot { width: 64px; height: 64px; --mascot-safe-y: calc(-1 * env(safe-area-inset-bottom, 0px)); }
}
/* Keep the floating mascot strictly in the wide outer gutter so it never overlaps content. */
@media (max-width: 1240px) {
  .mascot { display: none; }
}
@media (prefers-reduced-motion: reduce) {
  .mascot-tip { animation: none; }
}
</style>
