// Course colour -> contrast-checked theme tokens.
//
// Each course has one colour. From it we derive, per theme:
//   --primary       text-safe accent (>= 4.5:1 against page and surface)
//   --primary-ink   text on a --primary fill
//   --primary-soft  tinted background
//   --primary-line  tinted rule / border
// The values are color-mix() expressions in sRGB so the browser mixes exactly
// what we checked here.

export const NEUTRAL_ACCENT = '#4f5d6e'

/** Page and surface colours of each theme (keep in sync with styles/tokens.css). */
export const THEME_BG = {
  light: { bg: '#f7f8fa', surface: '#ffffff', ink: '#111113' },
  dark: { bg: '#09090b', surface: '#111113', ink: '#f4f4f5' },
} as const

export const PALETTE = [
  '#2e6bd6', // cobalt
  '#1f7a8c', // teal
  '#2f7d4f', // green
  '#6b7a1f', // olive
  '#b7791f', // ochre
  '#c0562b', // terracotta
  '#b3365b', // raspberry
  '#8a3f9e', // plum
  '#5b4fc4', // indigo
  '#7a5a3a', // walnut
  '#3f5f7f', // slate blue
  '#5c6670', // graphite
]

type RGB = [number, number, number]

export function parseHex(hex: string): RGB | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim())
  if (!m) return null
  let h = m[1]
  if (h.length === 3) h = h.split('').map((c) => c + c).join('')
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)) as RGB
}

const toHex = (c: RGB) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')

function channel(v: number): number {
  const s = v / 255
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
}

export function luminance(c: RGB): number {
  return 0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
}

export function contrast(a: RGB, b: RGB): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p)
  return (x + 0.05) / (y + 0.05)
}

/** Same as CSS `color-mix(in srgb, a (100-p)%, b p%)`. */
function mix(a: RGB, b: RGB, p: number): RGB {
  return [0, 1, 2].map((i) => a[i] * (1 - p) + b[i] * p) as RGB
}

const BLACK: RGB = [0, 0, 0]
const WHITE: RGB = [255, 255, 255]

/** Smallest share of `toward` to mix into `base` so it reads on both backgrounds. */
function textSafeShare(base: RGB, toward: RGB, bgs: RGB[], min = 4.6): number {
  for (let p = 0; p <= 1.0001; p += 0.02) {
    const c = mix(base, toward, p)
    if (bgs.every((bg) => contrast(c, bg) >= min)) return Math.round(p * 100)
  }
  return 100
}

function pct(n: number) {
  return `${Math.max(0, Math.min(100, Math.round(n)))}%`
}

export interface CourseTheme {
  vars: Record<string, string>
  /** Resolved hex values, for checks and previews. */
  light: string
  dark: string
}

export function courseTheme(hex: string): CourseTheme {
  const base = parseHex(hex) ?? parseHex(NEUTRAL_ACCENT)!
  const L = THEME_BG.light
  const D = THEME_BG.dark
  const lbg = [parseHex(L.bg)!, parseHex(L.surface)!]
  const dbg = [parseHex(D.bg)!, parseHex(D.surface)!]

  const lp = textSafeShare(base, BLACK, lbg)
  const dp = textSafeShare(base, WHITE, dbg)
  const lightPrimary = mix(base, BLACK, lp / 100)
  const darkPrimary = mix(base, WHITE, dp / 100)
  const inkOn = (c: RGB) => (contrast(c, WHITE) >= contrast(c, parseHex('#09090b')!) ? '#ffffff' : '#09090b')

  const b = toHex(base)
  const vars: Record<string, string> = {
    '--course': b,
    '--primary-l': `color-mix(in srgb, ${b} ${pct(100 - lp)}, black)`,
    '--primary-d': `color-mix(in srgb, ${b} ${pct(100 - dp)}, white)`,
    '--primary-ink-l': inkOn(lightPrimary),
    '--primary-ink-d': inkOn(darkPrimary),
    '--primary-soft-l': `color-mix(in srgb, ${b} 10%, ${L.surface})`,
    '--primary-soft-d': `color-mix(in srgb, ${b} 18%, ${D.surface})`,
    '--primary-line-l': `color-mix(in srgb, ${b} 38%, ${L.bg})`,
    '--primary-line-d': `color-mix(in srgb, ${b} 45%, ${D.bg})`,
    // the raw colour for decorative uses (spines, dots, rings) only
    '--course-deco-l': b,
    '--course-deco-d': contrast(base, dbg[0]) < 3 ? toHex(mix(base, WHITE, 0.25)) : b,
  }
  return { vars, light: toHex(lightPrimary), dark: toHex(darkPrimary) }
}

const APPLIED = new Set<string>()

/** Set the accent of the whole document (course colour, or neutral when null). */
export function applyAccent(hex: string | null) {
  const root = document.documentElement
  const { vars } = courseTheme(hex ?? NEUTRAL_ACCENT)
  for (const k of APPLIED) if (!(k in vars)) root.style.removeProperty(k)
  APPLIED.clear()
  for (const [k, v] of Object.entries(vars)) {
    root.style.setProperty(k, v)
    APPLIED.add(k)
  }
  root.dataset.scope = hex ? 'course' : 'library'
}

/** Inline style for an element with class `accent-scope` (course cards, previews). */
export function accentStyle(hex: string): Record<string, string> {
  return courseTheme(hex).vars
}
