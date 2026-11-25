<script setup lang="ts">
// The butler: Carrel's mascot. The body is the reference mascot's square
// jelly (lib/mascotJelly.ts): a ring of springs whose outline and feature
// transforms are rewritten each frame, only while it still moves. Every pose
// is hand-keyed CSS (hands, props, face) on top, and the pose table in
// poses.ts pushes the jelly on the keyframes where a hand lands, a cup goes
// down or a paper flies, so squash and stretch fall on the same beat.
//
// One outline goes around the whole figure: the body, ears, tails and legs
// are stroked wide behind every fill, so the pieces read as one shape.
//
// Used by the roaming Mascot and by each running task in the jobs drawer.
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
import {
  createJelly,
  featureTransform,
  jellyPath,
  jellySettled,
  resetJelly,
  shove as shoveJelly,
  stepJelly,
  type Vec,
} from '../../../lib/mascotJelly'
import { POSES, type Pose } from './poses'

// the outer pieces; drawn once filled and twice more, wide and behind
// everything, as one outline around the whole figure
const TAIL_L = 'M25 80C20 88 16 94 11.5 100L17.4 97.6L20.2 100.4L25 97.5Z'
const TAIL_R = 'M75 80C80 88 84 94 88.5 100L82.6 97.6L79.8 100.4L75 97.5Z'
const TROUSER = 'M-3.2 -2H3.2V10H-3.2Z'
const SHOE = 'M-3.6 9.4H2.6C5.6 9.4 6.6 11 6.6 12.4C6.6 13.4 5.8 13.8 4.8 13.8H-3.6C-4.4 13.8 -4.8 13.2 -4.8 12.4V10.6C-4.8 9.8 -4.4 9.4 -3.6 9.4Z'
const EAR_L = 'M22 53.8C16 52.6 12.6 55.8 12.8 59.4C13 63.2 16.4 65.6 22 64.4Z'
const EAR_R = 'M78 53.8C84 52.6 87.4 55.8 87.2 59.4C87 63.2 83.6 65.6 78 64.4Z'
const OUTLINE = ['ol-edge', 'ol-line'] as const

const props = withDefaults(
  defineProps<{
    pose: Pose
    /** ms into the loop to start from (negative), so figures are not in step */
    delay?: number
    /** a landing puff of dust */
    landing?: boolean
  }>(),
  { delay: 0, landing: false },
)

const uid = useId()
const ids = {
  clip: `${uid}-clip`,
  under: `${uid}-under`,
  globe: `${uid}-globe`,
  glove: `${uid}-glove`,
  paper: `${uid}-paper`,
  book: `${uid}-book`,
  spark: `${uid}-spark`,
  drop: `${uid}-drop`,
}
const href = (k: keyof typeof ids) => `#${ids[k]}`

const spec = computed(() => POSES[props.pose])
const style = computed(() => ({
  '--period': `${spec.value.period}ms`,
  '--delay': `${props.delay}ms`,
  '--iter': spec.value.once ? '1' : 'infinite',
}))

// ------------------------------------------------------------------ jelly
const jelly = createJelly()
const REST = jellyPath(jelly)
const clipEl = ref<SVGPathElement | null>(null)
const fillEl = ref<SVGPathElement | null>(null)
// the outline copies (dark edge, then white line), one per pass
const olBody = ref<SVGPathElement[]>([])
const olTails = ref<SVGGElement[]>([])
const olEars = ref<SVGGElement[]>([])
const hairEl = ref<SVGGElement | null>(null)
const coatEl = ref<SVGGElement | null>(null)
const faceEl = ref<SVGGElement | null>(null)
const stacheEl = ref<SVGGElement | null>(null)
const tieEl = ref<SVGGElement | null>(null)
const tailsEl = ref<SVGGElement | null>(null)
const earsEl = ref<SVGGElement | null>(null)
// each feature rides the body at the height it is drawn at
const FEATURES = [
  [hairEl, 44],
  [faceEl, 57.5],
  [earsEl, 59],
  [stacheEl, 68],
  [tieEl, 77],
  [coatEl, 86],
  [tailsEl, 90],
] as const

const reduced = window.matchMedia('(prefers-reduced-motion: reduce)')
let raf = 0
let last = 0
let push: Vec = { x: 0, y: 0 }
let alive = true

function draw() {
  const d = jellyPath(jelly)
  clipEl.value?.setAttribute('d', d)
  fillEl.value?.setAttribute('d', d)
  for (const el of olBody.value) el.setAttribute('d', d)
  for (const [el, y] of FEATURES) {
    const tr = featureTransform(jelly, y)
    el.value?.setAttribute('transform', tr)
    const copies = el === tailsEl ? olTails.value : el === earsEl ? olEars.value : null
    if (copies) for (const c of copies) c.setAttribute('transform', tr)
  }
}
function wake() {
  if (!raf && alive && !reduced.matches) raf = requestAnimationFrame(frame)
}
function frame(t: number) {
  raf = 0
  if (document.hidden) {
    last = 0
    return
  }
  const dt = last ? Math.min(0.05, Math.max(0.001, (t - last) / 1000)) : 1 / 60
  last = t
  const pushed = push.x !== 0 || push.y !== 0
  stepJelly(jelly, dt, push)
  push = { x: 0, y: 0 }
  if (pushed || !jellySettled(jelly)) {
    draw()
    wake()
  } else {
    resetJelly(jelly)
    draw()
    last = 0
  }
}

/** A kick to the body, in view-box units per second (body frame). */
function shove(v: Vec) {
  shoveJelly(jelly, v)
  wake()
}
/** A pseudo-force for the next frame, from the host's own acceleration. */
function drive(f: Vec) {
  push = f
  wake()
}
/** In the air the bottom row is free too. */
function setGrounded(g: boolean) {
  jelly.grounded = g
  wake()
}
defineExpose({ shove, drive, setGrounded })

// ------------------------------------------------------------------ beats
let beatTimer = 0
function planBeats() {
  clearTimeout(beatTimer)
  const s = POSES[props.pose]
  if (reduced.matches || !s.beats.length) return
  const origin = performance.now() + props.delay
  const next = () => {
    const now = performance.now() - origin
    const cycle = Math.floor(now / s.period)
    let at = Infinity
    let v: Vec | null = null
    for (const c of s.once ? [0] : [cycle, cycle + 1]) {
      for (const b of s.beats) {
        const t = (c + b.at) * s.period
        if (t > now + 1 && t < at) {
          at = t
          v = b.v
        }
      }
    }
    if (!v) return
    const kick = v
    beatTimer = window.setTimeout(() => {
      if (!document.hidden) {
        shove(kick)
        squeeze()
      }
      next()
    }, at - now)
  }
  next()
}
watch(() => [props.pose, props.delay], planBeats)

// the gloves squash for a moment on each beat: a grip, a landing
const grip = ref(false)
let gripTimer = 0
function squeeze() {
  grip.value = true
  clearTimeout(gripTimer)
  gripTimer = window.setTimeout(() => (grip.value = false), 110)
}

// ------------------------------------------------------------------ blink
const blink = ref(false)
let blinkTimer = 0
function blinkSoon() {
  blinkTimer = window.setTimeout(() => {
    if (!alive) return
    blink.value = true
    window.setTimeout(() => (blink.value = false), 120)
    // now and then a double blink
    if (Math.random() < 0.22) {
      window.setTimeout(() => (blink.value = true), 260)
      window.setTimeout(() => (blink.value = false), 370)
    }
    blinkSoon()
  }, 2400 + Math.random() * 4400)
}

onMounted(() => {
  draw()
  planBeats()
  blinkSoon()
})
onBeforeUnmount(() => {
  alive = false
  if (raf) cancelAnimationFrame(raf)
  clearTimeout(beatTimer)
  clearTimeout(blinkTimer)
  clearTimeout(gripTimer)
})
</script>

<template>
  <span class="butler" :class="[`pose-${pose}`, { blink, grip }]" :style="style" aria-hidden="true">
    <svg viewBox="0 0 100 100" overflow="visible" focusable="false" aria-hidden="true">
      <defs>
        <clipPath :id="ids.clip"><path ref="clipEl" :d="REST" /></clipPath>
        <!-- the body fill matches what covers it (hair, face, coat), so the
             soft clipped edges leave no light seam against the outline -->
        <linearGradient :id="ids.under" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="100">
          <stop offset="0.44" stop-color="#3b2f2a" />
          <stop offset="0.44" stop-color="#f3d0ad" />
          <stop offset="0.765" stop-color="#f3d0ad" />
          <stop offset="0.765" stop-color="#272b35" />
        </linearGradient>
        <clipPath :id="ids.globe"><circle r="7.3" /></clipPath>
        <g :id="ids.glove">
          <!-- outer stroke pass first, then clean white fills on top so thumb/cuff merge seamlessly -->
          <rect class="glove-edge" x="-3.5" y="3.4" width="7" height="4.4" rx="1.4" />
          <circle class="glove-edge" cx="-4.7" cy="-1.2" r="2.2" />
          <circle class="glove-edge" r="5.7" />
          <rect class="glove-fill" x="-3.5" y="3.4" width="7" height="4.4" rx="1.4" />
          <circle class="glove-fill" cx="-4.7" cy="-1.2" r="2.2" />
          <circle class="glove-fill glove-main" r="5.7" />
        </g>
        <g :id="ids.paper">
          <rect class="sheet" x="-4.5" y="-5.5" width="9" height="11" rx="0.8" />
          <path class="sheet-txt" d="M-2.6 -2.8h5.2M-2.6 -0.5h5.2M-2.6 1.8h3.4" />
        </g>
        <g :id="ids.book">
          <rect class="book-cover" x="-17" y="-7.4" width="34" height="15.4" rx="1.6" />
          <path class="page" d="M0 -5.5C-5 -7.5 -10 -7.5 -15.5 -6V6C-10 4.6 -5 4.6 0 6.6Z" />
          <path class="page" d="M0 -5.5C5 -7.5 10 -7.5 15.5 -6V6C10 4.6 5 4.6 0 6.6Z" />
          <path class="page-txt" d="M-13 -3h10M-13 0h8.5M-13 3h10M3 -3h10M3 0h8M3 3h10" />
        </g>
        <path :id="ids.spark" class="spark" d="M0 -4C0.5 -0.5 0.5 -0.5 4 0C0.5 0.5 0.5 0.5 0 4C-0.5 0.5 -0.5 0.5 -4 0C-0.5 -0.5 -0.5 -0.5 0 -4Z" />
        <path :id="ids.drop" class="drop" d="M0 -3.2C1.7 -0.8 2.3 0.6 2.3 1.6A2.3 2.3 0 0 1 -2.3 1.6C-2.3 0.6 -1.7 -0.8 0 -3.2Z" />
      </defs>

      <ellipse class="ground" cx="50" cy="99.4" rx="24" ry="2.3" />

      <g class="rig">
        <g class="breath">
          <!-- the outline: the silhouette stroked wide behind all the fills -->
          <g v-for="k in OUTLINE" :key="k" :class="k">
            <g ref="olTails">
              <path class="tail-l" :d="TAIL_L" />
              <path class="tail-r" :d="TAIL_R" />
            </g>
            <g v-if="pose === 'perch'" class="legs">
              <g transform="translate(42 95)">
                <g class="leg leg-l"><path :d="TROUSER" /><path transform="scale(-1 1)" :d="SHOE" /></g>
              </g>
              <g transform="translate(58 95)">
                <g class="leg leg-r"><path :d="TROUSER" /><path :d="SHOE" /></g>
              </g>
            </g>
            <g ref="olEars"><path :d="EAR_L" /><path :d="EAR_R" /></g>
            <path ref="olBody" :d="REST" />
          </g>

          <!-- tailcoat tails, behind the body -->
          <g ref="tailsEl">
            <path class="tail tail-l" :d="TAIL_L" />
            <path class="tail tail-r" :d="TAIL_R" />
          </g>

          <!-- legs, only while sitting on the lesson bar -->
          <g v-if="pose === 'perch'" class="legs">
            <g transform="translate(42 95)">
              <g class="leg leg-l">
                <path class="trouser" :d="TROUSER" />
                <path class="shoe" transform="scale(-1 1)" :d="SHOE" />
              </g>
            </g>
            <g transform="translate(58 95)">
              <g class="leg leg-r">
                <path class="trouser" :d="TROUSER" />
                <path class="shoe" :d="SHOE" />
              </g>
            </g>
          </g>

          <g ref="earsEl">
            <path class="ear" :d="EAR_L" />
            <path class="ear" :d="EAR_R" />
          </g>
          <path ref="fillEl" class="body-fill" :d="REST" :fill="`url(#${ids.under})`" />
          <g :clip-path="`url(#${ids.clip})`">
            <g ref="hairEl">
              <g class="hair-in">
                <path class="hair" d="M14 28H86V58H75.8C74.4 57.4 73.6 56 73.6 54.4V50.2C70.6 47.4 66.4 45.3 61 45.1C55.6 44.9 52 46.7 47.4 46.3C44.4 46 42.8 44.3 40.4 44.1C34.4 44.5 29.6 47 26.4 50.2V54.4C26.4 56 25.6 57.4 24.2 58H14Z" />
                <path class="temple" d="M14 50.4H26.4V54.4C26.4 56 25.6 57.4 24.2 58H14ZM86 50.4H73.6V54.4C73.6 56 74.4 57.4 75.8 58H86Z" />
              </g>
            </g>
            <g ref="coatEl">
              <path class="coat" d="M14 75H40.5L50 91L59.5 75H86V106H14Z" />
              <path class="shirt" d="M40.5 75H59.5L50 91Z" />
              <path class="lapel" d="M33.5 75H40.5L50 91L41 84.5Z" />
              <path class="lapel" d="M66.5 75H59.5L50 91L59 84.5Z" />
              <circle class="stud" cx="50" cy="85" r="1.25" />
              <path class="pocket-sq" d="M28.4 84.4C28.2 82.6 29 81.2 30.4 81.4C31 80.6 32.6 80.6 33.2 81.6C34.2 81.8 34.6 83 34.4 84.4Z" />
              <path class="pocket" d="M26.8 84.6H34.8" />
            </g>
          </g>

          <g ref="faceEl">
            <g class="face">
              <ellipse class="cheek" cx="30.5" cy="67" rx="3.2" ry="1.8" />
              <ellipse class="cheek" cx="69.5" cy="67" rx="3.2" ry="1.8" />
              <g class="eyes-blink">
                <g class="eyes-pose">
                  <rect class="eye" x="33" y="52" width="11" height="11" rx="2.6" />
                  <rect class="eye" x="56" y="52" width="11" height="11" rx="2.6" />
                  <g class="gaze">
                    <rect class="pupil" x="36.5" y="55.4" width="4" height="4.2" rx="1.2" />
                    <rect class="pupil" x="59.5" y="55.4" width="4" height="4.2" rx="1.2" />
                  </g>
                </g>
              </g>
              <path class="nose" d="M47.3 59.4C47.3 57.4 48.5 56.6 50 56.6C51.5 56.6 52.7 57.4 52.7 59.4C54.5 60 55.3 61.5 54.7 63.1C54.1 64.6 52.3 65 50 65C47.7 65 45.9 64.6 45.3 63.1C44.7 61.5 45.5 60 47.3 59.4Z" />
              <path class="happy" d="M33.4 58.8Q38.5 53.6 43.6 58.8M56.4 58.8Q61.5 53.6 66.6 58.8" />
              <path class="brow brow-l" d="M32.6 50C34.8 47.2 39.6 46.3 44 48C44.5 48.6 44 49.4 43.3 49.2C39.8 48.3 36.2 48.7 33.8 50.6C33.2 51 32.4 50.6 32.6 50Z" />
              <path class="brow brow-r" d="M67.4 50C65.2 47.2 60.4 46.3 56 48C55.5 48.6 56 49.4 56.7 49.2C60.2 48.3 63.8 48.7 66.2 50.6C66.8 51 67.6 50.6 67.4 50Z" />
              <g class="monocle">
                <path class="chain" d="M69.6 60.4C72.4 65.4 72.6 71 67.4 78.6" />
                <circle class="lens" cx="61.5" cy="57.5" r="8" />
                <path class="glint" d="M56.2 54.6A6.2 6.2 0 0 1 59.4 51.6" />
              </g>
            </g>
          </g>

          <g ref="stacheEl">
            <g class="stache">
              <ellipse class="mouth" cx="50" cy="73" rx="2.3" ry="1.7" />
              <path class="mustache" d="M50 66.2C47.5 64.6 43.5 64.4 40.5 66C38.4 67.2 36.6 68.3 34.4 67.6C33.2 67.2 32.8 66 33.6 65.2C31.6 65.6 31.2 68.4 33.2 69.7C36.4 71.8 41.6 71.2 45.4 69.4C47.4 68.5 48.8 67.9 50 67.9C51.2 67.9 52.6 68.5 54.6 69.4C58.4 71.2 63.6 71.8 66.8 69.7C68.8 68.4 68.4 65.6 66.4 65.2C67.2 66 66.8 67.2 65.6 67.6C63.4 68.3 61.6 67.2 59.5 66C56.5 64.4 52.5 64.6 50 66.2Z" />
            </g>
          </g>

          <g ref="tieEl">
            <g class="tie">
              <path class="tie-wing" d="M50 77L42.4 73.2Q41 77 42.4 80.8Z" />
              <path class="tie-wing" d="M50 77L57.6 73.2Q59 77 57.6 80.8Z" />
              <rect class="tie-knot" x="47.8" y="75" width="4.4" height="4" rx="1" />
            </g>
          </g>


          <!-- hands and props: remounted per pose, so they pop in -->
          <g :key="pose" class="layer">
            <!-- ============================================ tea (idle) -->
            <template v-if="pose === 'tea'">
              <g class="hand a-tea-l">
                <use :href="href('glove')" class="g" />
                <ellipse class="saucer" cx="5.5" cy="-5" rx="10" ry="2.3" />
              </g>
              <g class="hand a-tea-r">
                <g class="steam a-tea-steam">
                  <path class="wisp" d="M-14.6 -8c-1.6 -2.4 1.6 -3.6 0 -6.2c-1.6 -2.4 1.6 -3.6 0 -6" />
                  <path class="wisp w2" d="M-9.4 -8c-1.6 -2.4 1.6 -3.6 0 -6.2c-1.6 -2.4 1.6 -3.6 0 -6" />
                </g>
                <path class="cup-handle" d="M-6.6 -3.6C-2.4 -4 -2.4 2.2 -6.9 1.6" />
                <path class="cup" d="M-17.5 -5.5H-6.5V-0.5C-6.5 3.4 -9 5.5 -12 5.5C-15 5.5 -17.5 3.4 -17.5 -0.5Z" />
                <path class="cup-band" d="M-17.3 -2.4H-6.7" />
                <use :href="href('glove')" class="g" />
              </g>
            </template>

            <!-- ============================================ look (idle) -->
            <template v-else-if="pose === 'look'">
              <g class="hand a-look-l">
                <path class="towel" d="M-5.5 -1.5C-2 -3.6 3 -3.6 6.5 -1.5L7.6 14C3 15.8 -2.6 15.8 -6.6 14Z" />
                <path class="towel-fold" d="M-0.6 -1L-1.4 14.6M3.6 -1.8L4.4 14.4" />
                <use :href="href('glove')" class="g" />
              </g>
              <g class="hand a-look-r"><use :href="href('glove')" class="g" /></g>
              <g class="twinkle a-look-twinkle"><use :href="href('spark')" /></g>
            </template>

            <!-- ============================================ search: the web -->
            <template v-else-if="pose === 'search'">
              <g transform="translate(20 22)">
                <g class="globe a-globe">
                  <circle class="globe-sea" r="8" />
                  <g :clip-path="`url(#${ids.globe})`">
                    <g class="lands">
                      <path class="land" d="M-6 -3c2 -2 5 -1 5 1c0 2 -3 2 -2 4c1 2 -2 3 -3 1c-1 -2 -3 -3 0 -6ZM2 -5.5c2 0 4 1 3 3c-1 1 -3 0 -3 2c0 1 -2 1 -2 -1ZM1 3c2 -1 4 0 4 2c-1 2 -3 2 -4 0Z" />
                      <path class="land" transform="translate(16 0)" d="M-6 -3c2 -2 5 -1 5 1c0 2 -3 2 -2 4c1 2 -2 3 -3 1c-1 -2 -3 -3 0 -6ZM2 -5.5c2 0 4 1 3 3c-1 1 -3 0 -3 2c0 1 -2 1 -2 -1ZM1 3c2 -1 4 0 4 2c-1 2 -3 2 -4 0Z" />
                    </g>
                  </g>
                  <circle class="globe-rim" r="8" />
                </g>
              </g>
              <g transform="translate(36 15)"><g class="bang a-bang"><path d="M0 -10V-4.2" /><circle cy="-1" r="1.3" /></g></g>
              <g class="hand a-search-l">
                <path class="mag-handle" d="M0 0L-6.4 -6.4" />
                <circle class="mag-glass" cx="-10" cy="-10" r="5.4" />
                <path class="mag-shine" d="M-13 -11.4A3.4 3.4 0 0 1 -11.4 -13" />
                <use :href="href('glove')" class="g" />
              </g>
              <g class="hand a-search-r"><use :href="href('glove')" class="g" /></g>
            </template>

            <!-- ============================================ scramble: papers -->
            <template v-else-if="pose === 'scramble'">
              <use :href="href('paper')" transform="translate(45 94.5) rotate(-9)" />
              <use :href="href('paper')" transform="translate(55 94.8) rotate(7)" />
              <use :href="href('paper')" transform="translate(50 93.4) rotate(-2)" />
              <g class="fly a-pap-1"><use :href="href('paper')" /></g>
              <g class="fly a-pap-2"><use :href="href('paper')" /></g>
              <g class="hand a-scr"><use :href="href('glove')" class="g" /></g>
              <g transform="matrix(-1 0 0 1 100 0)">
                <g class="fly a-pap-1 half"><use :href="href('paper')" /></g>
                <g class="fly a-pap-2 half"><use :href="href('paper')" /></g>
                <g class="hand a-scr half"><use :href="href('glove')" class="g" /></g>
              </g>
              <g class="a-sweat"><use :href="href('drop')" /></g>
            </template>

            <!-- ============================================ think: planning -->
            <template v-else-if="pose === 'think'">
              <g class="hand a-think-l"><use :href="href('glove')" class="g" /></g>
              <circle class="tdot a-tdot1" cx="67" cy="40" r="1.4" />
              <circle class="tdot a-tdot2" cx="72.5" cy="33" r="2.1" />
              <g transform="translate(83 18)">
                <g class="a-bubble">
                  <path class="cloud" d="M-9 4.5A4 4 0 0 1 -8.5 -2.5A5 5 0 0 1 -1.5 -7A5.5 5.5 0 0 1 7.5 -4A4.2 4.2 0 0 1 9 4A3.6 3.6 0 0 1 4 7A4.5 4.5 0 0 1 -4 7.2A3.6 3.6 0 0 1 -9 4.5Z" />
                  <g class="a-gear-gate">
                    <g class="gear">
                      <circle class="gear-teeth" r="4.3" />
                      <circle class="gear-body" r="3.3" />
                      <circle class="gear-hole" r="1.2" />
                    </g>
                  </g>
                  <g class="a-bulb">
                    <path class="bulb-rays" d="M0 -8.2v-1.6M-5.4 -6l-1.2 -1.2M5.4 -6l1.2 -1.2M-7 -1.6h-1.6M7 -1.6h1.6" />
                    <circle class="bulb-glass" cy="-1.8" r="3.8" />
                    <rect class="bulb-base" x="-1.8" y="1.8" width="3.6" height="2.6" rx="0.5" />
                  </g>
                </g>
              </g>
              <g class="hand a-think-r">
                <path class="finger a-finger" d="M-1.5 -4.5V-10.5A1.5 1.5 0 0 1 1.5 -10.5V-4.5Z" />
                <use :href="href('glove')" class="g" />
              </g>
            </template>

            <!-- ============================================ write: a lesson -->
            <template v-else-if="pose === 'write'">
              <g class="hand a-write-l">
                <rect class="note" x="-1" y="-19" width="20" height="21" rx="1.2" />
                <path class="ink a-l1" pathLength="1" d="M2 -14.5q1.2 -1.6 2.4 0t2.4 0t2.4 0t2.4 0t2.4 0t2.4 0" />
                <path class="ink a-l2" pathLength="1" d="M2 -10q1.2 -1.6 2.4 0t2.4 0t2.4 0t2.4 0t2.4 0" />
                <path class="ink a-l3" pathLength="1" d="M2 -5.5q1.2 -1.6 2.4 0t2.4 0t2.4 0t2.4 0" />
                <circle class="ink-dot a-dot" cx="13.5" cy="-5.4" r="1" />
                <use :href="href('glove')" class="g" />
              </g>
              <g class="hand a-write-r">
                <g class="scribble">
                  <path class="quill" d="M-3.4 2.4C-2.6 -6.4 2 -13.2 9.8 -17C8.4 -8.6 4.4 -2.2 -3.4 2.4Z" />
                  <path class="quill-shaft" d="M-4.4 5.6L9 -16" />
                  <path class="nib" d="M-4.4 5.6l1.2 -2" />
                  <use :href="href('glove')" class="g" />
                </g>
              </g>
            </template>

            <!-- ============================================ grade: an exam -->
            <template v-else-if="pose === 'grade'">
              <g class="hand a-grade-l">
                <rect class="note" x="-1" y="-19" width="20" height="21" rx="1.2" />
                <path class="print" d="M2 -14.5h9M2 -10h7M2 -5.5h10" />
                <path class="mark a-m1" pathLength="1" d="M13 -15l1.5 1.7l3 -3.7" />
                <path class="mark a-m2" pathLength="1" d="M13 -10.5l1.5 1.7l3 -3.7" />
                <path class="mark a-m3" pathLength="1" d="M13.3 -7.4l3.2 3.2M16.5 -7.4l-3.2 3.2" />
                <use :href="href('glove')" class="g" />
              </g>
              <g class="hand a-grade-r">
                <path class="pen" d="M-4.4 5.6L5.5 -8" />
                <path class="pen-cap" d="M3 -4.9L5.5 -8" />
                <use :href="href('glove')" class="g" />
              </g>
              <g class="twinkle a-grade-twinkle"><use :href="href('spark')" /></g>
            </template>

            <!-- ============================================ sort: course files -->
            <template v-else-if="pose === 'sort'">
              <g class="pile" style="--band: #5b80d8" transform="translate(19 96)">
                <rect x="-6.5" y="-1.6" width="13" height="2.6" rx="0.6" />
                <rect x="-6" y="-4.2" width="12.4" height="2.6" rx="0.6" />
                <rect class="pile-top" x="-6.6" y="-6.8" width="13" height="2.6" rx="0.6" />
              </g>
              <g class="pile" style="--band: #e0a43a" transform="translate(81 96)">
                <rect x="-6.5" y="-1.6" width="13" height="2.6" rx="0.6" />
                <rect x="-6.2" y="-4.2" width="12.4" height="2.6" rx="0.6" />
                <rect class="pile-top" x="-6.4" y="-6.8" width="13" height="2.6" rx="0.6" />
              </g>
              <g class="pile" transform="translate(50 96.4)">
                <rect x="-6.5" y="-1.6" width="13" height="2.6" rx="0.6" />
                <rect x="-6.1" y="-4.2" width="12.4" height="2.6" rx="0.6" />
              </g>
              <g class="fly a-card" style="--band: #e0a43a">
                <g class="a-card-flip">
                  <g class="a-card-front"><use :href="href('paper')" /></g>
                  <g class="a-card-back">
                    <rect class="sheet" x="-4.5" y="-5.5" width="9" height="11" rx="0.8" />
                    <rect class="band" x="-4.5" y="-5.5" width="9" height="3.2" rx="0.8" />
                  </g>
                </g>
              </g>
              <g class="hand a-sort"><use :href="href('glove')" class="g" /></g>
              <g transform="matrix(-1 0 0 1 100 0)">
                <g class="fly a-card half" style="--band: #5b80d8">
                  <g class="a-card-flip half">
                    <g class="a-card-front half"><use :href="href('paper')" /></g>
                    <g class="a-card-back half">
                      <rect class="sheet" x="-4.5" y="-5.5" width="9" height="11" rx="0.8" />
                      <rect class="band" x="-4.5" y="-5.5" width="9" height="3.2" rx="0.8" />
                    </g>
                  </g>
                </g>
                <g class="hand a-sort half"><use :href="href('glove')" class="g" /></g>
              </g>
            </template>

            <!-- ============================================ translate / read: a book -->
            <template v-else-if="pose === 'translate' || pose === 'read'">
              <g transform="translate(50 86)">
                <g class="a-book">
                  <use :href="href('book')" />
                  <g class="flip-page" :class="pose === 'read' ? 'a-flip-read' : 'a-flip-tr'">
                    <path class="page" d="M0 -5.5C5 -7.5 10 -7.5 15.5 -6V6C10 4.6 5 4.6 0 6.6Z" />
                    <path class="page-txt" d="M3 -3h10M3 0h8M3 3h10" />
                  </g>
                  <g transform="translate(-16.5 4)"><use :href="href('glove')" class="g" /></g>
                  <g :class="pose === 'read' ? 'a-bk-read' : 'a-bk-tr'"><use :href="href('glove')" class="g" /></g>
                </g>
              </g>
              <g v-if="pose === 'translate'" transform="translate(77 21) scale(1.2)">
                <g class="a-speech">
                  <path class="speech" d="M-10 -6.5H10A3.5 3.5 0 0 1 13.5 -3V3A3.5 3.5 0 0 1 10 6.5H-3L-8.5 11L-6.5 6.5H-10A3.5 3.5 0 0 1 -13.5 3V-3A3.5 3.5 0 0 1 -10 -6.5Z" />
                  <text class="lang a-en" y="2.7" text-anchor="middle">EN</text>
                  <text class="lang a-fr" y="2.7" text-anchor="middle">FR</text>
                </g>
              </g>
              <g v-else class="twinkle a-read-twinkle"><use :href="href('spark')" /></g>
            </template>

            <!-- ============================================ serve: an answer -->
            <template v-else-if="pose === 'serve'">
              <g class="hand a-serve-r">
                <use :href="href('glove')" class="g" />
                <ellipse class="tray" cy="-5.2" rx="13" ry="2.4" />
                <path class="tray-rim" d="M-12.4 -5A12.4 1.8 0 0 0 12.4 -5" />
              </g>
              <g transform="translate(82 59)">
                <g class="a-glow">
                  <circle class="glow" r="7" />
                  <use :href="href('spark')" class="star" transform="scale(1.45)" />
                </g>
              </g>
              <g class="sparkle a-spk1"><use :href="href('spark')" /></g>
              <g class="a-lid">
                <path class="dome" d="M-10.5 0A10.5 9.6 0 0 1 10.5 0Z" />
                <path class="dome-shine" d="M-6.4 -3.4A7.4 6.6 0 0 1 -2.4 -7.4" />
                <circle class="dome-knob" cy="-10.6" r="1.7" />
              </g>
              <g class="hand a-serve-l"><use :href="href('glove')" class="g" /></g>
            </template>

            <!-- ============================================ wait: queued -->
            <template v-else-if="pose === 'wait'">
              <g class="hand a-wait-l"><use :href="href('glove')" class="g" /></g>
              <g class="hand a-wait-r">
                <path class="watch-chain" d="M-2 -3C-6 -1 -9 3 -10 8" />
                <g transform="translate(0 -8.5)">
                  <circle class="watch-case" r="5.4" />
                  <circle class="watch-face" r="4.1" />
                  <circle class="watch-crown" cy="-6.4" r="1.1" />
                </g>
                <use :href="href('glove')" class="g" />
              </g>
            </template>

            <!-- ============================================ perch: on the lesson bar -->
            <template v-else-if="pose === 'perch'">
              <g class="hand a-perch-l"><use :href="href('glove')" class="g" /></g>
              <g class="hand a-perch-r"><use :href="href('glove')" class="g" /></g>
            </template>

            <!-- ============================================ bow: a task finished -->
            <template v-else-if="pose === 'bow'">
              <g class="hand a-bow-l"><use :href="href('glove')" class="g" /></g>
              <g class="hand a-bow-r"><use :href="href('glove')" class="g" /></g>
            </template>

            <!-- ============================================ oops: a task failed -->
            <template v-else-if="pose === 'oops'">
              <g class="hand a-oops"><use :href="href('glove')" class="g" /></g>
              <g transform="matrix(-1 0 0 1 100 0)"><g class="hand a-oops"><use :href="href('glove')" class="g" /></g></g>
              <g class="a-sweat once"><use :href="href('drop')" /></g>
            </template>

            <!-- ============================================ fly: hopping -->
            <template v-else-if="pose === 'fly'">
              <g class="hand a-fly"><use :href="href('glove')" class="g" /></g>
              <g transform="matrix(-1 0 0 1 100 0)"><g class="hand a-fly half"><use :href="href('glove')" class="g" /></g></g>
            </template>
          </g>
        </g>
      </g>

      <g v-if="landing" class="dust">
        <circle cx="30" cy="97" r="3.4" />
        <circle cx="70" cy="97" r="3.4" />
        <circle cx="22" cy="98" r="2.4" />
        <circle cx="78" cy="98" r="2.4" />
      </g>
    </svg>
  </span>
</template>

<style scoped>
/* The butler keeps his own colours in both themes; one white outline and a
   faint dark edge around it carry him on light and dark pages alike. */
.butler {
  --coat: #272b35;
  --lapel: #434b5c;
  --skin: #f3d0ad;
  --hair: #3b2f2a;
  --ink: #1d1f26;
  --line: #f8f7f3;
  --tie: #9a2637;
  --gold: #d9a93c;
  --gold-d: #9a7218;
  --silver: #d8dde5;
  --silver-d: #8f98a7;
  --paper: #fffdf7;
  --paper-l: #c3c9d3;
  --ease: cubic-bezier(0.32, 0.04, 0.24, 1);
  display: block;
  width: 100%;
  height: 100%;
}
svg {
  display: block;
  width: 100%;
  height: 100%;
  overflow: visible;
}

/* ---------------------------------------------------------------- the man */
.ground {
  fill: rgb(10 12 16 / 0.16);
  transform-origin: 50px 99.4px;
  transition: opacity 0.2s ease-out, transform 0.2s ease-out;
  animation: b-ground-breathe 3.8s ease-in-out infinite;
}
@keyframes b-ground-breathe {
  0%, 100% { transform: scaleX(1); }
  50% { transform: scaleX(0.96); }
}
.pose-fly .ground { opacity: 0; transform: scale(0.7); animation: none; }

/* half of each stroke shows outside the fills: a clean 2.6 light line, a 0.8 edge */
.ol-line path { fill: none; stroke: var(--line); stroke-width: 5.2; stroke-linejoin: round; stroke-linecap: round; }
.ol-edge path { fill: none; stroke: rgb(20 22 28 / 0.28); stroke-width: 6.8; stroke-linejoin: round; stroke-linecap: round; }
.hair { fill: var(--hair); }
.temple { fill: #857c75; }
.ear { fill: var(--skin); }
.nose { fill: #ebb38c; }
.coat { fill: var(--coat); }
.shirt { fill: #fbfaf6; }
.lapel { fill: var(--lapel); }
.stud { fill: var(--ink); }
.pocket-sq { fill: var(--tie); }
.pocket { stroke: #4a5160; stroke-width: 1; }
.tail { fill: var(--coat); }
.cheek { fill: #e88f86; opacity: 0.42; }
.eye { fill: var(--ink); }
.pupil {
  fill: #fff;
  transform: translate(calc(var(--gx, 0) * 1px), calc(var(--gy, 0) * 1px));
}
.happy { fill: none; stroke: var(--ink); stroke-width: 2.4; stroke-linecap: round; opacity: 0; }
.brow { fill: var(--hair); transform-box: fill-box; transform-origin: center; transition: transform 0.3s var(--ease); }
.lens { fill: #fff; fill-opacity: 0.14; stroke: var(--gold); stroke-width: 1.8; }
.glint { fill: none; stroke: #fff; stroke-width: 1.3; stroke-linecap: round; opacity: 0.85; }
.chain { fill: none; stroke: var(--gold); stroke-width: 1.1; stroke-linecap: round; }
.mustache { fill: var(--hair); }
.mouth { fill: #6e2a2f; opacity: 0; transform-box: fill-box; transform-origin: center; transition: opacity 0.2s; }
.tie-wing { fill: var(--tie); stroke: #6e1a28; stroke-width: 0.7; stroke-linejoin: round; }
.tie-knot { fill: #b3344a; stroke: #6e1a28; stroke-width: 0.7; }

.eyes-blink { transform-origin: 50px 57.5px; transition: transform 80ms cubic-bezier(0.22, 1, 0.36, 1); }
.blink .eyes-blink { transform: scaleY(0.08); }
.eyes-pose { transform-origin: 50px 57.5px; transition: opacity 0.14s ease-out; }
.happy { transition: opacity 0.14s ease-out; }
.stache { transform-origin: 50px 68px; }
.tie { transform-origin: 50px 77px; }
.rig, .breath { transform-origin: 50px 98px; }
.tail-l { transform-origin: 25px 81px; }
.tail-r { transform-origin: 75px 81px; }

.breath { animation: b-breathe 3.8s ease-in-out infinite; }
@keyframes b-breathe {
  0%, 100% { transform: scale(1, 1); }
  50% { transform: scale(0.993, 1.018); }
}

/* gloves and props */
.glove-edge { fill: none; stroke: #2b2f38; stroke-width: 2.3; stroke-linejoin: round; }
.glove-fill { fill: #fff; }
.g {
  animation: b-pop 0.28s cubic-bezier(0.16, 1, 0.3, 1) both;
  transition: scale 0.22s cubic-bezier(0.16, 1, 0.3, 1);
}
.grip .g { scale: 1.12 0.88; transition-duration: 70ms; transition-timing-function: ease-out; }
@keyframes b-pop {
  0% { transform: scale(0.35); opacity: 0; }
  72% { transform: scale(1.04); opacity: 1; }
  100% { transform: scale(1); opacity: 1; }
}
.layer { animation: b-fade 0.2s cubic-bezier(0.16, 1, 0.3, 1) both; }
@keyframes b-fade { from { opacity: 0; } }
.sheet, .note { fill: var(--paper); stroke: var(--paper-l); stroke-width: 0.9; }
.sheet-txt, .print { fill: none; stroke: #b4bac5; stroke-width: 0.9; stroke-linecap: round; }
.spark { stroke-width: 0.6; stroke-linejoin: round; }
.twinkle, .sparkle { fill: #fff6cc; stroke: var(--gold); }
.drop { fill: #9ad6f5; stroke: #fff; stroke-width: 0.7; }
.hand, .fly, .twinkle, .sparkle, .a-sweat, .a-lid { transform: translate(-100px, -100px); }

/* the common shorthand: one loop per --period, offset by --delay */
.hand, .fly, .twinkle, .sparkle, .a-sweat, .a-lid, .a-glow, .a-bubble, .a-bang, .tdot,
.a-tea-steam, .a-gear-gate, .a-bulb, .a-finger, .ink, .ink-dot, .mark, .a-card-flip,
.a-card-front, .a-card-back, .flip-page, .a-book, .a-speech, .lang, .a-bk-tr, .a-bk-read,
.a-globe {
  animation-duration: var(--period);
  animation-timing-function: var(--ease);
  animation-delay: var(--delay);
  animation-iteration-count: var(--iter);
  animation-fill-mode: both;
}
/* the mirrored half of a two-handed loop runs half a loop later */
.butler .half { animation-delay: calc(var(--delay) - var(--period) / 2); }

/* face parts animate on the same clock */
.butler .rig, .butler .gaze, .butler .eyes-pose, .butler .happy, .butler .brow,
.butler .stache, .butler .tie, .butler .mouth, .butler .face, .butler .hair-in {
  animation-duration: var(--period);
  animation-timing-function: var(--ease);
  animation-delay: var(--delay);
  animation-iteration-count: var(--iter);
  animation-fill-mode: both;
}

/* ==================================================================== tea */
.a-tea-l { animation-name: b-tea-l; }
@keyframes b-tea-l {
  0%, 36% { transform: translate(38px, 95px); }
  42%, 64% { transform: translate(38px, 93.6px); }
  68% { transform: translate(38px, 96.4px); }
  73%, 100% { transform: translate(38px, 95px); }
}
.a-tea-r { animation-name: b-tea-r; }
@keyframes b-tea-r {
  0%, 33% { transform: translate(55px, 84px) rotate(0deg); }
  36% { transform: translate(55.5px, 86.2px) rotate(-5deg); animation-timing-function: cubic-bezier(0.3, 0, 0.25, 1); }
  44% { transform: translate(62px, 69.4px) rotate(15deg); }
  47% { transform: translate(62px, 70.6px) rotate(12deg); }
  55% { transform: translate(61.6px, 70px) rotate(22deg); }
  60% { transform: translate(62px, 70.6px) rotate(12deg); animation-timing-function: cubic-bezier(0.55, 0, 0.4, 1); }
  68% { transform: translate(55px, 84.8px) rotate(-3deg); }
  71% { transform: translate(55px, 83.5px) rotate(1.5deg); }
  74%, 100% { transform: translate(55px, 84px) rotate(0deg); }
}
.a-tea-steam { animation-name: b-tea-steam; }
@keyframes b-tea-steam {
  0%, 31% { opacity: 1; }
  34%, 72% { opacity: 0; }
  78%, 100% { opacity: 1; }
}
.wisp { fill: none; stroke: #c9ced8; stroke-width: 1.2; stroke-linecap: round; animation: b-wisp 2.6s linear infinite; }
.wisp.w2 { animation-delay: -1.3s; }
@keyframes b-wisp {
  0% { opacity: 0; transform: translateY(1.5px); }
  30% { opacity: 0.85; }
  100% { opacity: 0; transform: translateY(-5px); }
}
.cup { fill: #fff; stroke: #aab2bf; stroke-width: 1.1; }
.cup-band { stroke: var(--tie); stroke-width: 1.4; }
.cup-handle { fill: none; stroke: #aab2bf; stroke-width: 1.5; }
.saucer { fill: #fff; stroke: #aab2bf; stroke-width: 1; }
.pose-tea .eyes-pose { animation-name: b-tea-eyes; }
@keyframes b-tea-eyes {
  0%, 44% { opacity: 1; }
  45.5%, 59.5% { opacity: 0; }
  61%, 100% { opacity: 1; }
}
.pose-tea .happy { animation-name: b-tea-happy; }
@keyframes b-tea-happy {
  0%, 44% { opacity: 0; }
  45.5%, 59.5% { opacity: 1; }
  61%, 100% { opacity: 0; }
}
.pose-tea .brow { animation-name: b-tea-brow; }
@keyframes b-tea-brow {
  0%, 60% { transform: translateY(0); }
  64%, 76% { transform: translateY(-1.8px); }
  82%, 100% { transform: translateY(0); }
}
.pose-tea .stache { animation-name: b-tea-stache; }
@keyframes b-tea-stache {
  0%, 64% { transform: scale(1, 1); }
  67% { transform: scale(1.1, 0.9); }
  70% { transform: scale(0.96, 1.05); }
  73%, 100% { transform: scale(1, 1); }
}
.pose-tea .rig { animation-name: b-tea-rig; }
@keyframes b-tea-rig {
  0%, 38% { transform: rotate(0deg); }
  46% { transform: rotate(-2.5deg); }
  58% { transform: rotate(-3deg); }
  66%, 100% { transform: rotate(0deg); }
}

/* =================================================================== look */
.towel { fill: #fbfaf6; stroke: #c2c8d2; stroke-width: 0.9; stroke-linejoin: round; }
.towel-fold { fill: none; stroke: #dde1e8; stroke-width: 0.8; }
.a-look-l { animation-name: b-look-l; }
@keyframes b-look-l {
  0%, 100% { transform: translate(20px, 83px); }
  50% { transform: translate(20px, 84.2px); }
}
.a-look-r { animation-name: b-look-r; }
@keyframes b-look-r {
  0%, 57% { transform: translate(80px, 86px) rotate(0deg) scale(0); }
  61% { transform: translate(79px, 83px) rotate(0deg) scale(1.12); }
  67% { transform: translate(61px, 78px) rotate(-12deg) scale(1); }
  70% { transform: translate(61px, 76.8px) rotate(9deg) scale(1); }
  73% { transform: translate(61px, 78.4px) rotate(-8deg) scale(1); }
  76% { transform: translate(61px, 77.4px) rotate(4deg) scale(1); }
  80% { transform: translate(61.4px, 78px) rotate(0deg) scale(1); }
  87% { transform: translate(80px, 86px) rotate(0deg) scale(1); }
  91%, 100% { transform: translate(80px, 86px) rotate(0deg) scale(0); }
}
.pose-look .tie { animation-name: b-look-tie; }
@keyframes b-look-tie {
  0%, 67% { transform: rotate(0deg); }
  70% { transform: rotate(8deg); }
  73% { transform: rotate(-7deg); }
  76% { transform: rotate(4deg); }
  80%, 100% { transform: rotate(0deg); }
}
.pose-look .gaze { animation-name: b-look-gaze; animation-timing-function: cubic-bezier(0.2, 0.7, 0.2, 1); }
@keyframes b-look-gaze {
  0%, 8% { transform: translate(0, 0); }
  11%, 28% { transform: translate(-2.4px, 0.3px); }
  31%, 50% { transform: translate(2.4px, -0.3px); }
  53%, 64% { transform: translate(0.4px, -2px); }
  67%, 80% { transform: translate(0.8px, 2.2px); }
  84%, 100% { transform: translate(0, 0); }
}
.pose-look .rig { animation-name: b-look-rig; }
@keyframes b-look-rig {
  0%, 8% { transform: translateY(0) rotate(0deg); }
  11%, 28% { transform: translateY(0) rotate(-1.8deg); }
  31%, 50% { transform: translateY(0) rotate(1.8deg); }
  53%, 64% { transform: translateY(-0.6px) rotate(0deg); }
  67%, 80% { transform: translateY(0.4px) rotate(0.8deg); }
  84%, 100% { transform: translateY(0) rotate(0deg); }
}
.pose-look .brow-r { animation-name: b-look-brow; }
@keyframes b-look-brow {
  0%, 32% { transform: translateY(0) rotate(0deg); }
  36%, 47% { transform: translateY(-2.2px) rotate(-9deg); }
  51%, 100% { transform: translateY(0) rotate(0deg); }
}
.a-look-twinkle { animation-name: b-look-twinkle; }
@keyframes b-look-twinkle {
  0%, 37% { transform: translate(66px, 50px) rotate(0deg) scale(0); }
  40% { transform: translate(66px, 50px) rotate(45deg) scale(1.15); }
  44%, 100% { transform: translate(66px, 50px) rotate(90deg) scale(0); }
}

/* ================================================================= search */
.globe-sea { fill: #dff1ea; }
.globe-rim { fill: none; stroke: #2d6b5a; stroke-width: 1.2; }
.land { fill: #7fbf9f; }
.lands { animation: b-lands 5.2s linear infinite; }
@keyframes b-lands {
  from { transform: translateX(-16px); }
  to { transform: translateX(0); }
}
.a-globe { animation-name: b-globe; animation-duration: calc(var(--period) / 2); }
@keyframes b-globe {
  0%, 100% { transform: translateY(0); }
  50% { transform: translateY(-1.4px); }
}
.bang { fill: var(--ink); stroke: var(--ink); stroke-width: 2.4; stroke-linecap: round; }
.bang circle { stroke: none; }
.a-bang { animation-name: b-bang; }
@keyframes b-bang {
  0%, 68% { transform: scale(0); opacity: 1; }
  71% { transform: scale(1.3); opacity: 1; }
  74%, 84% { transform: scale(1); opacity: 1; }
  88%, 100% { transform: scale(0.6); opacity: 0; }
}
.mag-handle { stroke: #5b3a29; stroke-width: 3.6; stroke-linecap: round; }
.mag-glass { fill: #e9f5ff; fill-opacity: 0.55; stroke: var(--gold); stroke-width: 1.7; }
.mag-shine { fill: none; stroke: #fff; stroke-width: 1.1; stroke-linecap: round; }
.a-search-l { animation-name: b-search-l; }
@keyframes b-search-l {
  0% { transform: translate(26.5px, 29.5px) rotate(0deg); }
  14% { transform: translate(33.5px, 28.5px) rotate(5deg); }
  28% { transform: translate(35px, 34.5px) rotate(-3deg); }
  42% { transform: translate(28px, 36px) rotate(2deg); }
  56% { transform: translate(26.5px, 29.5px) rotate(0deg); }
  64% { transform: translate(31px, 31px) rotate(0deg); }
  69% { transform: translate(31px, 31.6px) rotate(0deg); animation-timing-function: cubic-bezier(0.2, 0.8, 0.3, 1); }
  72% { transform: translate(29px, 26.5px) rotate(-10deg); }
  80%, 92% { transform: translate(31px, 31px) rotate(0deg); }
  100% { transform: translate(26.5px, 29.5px) rotate(0deg); }
}
.a-search-r { animation-name: b-search-r; }
@keyframes b-search-r {
  0%, 66% { transform: translate(82px, 86px) rotate(0deg); }
  71% { transform: translate(86px, 76px) rotate(-22deg); }
  76% { transform: translate(85px, 78px) rotate(-12deg); }
  84%, 100% { transform: translate(82px, 86px) rotate(0deg); }
}
.pose-search .gaze { animation-name: b-search-gaze; }
@keyframes b-search-gaze {
  0% { transform: translate(-2px, -2.2px); }
  14% { transform: translate(-1.2px, -2.4px); }
  28% { transform: translate(-0.9px, -1.6px); }
  42% { transform: translate(-1.9px, -1.3px); }
  56% { transform: translate(-2px, -2.2px); }
  64%, 84% { transform: translate(-1.5px, -1.9px); }
  100% { transform: translate(-2px, -2.2px); }
}
.pose-search .eyes-pose { animation-name: b-wide; }
@keyframes b-wide {
  0%, 68% { transform: scale(1); }
  71% { transform: scale(1.2); }
  76%, 82% { transform: scale(1.12); }
  88%, 100% { transform: scale(1); }
}
.pose-search .brow-l { animation-name: b-search-bl; }
@keyframes b-search-bl {
  0%, 67% { transform: translateY(0.8px) rotate(8deg); }
  70%, 82% { transform: translateY(-2.6px) rotate(0deg); }
  88%, 100% { transform: translateY(0.8px) rotate(8deg); }
}
.pose-search .brow-r { animation-name: b-search-br; }
@keyframes b-search-br {
  0%, 67% { transform: translateY(0.8px) rotate(-8deg); }
  70%, 82% { transform: translateY(-2.6px) rotate(0deg); }
  88%, 100% { transform: translateY(0.8px) rotate(-8deg); }
}
.pose-search .rig { animation-name: b-search-rig; }
@keyframes b-search-rig {
  0%, 66% { transform: translateY(0) rotate(-2deg); }
  70%, 82% { transform: translateY(-1px) rotate(0deg); }
  90%, 100% { transform: translateY(0) rotate(-2deg); }
}
.pose-search .mouth { animation-name: b-search-mouth; }
@keyframes b-search-mouth {
  0%, 69% { opacity: 0; transform: scale(0.6); }
  72%, 82% { opacity: 1; transform: scale(0.8); }
  86%, 100% { opacity: 0; transform: scale(0.6); }
}

/* =============================================================== scramble */
.a-scr { animation-name: b-scr; }
@keyframes b-scr {
  0% { transform: translate(30px, 90px) rotate(0deg); }
  12% { transform: translate(26px, 72px) rotate(-28deg); }
  24% { transform: translate(31px, 91px) rotate(0deg); }
  36% { transform: translate(44px, 94px) rotate(12deg); }
  48%, 100% { transform: translate(30px, 90px) rotate(0deg); }
}
.a-pap-1 { animation-name: b-pap-1; }
@keyframes b-pap-1 {
  0%, 10% { transform: translate(27px, 74px) rotate(0deg) scale(0); opacity: 0; }
  12% { transform: translate(27px, 72px) rotate(-10deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.15, 0.6, 0.4, 1); }
  30% { transform: translate(11px, 26px) rotate(-170deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.5, 0, 0.7, 0.7); }
  58% { transform: translate(2px, 60px) rotate(-320deg) scale(0.9); opacity: 1; }
  66%, 100% { transform: translate(0, 72px) rotate(-360deg) scale(0.8); opacity: 0; }
}
.a-pap-2 { animation-name: b-pap-2; }
@keyframes b-pap-2 {
  0%, 14% { transform: translate(29px, 74px) rotate(0deg) scale(0); opacity: 0; }
  16% { transform: translate(29px, 72px) rotate(8deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.15, 0.6, 0.4, 1); }
  32% { transform: translate(22px, 14px) rotate(140deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.5, 0, 0.7, 0.7); }
  62% { transform: translate(15px, 50px) rotate(250deg) scale(0.9); opacity: 1; }
  70%, 100% { transform: translate(13px, 62px) rotate(290deg) scale(0.8); opacity: 0; }
}
.a-sweat { animation-name: b-sweat; }
@keyframes b-sweat {
  0% { transform: translate(72px, 44px) scale(0); opacity: 1; }
  12% { transform: translate(72px, 44.5px) scale(1); opacity: 1; }
  60% { transform: translate(73px, 52px) scale(1); opacity: 1; }
  72%, 100% { transform: translate(73.4px, 55px) scale(0.8); opacity: 0; }
}
.pose-scramble .gaze { animation-name: b-scr-gaze; animation-timing-function: cubic-bezier(0.2, 0.7, 0.2, 1); }
@keyframes b-scr-gaze {
  0%, 8% { transform: translate(-1.8px, 1.2px); }
  12%, 22% { transform: translate(-1.6px, -2px); }
  28%, 44% { transform: translate(-0.6px, 2.2px); }
  50%, 58% { transform: translate(1.8px, 1.2px); }
  62%, 72% { transform: translate(1.6px, -2px); }
  78%, 94% { transform: translate(0.6px, 2.2px); }
  100% { transform: translate(-1.8px, 1.2px); }
}
.pose-scramble .brow-l { transform: translateY(0.8px) rotate(11deg); }
.pose-scramble .brow-r { transform: translateY(0.8px) rotate(-11deg); }
.pose-scramble .mouth { opacity: 1; transform: scale(0.8, 0.55); }
.pose-scramble .stache { animation-name: b-stache-bob; animation-duration: calc(var(--period) / 2); }
@keyframes b-stache-bob {
  0%, 100% { transform: scale(1, 1); }
  25% { transform: scale(1.06, 0.92); }
}

/* ================================================================== think */
.a-think-l { animation-name: b-think-l; }
@keyframes b-think-l {
  0%, 64% { transform: translate(46px, 89px); }
  70%, 86% { transform: translate(38px, 85px); }
  94%, 100% { transform: translate(46px, 89px); }
}
.a-think-r { animation-name: b-think-r; }
@keyframes b-think-r {
  0% { transform: translate(58px, 74.5px) rotate(-10deg); }
  8% { transform: translate(55.5px, 74px) rotate(-16deg); }
  16% { transform: translate(58px, 74.8px) rotate(-10deg); }
  24% { transform: translate(55.5px, 74px) rotate(-16deg); }
  32%, 64% { transform: translate(58px, 74.5px) rotate(-10deg); }
  68% { transform: translate(73px, 47px) rotate(12deg); }
  71% { transform: translate(71px, 50.5px) rotate(6deg); }
  74% { transform: translate(71px, 50px) rotate(8deg); }
  78% { transform: translate(71px, 50px) rotate(-3deg); }
  82%, 86% { transform: translate(71px, 50px) rotate(8deg); }
  94%, 100% { transform: translate(58px, 74.5px) rotate(-10deg); }
}
.finger { fill: #fff; stroke: #2b2f38; stroke-width: 1.2; }
.a-finger { animation-name: b-finger; }
@keyframes b-finger {
  0%, 66% { opacity: 0; }
  68%, 88% { opacity: 1; }
  90%, 100% { opacity: 0; }
}
.tdot { fill: #fff; stroke: #c3c9d3; stroke-width: 0.9; transform-box: fill-box; transform-origin: center; }
.a-tdot1 { animation-name: b-tdot1; }
@keyframes b-tdot1 {
  0%, 5% { transform: scale(0); opacity: 1; }
  9% { transform: scale(1.25); }
  12%, 90% { transform: scale(1); opacity: 1; }
  95%, 100% { transform: scale(0); opacity: 0; }
}
.a-tdot2 { animation-name: b-tdot2; }
@keyframes b-tdot2 {
  0%, 10% { transform: scale(0); opacity: 1; }
  14% { transform: scale(1.25); }
  17%, 90% { transform: scale(1); opacity: 1; }
  95%, 100% { transform: scale(0); opacity: 0; }
}
.cloud { fill: #fff; stroke: #c3c9d3; stroke-width: 1.1; stroke-linejoin: round; }
.a-bubble { animation-name: b-bubble; }
@keyframes b-bubble {
  0%, 16% { transform: scale(0); opacity: 1; }
  21% { transform: scale(1.12); }
  25%, 90% { transform: scale(1); opacity: 1; }
  96%, 100% { transform: scale(0.3); opacity: 0; }
}
.gear-teeth { fill: none; stroke: #7a8190; stroke-width: 2.2; stroke-dasharray: 1.7 1.75; }
.gear-body { fill: #7a8190; }
.gear-hole { fill: #fff; }
.gear { animation: b-spin 2.4s linear infinite; }
@keyframes b-spin { to { transform: rotate(360deg); } }
.a-gear-gate { animation-name: b-gear-gate; }
@keyframes b-gear-gate {
  0%, 66% { opacity: 1; transform: scale(1); }
  69%, 100% { opacity: 0; transform: scale(0.4); }
}
.bulb-rays { fill: none; stroke: #e0a81e; stroke-width: 1.1; stroke-linecap: round; }
.bulb-glass { fill: #ffd85e; stroke: #b78a1c; stroke-width: 0.8; }
.bulb-base { fill: var(--silver-d); }
.a-bulb { animation-name: b-bulb; }
@keyframes b-bulb {
  0%, 67% { transform: scale(0); opacity: 0; }
  71% { transform: scale(1.3); opacity: 1; }
  75%, 88% { transform: scale(1); opacity: 1; }
  92%, 100% { transform: scale(0.6); opacity: 0; }
}
.pose-think .gaze { animation-name: b-think-gaze; }
@keyframes b-think-gaze {
  0% { transform: translate(1.6px, -2.2px); }
  20% { transform: translate(0.6px, -2.5px); }
  40% { transform: translate(2.2px, -1.6px); }
  60% { transform: translate(1.2px, -2.3px); }
  66% { transform: translate(1.4px, -2.2px); }
  69%, 86% { transform: translate(0.2px, 0); }
  92%, 100% { transform: translate(1.6px, -2.2px); }
}
.pose-think .brow-l { animation-name: b-think-bl; }
@keyframes b-think-bl {
  0%, 64% { transform: translateY(0.6px) rotate(5deg); }
  69%, 86% { transform: translateY(-2.4px) rotate(0deg); }
  92%, 100% { transform: translateY(0.6px) rotate(5deg); }
}
.pose-think .brow-r { animation-name: b-think-br; }
@keyframes b-think-br {
  0%, 64% { transform: translateY(-1.4px) rotate(-7deg); }
  69%, 86% { transform: translateY(-2.4px) rotate(0deg); }
  92%, 100% { transform: translateY(-1.4px) rotate(-7deg); }
}
.pose-think .eyes-pose { animation-name: b-think-wide; }
@keyframes b-think-wide {
  0%, 67% { transform: scale(1); }
  70% { transform: scale(1.18); }
  76%, 84% { transform: scale(1.1); }
  90%, 100% { transform: scale(1); }
}
.pose-think .mouth { animation-name: b-think-mouth; }
@keyframes b-think-mouth {
  0%, 68% { opacity: 0; transform: scale(0.6); }
  71%, 82% { opacity: 1; transform: scale(0.75, 0.85); }
  86%, 100% { opacity: 0; transform: scale(0.6); }
}
.pose-think .rig { animation-name: b-think-rig; }
@keyframes b-think-rig {
  0%, 64% { transform: translateY(0) rotate(2deg); }
  70%, 86% { transform: translateY(-1.6px) rotate(0deg); }
  92%, 100% { transform: translateY(0) rotate(2deg); }
}

/* ================================================================== write */
.ink { fill: none; stroke: #3b3f4a; stroke-width: 1.4; stroke-dasharray: 1 1; }
.ink-dot { fill: #3b3f4a; }
.quill { fill: #34405a; stroke: #fff; stroke-width: 0.8; stroke-linejoin: round; }
.quill-shaft { stroke: #e9dcc0; stroke-width: 1.1; stroke-linecap: round; }
.nib { stroke: var(--ink); stroke-width: 1.3; stroke-linecap: round; }
.scribble { animation: b-scribble 0.24s ease-in-out infinite alternate; }
@keyframes b-scribble {
  from { transform: translateY(-0.5px); }
  to { transform: translateY(0.5px); }
}
.a-write-l { animation-name: b-write-l; }
@keyframes b-write-l {
  0%, 86% { transform: translate(24px, 94px) rotate(0deg); }
  89% { transform: translate(23px, 92.6px) rotate(-8deg); }
  93%, 100% { transform: translate(24px, 94px) rotate(0deg); }
}
.a-write-r { animation-name: b-write-r; }
@keyframes b-write-r {
  0% { transform: translate(30.4px, 73.9px) rotate(0deg); animation-timing-function: linear; }
  22% { transform: translate(44.8px, 73.9px) rotate(0deg); animation-timing-function: cubic-bezier(0.5, 0, 0.3, 1); }
  26% { transform: translate(30.4px, 78.4px) rotate(0deg); animation-timing-function: linear; }
  46% { transform: translate(42.4px, 78.4px) rotate(0deg); animation-timing-function: cubic-bezier(0.5, 0, 0.3, 1); }
  50% { transform: translate(30.4px, 82.9px) rotate(0deg); animation-timing-function: linear; }
  65% { transform: translate(40px, 82.9px) rotate(0deg); }
  68% { transform: translate(42.2px, 81.4px) rotate(0deg); }
  70% { transform: translate(41.9px, 83.2px) rotate(0deg); }
  77%, 86% { transform: translate(50px, 67px) rotate(-20deg); }
  95%, 100% { transform: translate(30.4px, 73.9px) rotate(0deg); }
}
.a-l1 { animation-name: b-l1; }
@keyframes b-l1 {
  0% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  22%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-l2 { animation-name: b-l2; }
@keyframes b-l2 {
  0%, 26% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  46%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-l3 { animation-name: b-l3; }
@keyframes b-l3 {
  0%, 50% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  65%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-dot { animation-name: b-dot; }
@keyframes b-dot {
  0%, 69% { opacity: 0; }
  70%, 86% { opacity: 1; }
  92%, 100% { opacity: 0; }
}
.pose-write .gaze { animation-name: b-write-gaze; }
@keyframes b-write-gaze {
  0% { transform: translate(-2.2px, 1.8px); animation-timing-function: linear; }
  22% { transform: translate(-0.4px, 1.8px); }
  26% { transform: translate(-2.2px, 2.2px); animation-timing-function: linear; }
  46% { transform: translate(-0.8px, 2.2px); }
  50% { transform: translate(-2.2px, 2.4px); animation-timing-function: linear; }
  65%, 70% { transform: translate(-1.1px, 2.4px); }
  77%, 86% { transform: translate(0.4px, -0.6px); }
  95%, 100% { transform: translate(-2.2px, 1.8px); }
}
.pose-write .eyes-pose { animation-name: b-write-eyes; }
@keyframes b-write-eyes {
  0%, 78% { opacity: 1; }
  79%, 85% { opacity: 0; }
  86%, 100% { opacity: 1; }
}
.pose-write .happy { animation-name: b-write-happy; }
@keyframes b-write-happy {
  0%, 78% { opacity: 0; }
  79%, 85% { opacity: 1; }
  86%, 100% { opacity: 0; }
}
.pose-write .brow-l { animation-name: b-write-bl; }
@keyframes b-write-bl {
  0%, 70% { transform: translateY(0.5px) rotate(6deg); }
  77%, 86% { transform: translateY(-1.6px) rotate(0deg); }
  95%, 100% { transform: translateY(0.5px) rotate(6deg); }
}
.pose-write .brow-r { animation-name: b-write-br; }
@keyframes b-write-br {
  0%, 70% { transform: translateY(0.3px) rotate(-4deg); }
  77%, 86% { transform: translateY(-1.6px) rotate(0deg); }
  95%, 100% { transform: translateY(0.3px) rotate(-4deg); }
}
.pose-write .rig { animation-name: b-write-rig; }
@keyframes b-write-rig {
  0%, 70% { transform: translateY(0) rotate(-1.5deg); }
  77%, 86% { transform: translateY(-0.4px) rotate(1.2deg); }
  95%, 100% { transform: translateY(0) rotate(-1.5deg); }
}

/* ================================================================== grade */
.mark { fill: none; stroke: #c8283e; stroke-width: 1.7; stroke-linejoin: round; stroke-dasharray: 1 1; }
.pen { stroke: #b3263a; stroke-width: 3; stroke-linecap: round; }
.pen-cap { stroke: #6b1522; stroke-width: 3.3; stroke-linecap: round; }
.a-grade-l { animation-name: b-grade-l; }
@keyframes b-grade-l {
  0%, 86% { transform: translate(24px, 94px) rotate(0deg); }
  89% { transform: translate(23px, 92.6px) rotate(-8deg); }
  93%, 100% { transform: translate(24px, 94px) rotate(0deg); }
}
.a-grade-r { animation-name: b-grade-r; }
@keyframes b-grade-r {
  0% { transform: translate(48px, 66px) rotate(-12deg); }
  12% { transform: translate(41.4px, 73.4px) rotate(0deg); animation-timing-function: linear; }
  16% { transform: translate(42.9px, 75.1px) rotate(0deg); animation-timing-function: linear; }
  21% { transform: translate(45.9px, 71.4px) rotate(0deg); }
  28% { transform: translate(41.4px, 77.9px) rotate(0deg); animation-timing-function: linear; }
  32% { transform: translate(42.9px, 79.6px) rotate(0deg); animation-timing-function: linear; }
  37% { transform: translate(45.9px, 75.9px) rotate(0deg); }
  44%, 56% { transform: translate(43px, 78.6px) rotate(0deg); }
  59% { transform: translate(41.7px, 81px) rotate(0deg); animation-timing-function: linear; }
  62% { transform: translate(44.9px, 84.2px) rotate(0deg); }
  64% { transform: translate(44.9px, 81px) rotate(0deg); animation-timing-function: linear; }
  67% { transform: translate(41.7px, 84.2px) rotate(0deg); }
  76% { transform: translate(50px, 66px) rotate(-14deg); }
  100% { transform: translate(48px, 66px) rotate(-12deg); }
}
.a-m1 { animation-name: b-m1; }
@keyframes b-m1 {
  0%, 12% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  21%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-m2 { animation-name: b-m2; }
@keyframes b-m2 {
  0%, 28% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  37%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-m3 { animation-name: b-m3; }
@keyframes b-m3 {
  0%, 59% { stroke-dashoffset: 1; opacity: 1; animation-timing-function: linear; }
  67%, 86% { stroke-dashoffset: 0; opacity: 1; }
  92%, 100% { stroke-dashoffset: 0; opacity: 0; }
}
.a-grade-twinkle { animation-name: b-grade-twinkle; }
@keyframes b-grade-twinkle {
  0%, 47% { transform: translate(66px, 50px) rotate(0deg) scale(0); }
  50% { transform: translate(66px, 50px) rotate(45deg) scale(1.15); }
  54%, 100% { transform: translate(66px, 50px) rotate(90deg) scale(0); }
}
.pose-grade .gaze { animation-name: b-grade-gaze; }
@keyframes b-grade-gaze {
  0% { transform: translate(-0.6px, 1.2px); }
  12%, 21% { transform: translate(-0.6px, 1.4px); }
  28%, 37% { transform: translate(-0.6px, 2px); }
  44%, 56% { transform: translate(-1px, 2.4px); }
  67% { transform: translate(-0.6px, 2.4px); }
  76%, 100% { transform: translate(-0.6px, 1.2px); }
}
.pose-grade .brow-l { transform: translateY(0.6px) rotate(7deg); }
.pose-grade .brow-r { animation-name: b-grade-br; }
@keyframes b-grade-br {
  0%, 42% { transform: translateY(0.6px) rotate(-7deg); }
  46%, 57% { transform: translateY(-2px) rotate(-12deg); }
  61%, 100% { transform: translateY(0.6px) rotate(-7deg); }
}
.pose-grade .rig { animation-name: b-grade-rig; }
@keyframes b-grade-rig {
  0%, 42% { transform: rotate(-1.5deg); }
  48%, 56% { transform: rotate(1.5deg); }
  62%, 100% { transform: rotate(-1.5deg); }
}

/* =================================================================== sort */
.pile rect { fill: var(--paper); stroke: var(--paper-l); stroke-width: 0.8; }
.pile .pile-top { fill: var(--band, var(--paper)); }
.band { fill: var(--band); }
.a-sort { animation-name: b-sort; }
@keyframes b-sort {
  0% { transform: translate(70px, 88px) rotate(0deg); }
  8% { transform: translate(55px, 92.5px) rotate(-10deg); }
  18%, 30% { transform: translate(60px, 73px) rotate(0deg); }
  36% { transform: translate(64px, 69px) rotate(-14deg); animation-timing-function: cubic-bezier(0.4, 0, 0.6, 1); }
  42% { transform: translate(74px, 82px) rotate(16deg); }
  50%, 100% { transform: translate(70px, 88px) rotate(0deg); }
}
.a-card { animation-name: b-card; }
@keyframes b-card {
  0%, 6% { transform: translate(55px, 91px) rotate(0deg) scale(1); opacity: 0; }
  8% { transform: translate(55px, 83.5px) rotate(-10deg) scale(1); opacity: 1; }
  18%, 30% { transform: translate(60px, 64px) rotate(0deg) scale(1); opacity: 1; }
  36% { transform: translate(64px, 60px) rotate(-14deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.4, 0, 0.6, 1); }
  42% { transform: translate(74px, 73px) rotate(16deg) scale(1); opacity: 1; animation-timing-function: cubic-bezier(0.3, 0, 0.6, 1); }
  47% { transform: translate(80px, 84px) rotate(60deg) scale(0.95); opacity: 1; }
  50% { transform: translate(81px, 87.4px) rotate(90deg) scale(0.9); opacity: 1; }
  53% { transform: translate(81px, 86.6px) rotate(90deg) scale(0.9); opacity: 1; }
  56% { transform: translate(81px, 87.4px) rotate(90deg) scale(0.9); opacity: 1; }
  62%, 100% { transform: translate(81px, 87.4px) rotate(90deg) scale(0.9); opacity: 0; }
}
.a-card-flip { animation-name: b-card-flip; }
@keyframes b-card-flip {
  0%, 21% { transform: scaleX(1); }
  25.5% { transform: scaleX(0.04); }
  30%, 100% { transform: scaleX(1); }
}
.a-card-front { animation-name: b-card-front; }
@keyframes b-card-front {
  0%, 25.4% { opacity: 1; }
  25.6%, 100% { opacity: 0; }
}
.a-card-back { animation-name: b-card-back; }
@keyframes b-card-back {
  0%, 25.4% { opacity: 0; }
  25.6%, 100% { opacity: 1; }
}
.pose-sort .gaze { animation-name: b-sort-gaze; }
@keyframes b-sort-gaze {
  0% { transform: translate(1.2px, 2px); }
  8% { transform: translate(1.2px, 2.3px); }
  18%, 30% { transform: translate(1.5px, 0.6px); }
  36% { transform: translate(1.8px, 0.2px); }
  44%, 48% { transform: translate(2.4px, 2px); }
  50% { transform: translate(-1.2px, 2px); }
  58% { transform: translate(-1.2px, 2.3px); }
  68%, 80% { transform: translate(-1.5px, 0.6px); }
  86% { transform: translate(-1.8px, 0.2px); }
  94%, 98% { transform: translate(-2.4px, 2px); }
  100% { transform: translate(1.2px, 2px); }
}
.pose-sort .brow-r { animation-name: b-sort-br; }
@keyframes b-sort-br {
  0%, 16% { transform: translateY(0); }
  20%, 30% { transform: translateY(-1.8px); }
  34%, 100% { transform: translateY(0); }
}
.pose-sort .brow-l { animation-name: b-sort-bl; }
@keyframes b-sort-bl {
  0%, 66% { transform: translateY(0); }
  70%, 80% { transform: translateY(-1.8px); }
  84%, 100% { transform: translateY(0); }
}

/* ======================================================= translate / read */
.book-cover { fill: var(--tie); stroke: #fff; stroke-width: 1; }
.page { fill: #fffdf6; stroke: #c9ced8; stroke-width: 0.7; stroke-linejoin: round; }
.page-txt { fill: none; stroke: #b4bac5; stroke-width: 0.8; stroke-linecap: round; }
.a-book { animation-name: b-book; animation-duration: calc(var(--period) / 2); }
@keyframes b-book {
  0%, 100% { transform: translateY(0); }
  50% { transform: translateY(-0.8px); }
}
.flip-page { opacity: 0; }
.a-flip-tr { animation-name: b-flip-tr; }
@keyframes b-flip-tr {
  0%, 39.9% { transform: scaleX(1); opacity: 0; }
  40% { transform: scaleX(1); opacity: 1; animation-timing-function: cubic-bezier(0.5, 0, 0.5, 1); }
  50% { transform: scaleX(-1); opacity: 1; }
  50.1%, 100% { transform: scaleX(-1); opacity: 0; }
}
.a-flip-read { animation-name: b-flip-read; }
@keyframes b-flip-read {
  0%, 77.9% { transform: scaleX(1); opacity: 0; }
  78% { transform: scaleX(1); opacity: 1; animation-timing-function: cubic-bezier(0.5, 0, 0.5, 1); }
  88% { transform: scaleX(-1); opacity: 1; }
  88.1%, 100% { transform: scaleX(-1); opacity: 0; }
}
.a-bk-tr { animation-name: b-bk-tr; }
@keyframes b-bk-tr {
  0%, 36% { transform: translate(16.5px, 4px) rotate(0deg); }
  40% { transform: translate(15.5px, 1.5px) rotate(-10deg); }
  45% { transform: translate(1px, -7px) rotate(0deg); }
  50% { transform: translate(-14px, 1px) rotate(10deg); }
  56%, 100% { transform: translate(16.5px, 4px) rotate(0deg); }
}
.a-bk-read { animation-name: b-bk-read; }
@keyframes b-bk-read {
  0%, 74% { transform: translate(16.5px, 4px) rotate(0deg); }
  78% { transform: translate(15.5px, 1.5px) rotate(-10deg); }
  83% { transform: translate(1px, -7px) rotate(0deg); }
  88% { transform: translate(-14px, 1px) rotate(10deg); }
  94%, 100% { transform: translate(16.5px, 4px) rotate(0deg); }
}
.speech { fill: #fff; stroke: #c3c9d3; stroke-width: 1; stroke-linejoin: round; }
.lang { fill: var(--ink); font: 700 7.4px/1 system-ui, sans-serif; letter-spacing: 0.3px; }
.a-speech { animation-name: b-speech; }
@keyframes b-speech {
  0%, 20% { transform: scaleX(1); }
  23% { transform: scaleX(0.05); }
  26%, 70% { transform: scaleX(1); }
  73% { transform: scaleX(0.05); }
  76%, 100% { transform: scaleX(1); }
}
.a-en { animation-name: b-en; }
@keyframes b-en {
  0%, 22.9% { opacity: 1; }
  23%, 72.9% { opacity: 0; }
  73%, 100% { opacity: 1; }
}
.a-fr { animation-name: b-fr; }
@keyframes b-fr {
  0%, 22.9% { opacity: 0; }
  23%, 72.9% { opacity: 1; }
  73%, 100% { opacity: 0; }
}
.pose-translate .gaze { animation-name: b-tr-gaze; }
@keyframes b-tr-gaze {
  0% { transform: translate(-2.2px, 1.8px); animation-timing-function: linear; }
  15% { transform: translate(-0.4px, 1.8px); }
  18%, 28% { transform: translate(1.8px, -2.2px); }
  31% { transform: translate(0.4px, 1.8px); animation-timing-function: linear; }
  38% { transform: translate(2.2px, 1.8px); }
  42% { transform: translate(2px, 1.4px); }
  50% { transform: translate(-2px, 1.6px); }
  53% { transform: translate(-2.2px, 1.8px); animation-timing-function: linear; }
  65% { transform: translate(-0.4px, 1.8px); }
  68%, 78% { transform: translate(1.8px, -2.2px); }
  81% { transform: translate(0.4px, 2.2px); animation-timing-function: linear; }
  96% { transform: translate(2.2px, 2.2px); }
  100% { transform: translate(-2.2px, 1.8px); }
}
.pose-read .gaze { animation-name: b-read-gaze; }
@keyframes b-read-gaze {
  0% { transform: translate(-2.2px, 1.4px); animation-timing-function: linear; }
  12% { transform: translate(-0.4px, 1.4px); }
  13% { transform: translate(-2.2px, 2.1px); animation-timing-function: linear; }
  25% { transform: translate(-0.4px, 2.1px); }
  27% { transform: translate(0.6px, 1.4px); animation-timing-function: linear; }
  38% { transform: translate(2.2px, 1.4px); }
  40%, 46% { transform: translate(0.2px, -0.4px); }
  49% { transform: translate(0.6px, 2.1px); animation-timing-function: linear; }
  62% { transform: translate(2.2px, 2.1px); }
  64% { transform: translate(-2.2px, 2.4px); animation-timing-function: linear; }
  74% { transform: translate(-0.6px, 2.4px); }
  80% { transform: translate(2px, 1.4px); }
  88% { transform: translate(-2px, 1.6px); }
  100% { transform: translate(-2.2px, 1.4px); }
}
.pose-read .brow-r { animation-name: b-read-br; }
@keyframes b-read-br {
  0%, 38% { transform: translateY(0) rotate(0deg); }
  41%, 47% { transform: translateY(-2.2px) rotate(-8deg); }
  51%, 100% { transform: translateY(0) rotate(0deg); }
}
.a-read-twinkle { animation-name: b-read-twinkle; }
@keyframes b-read-twinkle {
  0%, 41% { transform: translate(66px, 50px) rotate(0deg) scale(0); }
  44% { transform: translate(66px, 50px) rotate(45deg) scale(1.15); }
  48%, 100% { transform: translate(66px, 50px) rotate(90deg) scale(0); }
}
.pose-read .rig, .pose-translate .rig { animation-name: b-read-rig; }
@keyframes b-read-rig {
  0%, 100% { transform: rotate(0deg); }
  25% { transform: rotate(-0.8deg); }
  75% { transform: rotate(0.8deg); }
}

/* ================================================================== serve */
.tray { fill: var(--silver); stroke: var(--silver-d); stroke-width: 0.9; }
.tray-rim { fill: none; stroke: #fff; stroke-width: 0.8; stroke-opacity: 0.8; }
.dome { fill: var(--silver); stroke: var(--silver-d); stroke-width: 1; stroke-linejoin: round; }
.dome-shine { fill: none; stroke: #fff; stroke-width: 1.4; stroke-linecap: round; }
.dome-knob { fill: var(--silver); stroke: var(--silver-d); stroke-width: 0.9; }
.glow { fill: #fff1b8; opacity: 0.9; }
.star { fill: #ffcf3f; stroke: #c08a12; }
.a-serve-r { animation-name: b-serve-r; }
@keyframes b-serve-r {
  0% { transform: translate(82px, 70px); }
  14% { transform: translate(82px, 69.3px); }
  28% { transform: translate(82px, 70px); }
  34% { transform: translate(82px, 70.6px); }
  44% { transform: translate(83px, 68.6px); }
  48%, 70% { transform: translate(82.6px, 69px); }
  76% { transform: translate(82px, 70.4px); }
  80%, 100% { transform: translate(82px, 70px); }
}
.a-lid { animation-name: b-lid; }
@keyframes b-lid {
  0% { transform: translate(82px, 64.8px) rotate(0deg); }
  14% { transform: translate(82px, 64.1px) rotate(0deg); }
  28%, 34% { transform: translate(82px, 64.8px) rotate(0deg); }
  42% { transform: translate(80px, 44px) rotate(-10deg); }
  48% { transform: translate(79.5px, 42.8px) rotate(-12deg); }
  68% { transform: translate(79.8px, 43.4px) rotate(-10deg); }
  75% { transform: translate(82px, 64.6px) rotate(0deg); }
  77% { transform: translate(82px, 63.4px) rotate(0deg); }
  79%, 100% { transform: translate(82px, 64.8px) rotate(0deg); }
}
.a-serve-l { animation-name: b-serve-l; }
@keyframes b-serve-l {
  0%, 18% { transform: translate(22px, 86px) rotate(0deg); }
  25% { transform: translate(46px, 30px) rotate(-10deg); }
  30%, 34% { transform: translate(82px, 51.7px) rotate(0deg); }
  42% { transform: translate(78.1px, 30.9px) rotate(-10deg); }
  48% { transform: translate(77.3px, 29.7px) rotate(-12deg); }
  68% { transform: translate(77.9px, 30.3px) rotate(-10deg); }
  75% { transform: translate(82px, 51.5px) rotate(0deg); }
  77% { transform: translate(82px, 50.3px) rotate(0deg); }
  79% { transform: translate(82px, 51.7px) rotate(0deg); }
  88%, 100% { transform: translate(22px, 86px) rotate(0deg); }
}
.a-glow { animation-name: b-glow; }
@keyframes b-glow {
  0%, 36% { transform: scale(0.3) rotate(0deg); opacity: 0; }
  42% { transform: scale(1.15) rotate(20deg); opacity: 1; }
  46% { transform: scale(1) rotate(30deg); opacity: 1; }
  56% { transform: scale(1.08) rotate(55deg); opacity: 1; }
  66% { transform: scale(1) rotate(80deg); opacity: 1; }
  72%, 100% { transform: scale(0.3) rotate(90deg); opacity: 0; }
}
.a-spk1 { animation-name: b-spk1; }
@keyframes b-spk1 {
  0%, 40% { transform: translate(82px, 58px) scale(0); opacity: 1; }
  48% { transform: translate(72px, 47px) scale(1) rotate(45deg); opacity: 1; }
  60%, 100% { transform: translate(68px, 43px) scale(0) rotate(90deg); opacity: 0; }
}
.pose-serve .eyes-pose { animation-name: b-serve-eyes; }
@keyframes b-serve-eyes {
  0%, 7% { opacity: 1; }
  8%, 21% { opacity: 0; }
  22%, 100% { opacity: 1; }
}
.pose-serve .happy { animation-name: b-serve-happy; }
@keyframes b-serve-happy {
  0%, 7% { opacity: 0; }
  8%, 21% { opacity: 1; }
  22%, 100% { opacity: 0; }
}
.pose-serve .gaze { animation-name: b-serve-gaze; }
@keyframes b-serve-gaze {
  0%, 22% { transform: translate(0, 0); }
  28%, 34% { transform: translate(2.4px, -0.4px); }
  42%, 66% { transform: translate(2.4px, 0.3px); }
  74%, 100% { transform: translate(0, 0); }
}
.pose-serve .brow { animation-name: b-serve-brow; }
@keyframes b-serve-brow {
  0%, 36% { transform: translateY(-0.8px); }
  42%, 66% { transform: translateY(-2.4px); }
  74%, 100% { transform: translateY(-0.8px); }
}
.pose-serve .rig { animation-name: b-serve-rig; }
@keyframes b-serve-rig {
  0%, 38% { transform: translateY(0) rotate(0deg); }
  44% { transform: translateY(0.8px) rotate(1.6deg); }
  52%, 100% { transform: translateY(0) rotate(0deg); }
}

/* =================================================================== wait */
.watch-chain { fill: none; stroke: var(--gold); stroke-width: 1.2; stroke-linecap: round; }
.watch-case { fill: var(--gold); stroke: var(--gold-d); stroke-width: 0.9; }
.watch-face { fill: #fffdf3; }
.watch-crown { fill: var(--gold); stroke: var(--gold-d); stroke-width: 0.7; }
.a-wait-l { animation-name: b-wait-l; }
@keyframes b-wait-l {
  0%, 100% { transform: translate(20px, 86px); }
  50% { transform: translate(20px, 87px); }
}
.a-wait-r { animation-name: b-wait-r; }
@keyframes b-wait-r {
  0% { transform: translate(72px, 86px) rotate(0deg); }
  40% { transform: translate(72px, 85.4px) rotate(-3deg); }
  50% { transform: translate(72px, 86px) rotate(0deg); }
  54% { transform: translate(72.5px, 86.5px) rotate(0deg); }
  56% { transform: translate(72.5px, 86.5px) rotate(12deg); }
  58% { transform: translate(72.5px, 86.5px) rotate(-12deg); }
  60% { transform: translate(72.5px, 86.5px) rotate(10deg); }
  62% { transform: translate(72.5px, 86.5px) rotate(0deg); }
  68%, 80% { transform: translate(80px, 62px) rotate(-30deg); }
  88%, 100% { transform: translate(72px, 86px) rotate(0deg); }
}
.pose-wait .gaze { animation-name: b-wait-gaze; }
@keyframes b-wait-gaze {
  0%, 18% { transform: translate(1.8px, 2.2px); }
  22%, 30% { transform: translate(0, 0); }
  34%, 62% { transform: translate(1.8px, 2.2px); }
  68%, 80% { transform: translate(-1.6px, -1.4px); }
  88%, 100% { transform: translate(1.8px, 2.2px); }
}
.pose-wait .eyes-pose { animation-name: b-wait-eyes; }
@keyframes b-wait-eyes {
  0%, 23% { opacity: 1; }
  24%, 28% { opacity: 0; }
  29%, 100% { opacity: 1; }
}
.pose-wait .happy { animation-name: b-wait-happy; }
@keyframes b-wait-happy {
  0%, 23% { opacity: 0; }
  24%, 28% { opacity: 1; }
  29%, 100% { opacity: 0; }
}
.pose-wait .brow-r { animation-name: b-wait-br; }
@keyframes b-wait-br {
  0%, 52% { transform: translateY(0) rotate(0deg); }
  56%, 80% { transform: translateY(-2px) rotate(-8deg); }
  86%, 100% { transform: translateY(0) rotate(0deg); }
}
.pose-wait .rig { animation-name: b-wait-rig; }
@keyframes b-wait-rig {
  0%, 20% { transform: translateY(0) scale(1, 1); }
  25% { transform: translateY(0) scale(1.02, 0.97); }
  32%, 66% { transform: translateY(0) scale(1, 1); }
  72%, 80% { transform: translateY(0) rotate(3deg) scale(1, 1); }
  88%, 100% { transform: translateY(0) rotate(0deg) scale(1, 1); }
}

/* ================================================================== perch */
.trouser { fill: var(--coat); }
.shoe { fill: var(--ink); }
.legs { transform-origin: 50px 94px; animation: b-legs-in 0.32s cubic-bezier(0.16, 1, 0.3, 1) both; }
@keyframes b-legs-in {
  0% { transform: scaleY(0); }
  75% { transform: scaleY(1.04); }
  100% { transform: scaleY(1); }
}
.leg { animation: b-leg 2.6s ease-in-out infinite; }
.leg-r { animation-delay: -1.3s; }
@keyframes b-leg {
  0%, 100% { transform: rotate(5deg); }
  50% { transform: rotate(-12deg); }
}
.a-perch-l { animation-name: b-perch-l; animation-duration: 2.6s; }
@keyframes b-perch-l {
  0%, 100% { transform: translate(25px, 97px); }
  50% { transform: translate(25px, 96.2px); }
}
.a-perch-r { animation-name: b-perch-r; animation-duration: 2.6s; animation-delay: -1.3s; }
@keyframes b-perch-r {
  0%, 100% { transform: translate(75px, 97px); }
  50% { transform: translate(75px, 96.2px); }
}
.pose-perch .rig { animation-name: b-perch-rig; }
@keyframes b-perch-rig {
  0%, 80% { transform: translateY(0) rotate(0deg); }
  84% { transform: translateY(0.6px) rotate(2deg); }
  90%, 100% { transform: translateY(0) rotate(0deg); }
}

/* ==================================================================== bow */
.a-bow-l { animation-name: b-bow-l; }
@keyframes b-bow-l {
  0% { transform: translate(19px, 86px) rotate(0deg); }
  18% { transform: translate(9px, 74px) rotate(-40deg); }
  26%, 74% { transform: translate(10px, 76px) rotate(-30deg); }
  100% { transform: translate(19px, 86px) rotate(0deg); }
}
.a-bow-r { animation-name: b-bow-r; }
@keyframes b-bow-r {
  0% { transform: translate(81px, 86px) rotate(0deg); }
  18%, 74% { transform: translate(57px, 83px) rotate(-20deg); }
  100% { transform: translate(81px, 86px) rotate(0deg); }
}
.pose-bow .rig { animation-name: b-bow-rig; }
@keyframes b-bow-rig {
  0% { transform: translateY(0) scale(1, 1); }
  18%, 74% { transform: translateY(0) scale(1.03, 0.9); }
  86% { transform: translateY(0) scale(0.98, 1.04); }
  100% { transform: translateY(0) scale(1, 1); }
}
.pose-bow .face, .pose-bow .stache { animation-name: b-bow-feat; }
@keyframes b-bow-feat {
  0% { transform: translateY(0); }
  18%, 74% { transform: translateY(5px); }
  86% { transform: translateY(-1px); }
  100% { transform: translateY(0); }
}
.pose-bow .hair-in { animation-name: b-bow-hair; }
@keyframes b-bow-hair {
  0% { transform: translateY(0); }
  18%, 74% { transform: translateY(3.4px); }
  86%, 100% { transform: translateY(0); }
}
.pose-bow .eyes-pose { animation-name: b-bow-eyes; }
@keyframes b-bow-eyes {
  0%, 16% { opacity: 1; }
  18%, 76% { opacity: 0; }
  78%, 100% { opacity: 1; }
}
.pose-bow .happy { animation-name: b-bow-happy; }
@keyframes b-bow-happy {
  0%, 16% { opacity: 0; }
  18%, 76% { opacity: 1; }
  78%, 100% { opacity: 0; }
}
.pose-bow .tail-l { animation: b-bow-tail-l var(--period) var(--ease) var(--delay) var(--iter) both; }
.pose-bow .tail-r { animation: b-bow-tail-r var(--period) var(--ease) var(--delay) var(--iter) both; }
@keyframes b-bow-tail-l {
  0%, 100% { transform: rotate(0deg); }
  20%, 74% { transform: rotate(7deg); }
  88% { transform: rotate(-2deg); }
}
@keyframes b-bow-tail-r {
  0%, 100% { transform: rotate(0deg); }
  20%, 74% { transform: rotate(-7deg); }
  88% { transform: rotate(2deg); }
}

/* =================================================================== oops */
.a-oops { animation-name: b-oops; }
@keyframes b-oops {
  0% { transform: translate(19px, 86px) rotate(0deg); }
  14% { transform: translate(12px, 66px) rotate(-20deg); }
  22% { transform: translate(12px, 63.6px) rotate(-24deg); }
  30% { transform: translate(12px, 66.4px) rotate(-18deg); }
  38% { transform: translate(12px, 64.4px) rotate(-22deg); }
  72% { transform: translate(12px, 66px) rotate(-20deg); }
  100% { transform: translate(19px, 86px) rotate(0deg); }
}
.a-sweat.once { animation-duration: calc(var(--period) * 0.9); }
.pose-oops .brow-l { transform: translateY(-0.8px) rotate(-13deg); }
.pose-oops .brow-r { transform: translateY(-0.8px) rotate(13deg); }
.pose-oops .mouth { opacity: 1; transform: scale(0.7, 0.45); }
.pose-oops .gaze { transform: translate(0, 0.8px); }
.pose-oops .rig { animation-name: b-oops-rig; }
@keyframes b-oops-rig {
  0% { transform: scale(1, 1); }
  14%, 72% { transform: scale(1.01, 1.025); }
  100% { transform: scale(1, 1); }
}

/* ==================================================================== fly */
.a-fly { animation-name: b-fly; animation-direction: alternate; }
@keyframes b-fly {
  from { transform: translate(13px, 66px) rotate(-30deg); }
  to { transform: translate(15px, 58px) rotate(-50deg); }
}
.pose-fly .eyes-pose { transform: scale(1.14); }
.pose-fly .brow { transform: translateY(-2.6px); }
.pose-fly .mouth { opacity: 1; transform: scale(0.75, 0.9); }
.pose-fly .tail-l { animation: b-flap-l 0.16s ease-in-out infinite alternate; }
.pose-fly .tail-r { animation: b-flap-r 0.16s ease-in-out infinite alternate; }
@keyframes b-flap-l { from { transform: rotate(-4deg); } to { transform: rotate(14deg); } }
@keyframes b-flap-r { from { transform: rotate(4deg); } to { transform: rotate(-14deg); } }

/* ================================================================== dust */
.dust circle {
  fill: color-mix(in srgb, var(--muted, #9b9ba4) 48%, transparent);
  transform-box: fill-box;
  transform-origin: center;
  animation: b-dust 0.42s cubic-bezier(0.16, 1, 0.3, 1) both;
}
.dust circle:nth-child(odd) { --dx: -7.5px; }
.dust circle:nth-child(even) { --dx: 7.5px; }
.dust circle:nth-child(n + 3) { animation-delay: 35ms; }
@keyframes b-dust {
  from { transform: translateX(0) scale(0.35); opacity: 0.85; }
  to { transform: translateX(var(--dx)) translateY(-3.5px) scale(1.35); opacity: 0; }
}

@media (prefers-reduced-motion: reduce) {
  .butler *, .butler *::before { animation-play-state: paused !important; }
  .g, .layer, .legs { animation: none !important; }
}
</style>
