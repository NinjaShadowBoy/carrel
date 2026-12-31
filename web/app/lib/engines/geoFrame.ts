// What part of the world a map shows.
import type { GeoMarker, GeoRoute } from './geo'

export function boundsToGeoJson(b: [number, number, number, number]): GeoJSON.MultiPoint {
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

export function clamp(v: number, lo: number, hi: number): number {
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

export function collectGeoBounds(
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

export function padGeoBounds(b: [number, number, number, number], padFrac: number): [number, number, number, number] {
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
