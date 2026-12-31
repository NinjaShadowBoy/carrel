import type { Lang, Text } from '../../api/types'
import { resolveText } from '../text'

export interface GeoRegion {
  id: string
  iso?: string
  code?: string
  label?: Text
  label_id?: string
  tone?: string
  term?: string
}

export interface GeoRoute {
  id?: string
  from?: [number, number]
  to?: [number, number]
  points?: [number, number][]
  label?: Text
  label_id?: string
  tone?: string
  dashed?: boolean
}

export interface GeoMarker {
  id?: string
  lon?: number
  lat?: number
  coords?: [number, number]
  label?: Text
  label_id?: string
  tone?: string
  term?: string
}

export interface GeoSpec {
  scope?:
    | 'world'
    | 'europe'
    | 'africa'
    | 'asia'
    | 'north-america'
    | 'south-america'
    | 'oceania'
    | 'middle-east'
    | 'custom'
    | string
  projection?: 'natural-earth' | 'naturalEarth1' | 'mercator' | 'orthographic' | 'equirectangular' | string
  fit?: 'auto' | 'scope' | string
  bounds?: [[number, number], [number, number]] | [number, number, number, number]
  center?: [number, number]
  graticule?: boolean
  /** `false` hides the key; a map gives each tone its meaning. */
  legend?: boolean | Record<string, Text>
  regions?: GeoRegion[]
  routes?: GeoRoute[]
  markers?: GeoMarker[]
}

export interface GeoFigureInput {
  title?: Text
  labels?: Record<string, Text>
  terms?: Record<string, string>
  spec?: unknown
}

const WIDTH = 760
const MAP_HEIGHT = 432

// Compact ISO 3166-1 alpha-2 & alpha-3 -> 3-digit numeric (world-atlas feature IDs)
const ISO_TO_NUM: Record<string, string> = {
  AF: '004', AFG: '004', AL: '008', ALB: '008', DZ: '012', DZA: '012', AO: '024', AGO: '024',
  AQ: '010', ATA: '010', AR: '032', ARG: '032', AM: '051', ARM: '051', AU: '036', AUS: '036',
  AT: '040', AUT: '040', AZ: '031', AZE: '031', BS: '044', BHS: '044', BD: '050', BGD: '050',
  BY: '112', BLR: '112', BE: '056', BEL: '056', BZ: '084', BLZ: '084', BJ: '204', BEN: '204',
  BT: '064', BTN: '064', BO: '068', BOL: '068', BA: '070', BIH: '070', BW: '072', BWA: '072',
  BR: '076', BRA: '076', BN: '096', BRN: '096', BG: '100', BGR: '100', BF: '854', BFA: '854',
  BI: '108', BDI: '108', KH: '116', KHM: '116', CM: '120', CMR: '120', CA: '124', CAN: '124',
  CF: '140', CAF: '140', TD: '148', TCD: '148', CL: '152', CHL: '152', CN: '156', CHN: '156',
  CO: '170', COL: '170', CG: '178', COG: '178', CD: '180', COD: '180', CR: '188', CRI: '188',
  CI: '384', CIV: '384', HR: '191', HRV: '191', CU: '192', CUB: '192', CY: '196', CYP: '196',
  CZ: '203', CZE: '203', DK: '208', DNK: '208', DJ: '262', DJI: '262', DO: '214', DOM: '214',
  EC: '218', ECU: '218', EG: '818', EGY: '818', SV: '222', SLV: '222', GQ: '226', GNQ: '226',
  ER: '232', ERI: '232', EE: '233', EST: '233', SZ: '748', SWZ: '748', ET: '231', ETH: '231',
  FJ: '242', FJI: '242', FI: '246', FIN: '246', FR: '250', FRA: '250', GA: '266', GAB: '266',
  GM: '270', GMB: '270', GE: '268', GEO: '268', DE: '276', DEU: '276', GH: '288', GHA: '288',
  GR: '300', GRC: '300', GL: '304', GRL: '304', GT: '320', GTM: '320', GN: '324', GIN: '324',
  GW: '624', GNB: '624', GY: '328', GUY: '328', HT: '332', HTI: '332', HN: '340', HND: '340',
  HU: '348', HUN: '348', IS: '352', ISL: '352', IN: '356', IND: '356', ID: '360', IDN: '360',
  IR: '364', IRN: '364', IQ: '368', IRQ: '368', IE: '372', IRL: '372', IL: '376', ISR: '376',
  IT: '380', ITA: '380', JM: '388', JAM: '388', JP: '392', JPN: '392', JO: '400', JOR: '400',
  KZ: '398', KAZ: '398', KE: '404', KEN: '404', KP: '408', PRK: '408', KR: '410', KOR: '410',
  KW: '414', KWT: '414', KG: '417', KGZ: '417', LA: '418', LAO: '418', LV: '428', LVA: '428',
  LB: '422', LBN: '422', LS: '426', LSO: '426', LR: '430', LBR: '430', LY: '434', LBY: '434',
  LT: '440', LTU: '440', LU: '442', LUX: '442', MG: '450', MDG: '450', MW: '454', MWI: '454',
  MY: '458', MYS: '458', ML: '466', MLI: '466', MR: '478', MRT: '478', MX: '484', MEX: '484',
  MD: '498', MDA: '498', MN: '496', MNG: '496', ME: '499', MNE: '499', MA: '504', MAR: '504',
  MZ: '508', MOZ: '508', MM: '104', MMR: '104', NA: '516', NAM: '516', NP: '524', NPL: '524',
  NL: '528', NLD: '528', NZ: '554', NZL: '554', NI: '558', NIC: '558', NE: '562', NER: '562',
  NG: '566', NGA: '566', MK: '807', MKD: '807', NO: '578', NOR: '578', OM: '512', OMN: '512',
  PK: '586', PAK: '586', PS: '275', PSE: '275', PA: '591', PAN: '591', PG: '598', PNG: '598',
  PY: '600', PRY: '600', PE: '604', PER: '604', PH: '608', PHL: '608', PL: '616', POL: '616',
  PT: '620', PRT: '620', PR: '630', PRI: '630', QA: '634', QAT: '634', RO: '642', ROU: '642',
  RU: '643', RUS: '643', RW: '646', RWA: '646', SA: '682', SAU: '682', SN: '686', SEN: '686',
  RS: '688', SRB: '688', SL: '694', SLE: '694', SK: '703', SVK: '703', SI: '705', SVN: '705',
  SB: '090', SLB: '090', SO: '706', SOM: '706', ZA: '710', ZAF: '710', SS: '728', SSD: '728',
  ES: '724', ESP: '724', LK: '144', LKA: '144', SD: '729', SDN: '729', SR: '740', SUR: '740',
  SE: '752', SWE: '752', CH: '756', CHE: '756', SY: '760', SYR: '760', TW: '158', TWN: '158',
  TJ: '762', TJK: '762', TZ: '834', TZA: '834', TH: '764', THA: '764', TL: '626', TLS: '626',
  TG: '768', TGO: '768', TT: '780', TTO: '780', TN: '788', TUN: '788', TR: '792', TUR: '792',
  TM: '795', TKM: '795', UG: '800', UGA: '800', UA: '804', UKR: '804', AE: '784', ARE: '784',
  GB: '826', GBR: '826', UK: '826', US: '840', USA: '840', UY: '858', URY: '858', UZ: '860',
  UZB: '860', VU: '548', VUT: '548', VE: '862', VEN: '862', VN: '704', VNM: '704', YE: '887',
  YEM: '887', ZM: '894', ZMB: '894', ZW: '716', ZWE: '716',
}

// [minLon, minLat, maxLon, maxLat]
const SCOPE_BOUNDS: Record<string, [number, number, number, number]> = {
  europe: [-12, 35, 40, 71],
  africa: [-20, -36, 52, 38],
  asia: [26, -10, 150, 72],
  'north-america': [-168, 7, -52, 74],
  'south-america': [-84, -56, -34, 14],
  oceania: [110, -48, 180, 0],
  'middle-east': [25, 12, 64, 43],
}

interface ToneStyle {
  fill: string
  stroke: string
}

const TONE_MAP: Record<string, ToneStyle> = {
  focus: { fill: 'color-mix(in srgb, var(--diag-accent, #2563eb) 28%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-accent, #2563eb)' },
  accent: { fill: 'color-mix(in srgb, var(--diag-accent, #2563eb) 28%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-accent, #2563eb)' },
  ok: { fill: 'var(--diag-ok-soft, #ecf8f0)', stroke: 'var(--diag-ok, #15803d)' },
  warn: { fill: 'var(--diag-warn-soft, #fdf6e3)', stroke: 'var(--diag-warn, #a15c07)' },
  bad: { fill: 'var(--diag-bad-soft, #fdf0f0)', stroke: 'var(--diag-bad, #b91c1c)' },
  danger: { fill: 'var(--diag-bad-soft, #fdf0f0)', stroke: 'var(--diag-bad, #b91c1c)' },
  muted: { fill: 'var(--diag-surface-2, #f4f4f5)', stroke: 'var(--diag-muted, #67676f)' },
  'cat-1': { fill: 'color-mix(in srgb, var(--diag-cat-1, #2563eb) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-1, #2563eb)' },
  'cat-2': { fill: 'color-mix(in srgb, var(--diag-cat-2, #0d9488) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-2, #0d9488)' },
  'cat-3': { fill: 'color-mix(in srgb, var(--diag-cat-3, #d97706) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-3, #d97706)' },
  'cat-4': { fill: 'color-mix(in srgb, var(--diag-cat-4, #7c3aed) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-4, #7c3aed)' },
  'cat-5': { fill: 'color-mix(in srgb, var(--diag-cat-5, #db2777) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-5, #db2777)' },
  'cat-6': { fill: 'color-mix(in srgb, var(--diag-cat-6, #4b5563) 20%, var(--diag-bg, #ffffff))', stroke: 'var(--diag-cat-6, #4b5563)' },
}

function resolveTone(tone?: string): ToneStyle {
  if (tone && tone in TONE_MAP) return TONE_MAP[tone]
  return TONE_MAP.focus
}

function normalizeIso(raw: string): string {
  const s = raw.trim().toUpperCase()
  if (/^\d{1,3}$/.test(s)) return s.padStart(3, '0')
  return ISO_TO_NUM[s] ?? s
}

function escapeXml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function resolveMaybeLabel(
  inline: Text | undefined,
  labelId: string | undefined,
  labels: Record<string, Text> | undefined,
  lang: Lang,
  primaryLang: Lang,
): string {
  if (labelId && labels && labelId in labels) {
    const t = resolveText(labels[labelId], lang, primaryLang).text
    if (t) return t
  }
  if (inline) return resolveText(inline, lang, primaryLang).text
  return ''
}

function boundsToGeoJson(b: [number, number, number, number]): GeoJSON.MultiPoint {
  const [minLon, minLat, maxLon, maxLat] = b
  const coords: [number, number][] = []
  const steps = 6
  for (let i = 0; i <= steps; i++) {
    const t = i / steps
    const lon = minLon + (maxLon - minLon) * t
    const lat = minLat + (maxLat - minLat) * t
    coords.push([lon, minLat], [lon, maxLat], [minLon, lat], [maxLon, lat])
  }
  return { type: 'MultiPoint', coordinates: coords }
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v))
}

/**
 * A country's main landmass and what lies near it. France's overseas islands
 * must not stretch a map of Europe across the world, nor move its label.
 */
export function mainland(
  feature: GeoJSON.Feature,
  areaOf: (obj: GeoJSON.Feature) => number,
  boundsOf: (obj: GeoJSON.Feature) => [[number, number], [number, number]],
): GeoJSON.Feature {
  if (feature.geometry?.type !== 'MultiPolygon') return feature
  const parts = feature.geometry.coordinates.map((coordinates) => {
    const part: GeoJSON.Feature = { ...feature, geometry: { type: 'Polygon', coordinates } }
    return { coordinates, area: areaOf(part), box: boundsOf(part) }
  })
  const main = parts.reduce((a, b) => (b.area > a.area ? b : a))
  const [[x0, y0], [x1, y1]] = main.box
  const reach = clamp(Math.max(x1 - x0, y1 - y0), 6, 15)
  const near = parts.filter(({ box: [[a0, b0], [a1, b1]] }) =>
    a0 <= x1 + reach && a1 >= x0 - reach && b0 <= y1 + reach && b1 >= y0 - reach && (a1 >= a0 || x1 < x0))
  const kept = near.includes(main) ? near : [main]
  return { ...feature, geometry: { type: 'MultiPolygon', coordinates: kept.map(p => p.coordinates) } }
}

function collectGeoBounds(
  matchedFeatures: GeoJSON.Feature[],
  markers: GeoMarker[],
  routes: GeoRoute[],
  geoBoundsFn: (obj: GeoJSON.Feature) => [[number, number], [number, number]],
): [number, number, number, number] | null {
  let minLon = Infinity
  let minLat = Infinity
  let maxLon = -Infinity
  let maxLat = -Infinity

  const pushPt = (lon: number, lat: number) => {
    if (!Number.isFinite(lon) || !Number.isFinite(lat)) return
    if (lon < minLon) minLon = lon
    if (lon > maxLon) maxLon = lon
    if (lat < minLat) minLat = lat
    if (lat > maxLat) maxLat = lat
  }

  for (const f of matchedFeatures) {
    const [[x0, y0], [x1, y1]] = geoBoundsFn(f)
    // Skip antimeridian-wrapping spans wider than 180 deg when computing tight regional boxes
    if (x1 - x0 < 180) {
      pushPt(x0, y0)
      pushPt(x1, y1)
    }
  }
  for (const mk of markers) {
    const lon = mk.coords ? mk.coords[0] : mk.lon
    const lat = mk.coords ? mk.coords[1] : mk.lat
    if (lon != null && lat != null) pushPt(lon, lat)
  }
  for (const rt of routes) {
    const pts = rt.points && rt.points.length >= 2 ? rt.points : rt.from && rt.to ? [rt.from, rt.to] : []
    for (const [lon, lat] of pts) pushPt(lon, lat)
  }

  if (!Number.isFinite(minLon) || !Number.isFinite(maxLon)) return null
  return [minLon, minLat, maxLon, maxLat]
}

function padGeoBounds(b: [number, number, number, number], padFrac: number): [number, number, number, number] {
  const [minLon, minLat, maxLon, maxLat] = b
  const spanLon = Math.max(maxLon - minLon, 4)
  const spanLat = Math.max(maxLat - minLat, 4)
  const padLon = Math.max(spanLon * padFrac, 1.5)
  const padLat = Math.max(spanLat * padFrac, 1.5)
  return [
    clamp(minLon - padLon, -179.5, 179.5),
    clamp(minLat - padLat, -84, 84),
    clamp(maxLon + padLon, -179.5, 179.5),
    clamp(maxLat + padLat, -84, 84),
  ]
}

interface BBox {
  x0: number
  y0: number
  x1: number
  y1: number
}

function boxesOverlap(a: BBox, b: BBox, margin = 3): boolean {
  return !(a.x1 + margin < b.x0 || b.x1 + margin < a.x0 || a.y1 + margin < b.y0 || b.y1 + margin < a.y0)
}

function wrapLabel(text: string, maxChars: number): string[] {
  const clean = text.trim()
  if (clean.length <= maxChars) return [clean]
  const words = clean.split(/\s+/)
  const lines: string[] = []
  let cur = ''
  for (const w of words) {
    if (!cur) {
      cur = w
    } else if (cur.length + 1 + w.length <= maxChars) {
      cur += ' ' + w
    } else {
      lines.push(cur)
      cur = w
      if (lines.length === 1) break
    }
  }
  if (lines.length === 1) {
    const rest = clean.slice(lines[0].length).trim()
    if (rest) lines.push(rest.length > maxChars + 4 ? rest.slice(0, maxChars + 3) + '…' : rest)
  } else if (cur) {
    lines.push(cur)
  }
  return lines
}

function measureLines(lines: string[], fontSize: number): { w: number; h: number; lineH: number } {
  const lineH = fontSize * 1.22
  let maxLen = 0
  for (const l of lines) {
    if (l.length > maxLen) maxLen = l.length
  }
  return { w: maxLen * fontSize * 0.57 + 6, h: lines.length * lineH + 2, lineH }
}

interface PlacedLabel {
  ax: number
  ay: number
  x: number
  y: number
  anchor: 'start' | 'middle' | 'end'
  lines: string[]
  fontSize: number
  lineH: number
  fill: string
  leader?: boolean
  leaderColor?: string
  labelId?: string
  termId?: string
  priority: number
}

function candidateBox(
  x: number,
  y: number,
  anchor: 'start' | 'middle' | 'end',
  w: number,
  h: number,
): BBox {
  const x0 = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x
  const y0 = y - h / 2
  return { x0, y0, x1: x0 + w, y1: y0 + h }
}

function placeLabelCollisionFree(
  ax: number,
  ay: number,
  lines: string[],
  fontSize: number,
  preferCenter: boolean,
  frame: BBox,
  occupied: BBox[],
  markerDots: { x: number; y: number }[],
): { x: number; y: number; anchor: 'start' | 'middle' | 'end'; dist: number } {
  const { w, h } = measureLines(lines, fontSize)
  const minX = frame.x0 + 6
  const maxX = frame.x1 - 6
  const minY = frame.y0 + h / 2 + 4
  const maxY = frame.y1 - h / 2 - 4

  type Cand = { x: number; y: number; anchor: 'start' | 'middle' | 'end'; dist: number }
  const cands: Cand[] = []

  if (preferCenter) {
    cands.push({ x: ax, y: ay, anchor: 'middle', dist: 0 })
    cands.push({ x: ax, y: ay - 14, anchor: 'middle', dist: 14 })
    cands.push({ x: ax, y: ay + 14, anchor: 'middle', dist: 14 })
  }

  // 8-direction ring offsets expanding outward
  const rings = preferCenter ? [22, 38, 56, 78, 104] : [10, 22, 38, 58, 82, 108]
  for (const r of rings) {
    const d = r * 0.72
    cands.push(
      { x: ax + r, y: ay, anchor: 'start', dist: r },
      { x: ax - r, y: ay, anchor: 'end', dist: r },
      { x: ax, y: ay - r * 0.85, anchor: 'middle', dist: r },
      { x: ax, y: ay + r * 0.85, anchor: 'middle', dist: r },
      { x: ax + d, y: ay - d, anchor: 'start', dist: r },
      { x: ax - d, y: ay - d, anchor: 'end', dist: r },
      { x: ax + d, y: ay + d, anchor: 'start', dist: r },
      { x: ax - d, y: ay + d, anchor: 'end', dist: r },
    )
  }

  let best: Cand | null = null
  let bestScore = Infinity

  for (const c of cands) {
    let cx = c.x
    const cy = clamp(c.y, minY, maxY)
    if (c.anchor === 'start') cx = clamp(cx, minX, maxX - w)
    else if (c.anchor === 'end') cx = clamp(cx, minX + w, maxX)
    else cx = clamp(cx, minX + w / 2, maxX - w / 2)

    const box = candidateBox(cx, cy, c.anchor, w, h)
    let collisions = 0
    for (const o of occupied) {
      if (boxesOverlap(box, o, 3)) collisions++
    }
    let dotHits = 0
    for (const pt of markerDots) {
      if (pt.x >= box.x0 - 4 && pt.x <= box.x1 + 4 && pt.y >= box.y0 - 4 && pt.y <= box.y1 + 4) {
        dotHits++
      }
    }
    const clampedShift = Math.hypot(cx - c.x, cy - c.y)
    const score = collisions * 10000 + dotHits * 600 + c.dist * 1.4 + clampedShift * 2
    if (score < bestScore) {
      bestScore = score
      best = { x: cx, y: cy, anchor: c.anchor, dist: Math.hypot(cx - ax, cy - ay) }
      if (collisions === 0 && dotHits === 0 && c.dist <= (preferCenter ? 0 : 12) && clampedShift < 1) {
        break
      }
    }
  }

  const chosen = best ?? { x: clamp(ax, minX + w / 2, maxX - w / 2), y: clamp(ay, minY, maxY), anchor: 'middle' as const, dist: 0 }
  occupied.push(candidateBox(chosen.x, chosen.y, chosen.anchor, w, h))
  return chosen
}

function formatDegree(val: number, posHem: string, negHem: string): string {
  const abs = Math.round(Math.abs(val))
  if (abs === 0) return '0°'
  return `${abs}°${val > 0 ? posHem : negHem}`
}

function chooseGraticuleStep(spanDeg: number): number {
  if (spanDeg <= 10) return 2
  if (spanDeg <= 24) return 5
  if (spanDeg <= 55) return 10
  if (spanDeg <= 110) return 20
  return 30
}

export async function renderGeo(
  fig: GeoFigureInput,
  lang: Lang,
  primaryLang: Lang,
): Promise<string> {
  const spec = (fig.spec ?? {}) as GeoSpec
  const scope = (spec.scope ?? 'world').toLowerCase()
  const useHiRes = scope !== 'world'

  const [d3Geo, topojson, worldAtlasMod] = await Promise.all([
    import('d3-geo'),
    import('topojson-client'),
    useHiRes
      ? import('world-atlas/countries-50m.json')
      : import('world-atlas/countries-110m.json'),
  ])

  const worldAtlas = (worldAtlasMod.default ?? worldAtlasMod) as unknown as Parameters<
    typeof topojson.feature
  >[0] & { objects: { countries: Parameters<typeof topojson.feature>[1] } }

  const countriesFc = topojson.feature(
    worldAtlas,
    worldAtlas.objects.countries,
  ) as unknown as GeoJSON.FeatureCollection<GeoJSON.Geometry, { name?: string }>

  const titleText = fig.title ? resolveText(fig.title, lang, primaryLang).text : ''
  const topPad = titleText ? 38 : 14
  const padL = 32
  const padR = 16
  const padB = 22

  // Build region lookup by 3-digit ISO numeric ID
  const regionByNum = new Map<string, GeoRegion>()
  for (const reg of spec.regions ?? []) {
    const key = normalizeIso(reg.iso ?? reg.code ?? reg.id)
    if (key) regionByNum.set(key, reg)
  }

  const matchedFeatures = countriesFc.features.filter((f) => {
    const fid = String(f.id ?? '').padStart(3, '0')
    return regionByNum.has(fid)
  })

  // Choose projection
  const projName = (spec.projection ?? 'natural-earth').toLowerCase()
  const projection =
    projName === 'mercator'
      ? d3Geo.geoMercator()
      : projName === 'orthographic'
        ? d3Geo.geoOrthographic()
        : projName === 'equirectangular'
          ? d3Geo.geoEquirectangular()
          : d3Geo.geoNaturalEarth1()

  if (spec.center && projName === 'orthographic') {
    projection.rotate([-spec.center[0], -spec.center[1]])
  }

  const mapTop = topPad
  const mapBottom = MAP_HEIGHT - padB
  const mapLeft = padL
  const mapRight = WIDTH - padR
  const extent: [[number, number], [number, number]] = [
    [mapLeft + 6, mapTop + 6],
    [mapRight - 6, mapBottom - 6],
  ]

  // Determine active geographic bounds
  let activeBounds: [number, number, number, number] | null = null
  const mainOf = (f: GeoJSON.Feature) => mainland(f, d3Geo.geoArea, d3Geo.geoBounds)
  const contentBounds = collectGeoBounds(
    matchedFeatures.map(mainOf),
    spec.markers ?? [],
    spec.routes ?? [],
    d3Geo.geoBounds,
  )

  if (spec.bounds) {
    activeBounds = Array.isArray(spec.bounds[0])
      ? [
          (spec.bounds as [[number, number], [number, number]])[0][0],
          (spec.bounds as [[number, number], [number, number]])[0][1],
          (spec.bounds as [[number, number], [number, number]])[1][0],
          (spec.bounds as [[number, number], [number, number]])[1][1],
        ]
      : (spec.bounds as [number, number, number, number])
    projection.fitExtent(extent, boundsToGeoJson(activeBounds))
  } else if (scope === 'custom') {
    if (contentBounds) {
      activeBounds = padGeoBounds(contentBounds, 0.18)
      projection.fitExtent(extent, boundsToGeoJson(activeBounds))
    } else {
      projection.fitExtent(extent, { type: 'Sphere' })
    }
  } else if (scope in SCOPE_BOUNDS) {
    const sb = SCOPE_BOUNDS[scope]
    const labeledCount =
      (spec.regions?.length ?? 0) + (spec.markers?.length ?? 0) + (spec.routes?.length ?? 0)
    // Auto-zoom regional clusters inside a continent scope (e.g. a country + its neighbors)
    // while preserving 1-country locator maps or explicit fit="scope".
    if (spec.fit !== 'scope' && contentBounds && labeledCount >= 3) {
      const cLon = contentBounds[2] - contentBounds[0]
      const cLat = contentBounds[3] - contentBounds[1]
      const sLon = sb[2] - sb[0]
      const sLat = sb[3] - sb[1]
      if (cLon < sLon * 0.48 && cLat < sLat * 0.48) {
        activeBounds = padGeoBounds(contentBounds, 0.14)
        projection.fitExtent(extent, boundsToGeoJson(activeBounds))
      } else {
        activeBounds = sb
        projection.fitExtent(extent, boundsToGeoJson(sb))
      }
    } else {
      activeBounds = sb
      projection.fitExtent(extent, boundsToGeoJson(sb))
    }
  } else {
    projection.fitExtent(extent, { type: 'Sphere' })
  }

  const pathGen = d3Geo.geoPath(projection)
  const parts: string[] = []

  // Build compact legend items when multiple roles/tones appear
  interface LegendItem {
    kind: 'box' | 'line' | 'dot'
    fill: string
    stroke: string
    dashed?: boolean
    label: string
  }
  const legendItems: LegendItem[] = []
  if (spec.legend !== false) {
    const toneLabels = new Map<string, { tone: ToneStyle; names: string[] }>()
    for (const reg of spec.regions ?? []) {
      const key = reg.tone || 'focus'
      const lbl = resolveMaybeLabel(reg.label, reg.label_id ?? reg.id, fig.labels, lang, primaryLang)
      const shortName = lbl ? lbl.replace(/\s*\([^)]*\)\s*$/, '').trim() : reg.id
      if (!toneLabels.has(key)) {
        toneLabels.set(key, { tone: resolveTone(key), names: [] })
      }
      const bucket = toneLabels.get(key)!
      if (shortName && !bucket.names.includes(shortName)) bucket.names.push(shortName)
    }
    const meanings = typeof spec.legend === 'object' ? spec.legend : {}
    if (toneLabels.size >= 2 || Object.keys(meanings).length > 0) {
      for (const [tone, info] of toneLabels) {
        const meaning = meanings[tone] ? resolveText(meanings[tone], lang, primaryLang).text : ''
        const summary = meaning
          ? meaning
          : info.names.length <= 2
            ? info.names.join(', ')
            : `${info.names.slice(0, 2).join(', ')} +${info.names.length - 2}`
        legendItems.push({ kind: 'box', fill: info.tone.fill, stroke: info.tone.stroke, label: summary })
      }
    }
    const routeBuckets = new Map<string, { tone: ToneStyle; dashed?: boolean; names: string[] }>()
    for (const rt of spec.routes ?? []) {
      const key = `${rt.tone ?? 'focus'}:${rt.dashed ? 'd' : 's'}`
      if (!routeBuckets.has(key)) {
        routeBuckets.set(key, { tone: resolveTone(rt.tone ?? 'focus'), dashed: rt.dashed, names: [] })
      }
      const lbl = resolveMaybeLabel(rt.label, rt.label_id ?? rt.id, fig.labels, lang, primaryLang)
      const b = routeBuckets.get(key)!
      if (lbl && !b.names.includes(lbl)) b.names.push(lbl)
    }
    for (const [, info] of routeBuckets) {
      const summary =
        info.names.length === 0
          ? lang === 'fr'
            ? 'Trajet'
            : 'Route'
          : info.names.length <= 2
            ? info.names.join(', ')
            : `${info.names.slice(0, 2).join(', ')} +${info.names.length - 2}`
      legendItems.push({
        kind: 'line',
        fill: 'none',
        stroke: info.tone.stroke,
        dashed: info.dashed,
        label: summary,
      })
    }
  }

  const legendH = legendItems.length > 0 ? 30 : 0
  const totalHeight = MAP_HEIGHT + legendH

  const mapW = mapRight - mapLeft
  const mapH = mapBottom - mapTop

  parts.push(
    `<defs>` +
      `<clipPath id="carrel-geo-clip"><rect x="${mapLeft}" y="${mapTop}" width="${mapW}" height="${mapH}" rx="6"/></clipPath>` +
      `<marker id="carrel-geo-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">` +
      `<path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="context-stroke"/>` +
      `</marker>` +
      `</defs>`,
  )

  if (titleText) {
    parts.push(
      `<text x="${WIDTH / 2}" y="24" text-anchor="middle" fill="var(--diag-ink, #18181b)" font-size="15" font-weight="600" font-family="var(--diag-font-sans, system-ui, sans-serif)">${escapeXml(titleText)}</text>`,
    )
  }

  // Ocean backdrop fills entire clipped map viewport so regional zooms show crisp water tint
  const oceanFill = 'color-mix(in srgb, var(--diag-cat-1, #2563eb) 7%, var(--diag-surface, #fafafa))'
  parts.push('<g clip-path="url(#carrel-geo-clip)">')
  parts.push(`<rect x="${mapLeft}" y="${mapTop}" width="${mapW}" height="${mapH}" fill="${oceanFill}"/>`)

  const sphereD = pathGen({ type: 'Sphere' })
  if (sphereD && scope === 'world') {
    parts.push(
      `<path d="${sphereD}" fill="${oceanFill}" stroke="var(--diag-rule-strong, #d4d4d8)" stroke-width="1"/>`,
    )
  }

  // Subtle graticule lines
  const showGraticule = spec.graticule !== false
  const spanDeg = activeBounds
    ? Math.max(activeBounds[2] - activeBounds[0], activeBounds[3] - activeBounds[1])
    : 180
  const gratStep = chooseGraticuleStep(spanDeg)
  if (showGraticule) {
    const grat = d3Geo.geoGraticule().step([gratStep, gratStep])()
    const gratD = pathGen(grat)
    if (gratD) {
      parts.push(
        `<path d="${gratD}" fill="none" stroke="var(--diag-rule-strong, #d4d4d8)" stroke-opacity="0.45" stroke-width="0.6" stroke-dasharray="2 3"/>`,
      )
    }
  }

  // Base countries first, then shaded focus regions on top so colored borders stay crisp
  const shadedParts: string[] = []
  const pendingRegionLabels: {
    cx: number
    cy: number
    area: number
    text: string
    labelId: string
    termId?: string
    isFocus: boolean
  }[] = []

  for (const feat of countriesFc.features) {
    const fid = String(feat.id ?? '').padStart(3, '0')
    const reg = regionByNum.get(fid)
    // Cull off-screen unshaded countries so regional 50m SVGs stay lightweight (~50 KB, not ~1.7 MB)
    if (!reg && scope !== 'world') {
      const [[bx0, by0], [bx1, by1]] = pathGen.bounds(feat)
      if (
        !Number.isFinite(bx0) ||
        bx1 < mapLeft - 30 ||
        bx0 > mapRight + 30 ||
        by1 < mapTop - 30 ||
        by0 > mapBottom + 30
      ) {
        continue
      }
    }
    const d = pathGen(feat)
    if (!d) continue

    if (reg) {
      const tone = resolveTone(reg.tone)
      const isFocus = reg.tone === 'focus' || reg.tone === 'accent'
      const attrs: string[] = [
        `d="${d}"`,
        `fill="${tone.fill}"`,
        `stroke="${tone.stroke}"`,
        `stroke-width="${isFocus ? '1.8' : '1.2'}"`,
        `data-region="${escapeXml(reg.id)}"`,
      ]
      const termId = reg.term ?? fig.terms?.[reg.id]
      if (termId) attrs.push(`data-term="${escapeXml(termId)}"`)
      shadedParts.push(`<path ${attrs.join(' ')}/>`)

      const labelId = reg.label_id ?? reg.id
      const labelText = resolveMaybeLabel(reg.label, labelId, fig.labels, lang, primaryLang)
      if (labelText) {
        const main = mainOf(feat)
        const [cx, cy] = pathGen.centroid(main)
        const area = pathGen.area(main)
        if (Number.isFinite(cx) && Number.isFinite(cy)) {
          pendingRegionLabels.push({ cx, cy, area, text: labelText, labelId, termId, isFocus })
        }
      }
    } else {
      parts.push(
        `<path d="${d}" fill="var(--diag-bg, #ffffff)" fill-opacity="0.72" stroke="var(--diag-rule-strong, #d4d4d8)" stroke-width="0.65"/>`,
      )
    }
  }
  parts.push(...shadedParts)

  // Great-circle routes with arrowheads
  const pendingRouteLabels: {
    mx: number
    my: number
    text: string
    color: string
    labelId?: string
  }[] = []

  for (const route of spec.routes ?? []) {
    const coords: [number, number][] =
      route.points && route.points.length >= 2
        ? route.points
        : route.from && route.to
          ? [route.from, route.to]
          : []
    if (coords.length < 2) continue
    const lineFeature: GeoJSON.LineString = { type: 'LineString', coordinates: coords }
    const d = pathGen(lineFeature)
    if (!d) continue
    const tone = resolveTone(route.tone ?? 'focus')
    const dash = route.dashed ? ' stroke-dasharray="5 4"' : ''
    parts.push(
      `<path d="${d}" fill="none" stroke="${tone.stroke}" stroke-width="2" stroke-linecap="round"${dash} marker-end="url(#carrel-geo-arrow)"/>`,
    )

    const labelId = route.label_id ?? route.id
    const labelText = resolveMaybeLabel(route.label, labelId, fig.labels, lang, primaryLang)
    if (labelText) {
      const [mx, my] = pathGen.centroid(lineFeature)
      if (Number.isFinite(mx) && Number.isFinite(my)) {
        pendingRouteLabels.push({ mx, my, text: labelText, color: tone.stroke, labelId })
      }
    }
  }

  // Markers (dots drawn before labels so labels never get covered by dots)
  const markerDots: { x: number; y: number }[] = []
  const pendingMarkerLabels: {
    x: number
    y: number
    text: string
    color: string
    labelId?: string
    termId?: string
  }[] = []

  for (const mk of spec.markers ?? []) {
    const lon = mk.coords ? mk.coords[0] : mk.lon
    const lat = mk.coords ? mk.coords[1] : mk.lat
    if (lon == null || lat == null) continue
    // A globe shows one hemisphere; the projection still places the far side.
    if (projName === 'orthographic') {
      const [spin, tilt] = projection.rotate()
      if (d3Geo.geoDistance([lon, lat], [-spin, -tilt]) > Math.PI / 2) continue
    }
    const pt = projection([lon, lat])
    if (!pt || !Number.isFinite(pt[0]) || !Number.isFinite(pt[1])) continue
    const [x, y] = pt
    markerDots.push({ x, y })
    const tone = resolveTone(mk.tone ?? 'focus')
    const termId = mk.term ?? (mk.id ? fig.terms?.[mk.id] : undefined)
    const gAttrs: string[] = []
    if (mk.id) gAttrs.push(`data-region="${escapeXml(mk.id)}"`)
    if (termId) gAttrs.push(`data-term="${escapeXml(termId)}"`)

    parts.push(
      `<g${gAttrs.length ? ' ' + gAttrs.join(' ') : ''}>` +
        `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="4.2" fill="${tone.stroke}" stroke="var(--diag-bg, #ffffff)" stroke-width="1.6"/>` +
        `</g>`,
    )

    const labelId = mk.label_id ?? mk.id
    const labelText = resolveMaybeLabel(mk.label, labelId, fig.labels, lang, primaryLang)
    if (labelText) {
      pendingMarkerLabels.push({ x, y, text: labelText, color: tone.stroke, labelId, termId })
    }
  }

  // Collision-free label placement (largest/focus regions -> smaller regions -> markers -> routes)
  const frame: BBox = { x0: mapLeft, y0: mapTop, x1: mapRight, y1: mapBottom }
  const occupied: BBox[] = [
    // Reserve top-right corner for the subtle North arrow badge
    { x0: mapRight - 28, y0: mapTop + 4, x1: mapRight - 4, y1: mapTop + 34 },
  ]
  const placed: PlacedLabel[] = []

  // Sort regions: focus first, then larger projected area first so big neighbors hold their center
  pendingRegionLabels.sort((a, b) => {
    if (a.isFocus !== b.isFocus) return a.isFocus ? -1 : 1
    return b.area - a.area
  })

  for (const rl of pendingRegionLabels) {
    const fontSize = rl.isFocus ? 11.5 : 10.5
    const lines = wrapLabel(rl.text, 20)
    const { lineH } = measureLines(lines, fontSize)
    // Tiny countries (< 450 px^2) prefer offset + leader line instead of covering their whole polygon
    const preferCenter = rl.area >= 450
    const pos = placeLabelCollisionFree(rl.cx, rl.cy, lines, fontSize, preferCenter, frame, occupied, markerDots)
    placed.push({
      ax: rl.cx,
      ay: rl.cy,
      x: pos.x,
      y: pos.y,
      anchor: pos.anchor,
      lines,
      fontSize,
      lineH,
      fill: 'var(--diag-ink, #18181b)',
      leader: pos.dist > 18,
      leaderColor: 'var(--diag-muted, #67676f)',
      labelId: rl.labelId,
      termId: rl.termId,
      priority: 1,
    })
  }

  for (const ml of pendingMarkerLabels) {
    const fontSize = 10.5
    const lines = wrapLabel(ml.text, 22)
    const { lineH } = measureLines(lines, fontSize)
    const pos = placeLabelCollisionFree(ml.x, ml.y, lines, fontSize, false, frame, occupied, markerDots)
    placed.push({
      ax: ml.x,
      ay: ml.y,
      x: pos.x,
      y: pos.y,
      anchor: pos.anchor,
      lines,
      fontSize,
      lineH,
      fill: 'var(--diag-ink, #18181b)',
      leader: pos.dist > 15,
      leaderColor: ml.color,
      labelId: ml.labelId,
      termId: ml.termId,
      priority: 2,
    })
  }

  for (const rtl of pendingRouteLabels) {
    const fontSize = 10
    const lines = wrapLabel(rtl.text, 18)
    const { lineH } = measureLines(lines, fontSize)
    const pos = placeLabelCollisionFree(rtl.mx, rtl.my, lines, fontSize, false, frame, occupied, markerDots)
    placed.push({
      ax: rtl.mx,
      ay: rtl.my,
      x: pos.x,
      y: pos.y,
      anchor: pos.anchor,
      lines,
      fontSize,
      lineH,
      fill: rtl.color,
      leader: pos.dist > 18,
      leaderColor: rtl.color,
      labelId: rtl.labelId,
      priority: 3,
    })
  }

  // Draw leader lines first, then crisp haloed text labels on top
  for (const p of placed) {
    if (p.leader) {
      const lx = p.anchor === 'start' ? p.x - 3 : p.anchor === 'end' ? p.x + 3 : p.x
      parts.push(
        `<line x1="${p.ax.toFixed(1)}" y1="${p.ay.toFixed(1)}" x2="${lx.toFixed(1)}" y2="${p.y.toFixed(1)}" stroke="${p.leaderColor ?? 'var(--diag-muted, #67676f)'}" stroke-width="1" stroke-opacity="0.75"/>`,
      )
    }
  }

  for (const p of placed) {
    const attrs: string[] = [
      `x="${p.x.toFixed(1)}"`,
      `y="${(p.y - ((p.lines.length - 1) * p.lineH) / 2).toFixed(1)}"`,
      `text-anchor="${p.anchor}"`,
      'dominant-baseline="central"',
      `fill="${p.fill}"`,
      `font-size="${p.fontSize}"`,
      'font-weight="600"',
      'font-family="var(--diag-font-sans, system-ui, sans-serif)"',
      'paint-order="stroke"',
      'stroke="var(--diag-bg, #ffffff)"',
      'stroke-width="3.4"',
      'stroke-linejoin="round"',
    ]
    if (p.labelId) attrs.push(`data-label-id="${escapeXml(p.labelId)}"`)
    if (p.termId) attrs.push(`data-term="${escapeXml(p.termId)}"`)

    if (p.lines.length === 1) {
      parts.push(`<text ${attrs.join(' ')}>${escapeXml(p.lines[0])}</text>`)
    } else {
      const tspans = p.lines
        .map((ln, idx) =>
          idx === 0
            ? escapeXml(ln)
            : `<tspan x="${p.x.toFixed(1)}" dy="${p.lineH.toFixed(1)}">${escapeXml(ln)}</tspan>`,
        )
        .join('')
      parts.push(`<text ${attrs.join(' ')}>${tspans}</text>`)
    }
  }

  // Subtle North indicator inside top-right corner of the map frame
  const nx = mapRight - 16
  const ny = mapTop + 21
  parts.push(
    `<g opacity="0.75">` +
      `<path d="M ${nx} ${ny - 10} L ${nx + 4} ${ny + 2} L ${nx} ${ny - 1} L ${nx - 4} ${ny + 2} Z" fill="var(--diag-ink-2, #3f3f46)"/>` +
      `<text x="${nx}" y="${ny + 11}" text-anchor="middle" font-size="9" font-weight="700" font-family="var(--diag-font-sans, system-ui, sans-serif)" fill="var(--diag-ink-2, #3f3f46)">N</text>` +
      `</g>`,
  )

  parts.push('</g>') // close clip-path

  // Crisp map viewport border
  parts.push(
    `<rect x="${mapLeft}" y="${mapTop}" width="${mapW}" height="${mapH}" rx="6" fill="none" stroke="var(--diag-rule-strong, #d4d4d8)" stroke-width="1"/>`,
  )

  // Graticule degree ticks along left & bottom edges (when projection is regional/non-orthographic)
  if (showGraticule && activeBounds && projName !== 'orthographic') {
    const [bMinLon, bMinLat, bMaxLon, bMaxLat] = activeBounds
    const midLon = (bMinLon + bMaxLon) / 2
    const midLat = (bMinLat + bMaxLat) / 2
    const startLat = Math.ceil(bMinLat / gratStep) * gratStep
    let lastY = -999
    for (let lat = startLat; lat <= bMaxLat; lat += gratStep) {
      const pt = projection([midLon, lat])
      if (!pt || pt[1] < mapTop + 10 || pt[1] > mapBottom - 10 || Math.abs(pt[1] - lastY) < 22) continue
      lastY = pt[1]
      parts.push(
        `<text x="${mapLeft - 5}" y="${(pt[1] + 3).toFixed(1)}" text-anchor="end" font-size="9.5" fill="var(--diag-muted, #67676f)" font-family="var(--diag-font-sans, system-ui, sans-serif)">${formatDegree(lat, 'N', 'S')}</text>`,
      )
    }
    const startLon = Math.ceil(bMinLon / gratStep) * gratStep
    let lastX = -999
    for (let lon = startLon; lon <= bMaxLon; lon += gratStep) {
      const pt = projection([lon, midLat])
      if (!pt || pt[0] < mapLeft + 18 || pt[0] > mapRight - 18 || Math.abs(pt[0] - lastX) < 38) continue
      lastX = pt[0]
      parts.push(
        `<text x="${pt[0].toFixed(1)}" y="${mapBottom + 13}" text-anchor="middle" font-size="9.5" fill="var(--diag-muted, #67676f)" font-family="var(--diag-font-sans, system-ui, sans-serif)">${formatDegree(lon, 'E', 'W')}</text>`,
      )
    }
  }

  // Compact auto-legend bar
  if (legendItems.length > 0) {
    const ly = MAP_HEIGHT + 16
    let lx = mapLeft
    parts.push('<g class="carrel-legend">')
    for (const item of legendItems) {
      const itemW = item.label.length * 6.4 + 34
      if (lx + itemW > WIDTH - padR) break
      if (item.kind === 'box') {
        parts.push(
          `<rect x="${lx.toFixed(1)}" y="${(ly - 10).toFixed(1)}" width="12" height="12" rx="2.5" fill="${item.fill}" stroke="${item.stroke}" stroke-width="1.4"/>`,
        )
      } else {
        const dash = item.dashed ? ' stroke-dasharray="4 3"' : ''
        parts.push(
          `<line x1="${lx.toFixed(1)}" y1="${(ly - 4).toFixed(1)}" x2="${(lx + 14).toFixed(1)}" y2="${(ly - 4).toFixed(1)}" stroke="${item.stroke}" stroke-width="2"${dash}/>`,
        )
      }
      parts.push(
        `<text x="${(lx + 18).toFixed(1)}" y="${ly.toFixed(1)}" font-size="11" font-weight="500" fill="var(--diag-ink-2, #3f3f46)" font-family="var(--diag-font-sans, system-ui, sans-serif)">${escapeXml(item.label)}</text>`,
      )
      lx += itemW
    }
    parts.push('</g>')
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${totalHeight}" data-carrel-engine="geo" data-carrel-theme="adaptive">${parts.join('')}</svg>`
}
