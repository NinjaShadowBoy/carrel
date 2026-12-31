import { geoArea, geoBounds } from 'd3-geo'
import { describe, expect, it } from 'vitest'
import { mainland } from '../app/lib/engines/geoFrame'

const box = (lon: number, lat: number, size: number) =>
  [[[lon, lat], [lon, lat + size], [lon + size, lat + size], [lon + size, lat], [lon, lat]]]

describe('mainland', () => {
  it('drops distant islands and keeps near ones', () => {
    const france = {
      type: 'Feature',
      properties: {},
      geometry: { type: 'MultiPolygon', coordinates: [box(-53, 3, 2), box(-1, 43, 7), box(9, 41, 1)] },
    } as GeoJSON.Feature
    const main = mainland(france, geoArea, geoBounds)
    expect((main.geometry as GeoJSON.MultiPolygon).coordinates).toHaveLength(2)
    expect(geoBounds(main)[0][0]).toBeGreaterThan(-2)
  })
})
