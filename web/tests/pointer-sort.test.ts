import { describe, expect, it } from 'vitest'
import {
  arrayMove,
  clampIndent,
  computeGridTarget,
  computeIndent,
  computeInsertIndex,
  computeVerticalTarget,
} from '../app/composables/usePointerSort'

describe('usePointerSort geometry helpers', () => {
  it('moves items without mutating the source array', () => {
    const src = ['a', 'b', 'c', 'd']
    expect(arrayMove(src, 0, 2)).toEqual(['b', 'c', 'a', 'd'])
    expect(arrayMove(src, 3, 1)).toEqual(['a', 'd', 'b', 'c'])
    expect(arrayMove(src, 1, 1)).toEqual(['a', 'b', 'c', 'd'])
    expect(arrayMove(src, -1, 2)).toEqual(['a', 'b', 'c', 'd'])
    expect(src).toEqual(['a', 'b', 'c', 'd'])
  })

  it('clamps and snaps horizontal indentation levels', () => {
    expect(clampIndent(-3)).toBe(0)
    expect(clampIndent(2.6)).toBe(3)
    expect(clampIndent(9, 6)).toBe(6)
    expect(clampIndent(Number.NaN)).toBe(0)

    expect(computeIndent(100, 140, 1, 20, 6)).toBe(3)
    expect(computeIndent(100, 79, 1, 20, 6)).toBe(0)
    expect(computeIndent(100, 20, 1, 20, 6)).toBe(0)
    expect(computeIndent(100, 500, 2, 20, 6)).toBe(6)
  })

  it('computes vertical insertion slots using item midpoints', () => {
    const rows = [
      { top: 0, height: 40 },
      { top: 48, height: 40 },
      { top: 96, height: 40 },
    ]
    expect(computeInsertIndex(-10, rows)).toBe(0)
    expect(computeInsertIndex(19, rows)).toBe(0)
    expect(computeInsertIndex(21, rows)).toBe(1)
    expect(computeInsertIndex(67, rows)).toBe(1)
    expect(computeInsertIndex(69, rows)).toBe(2)
    expect(computeInsertIndex(120, rows)).toBe(3)
  })

  it('computes vertical reorder targets when dragging up or down', () => {
    const rows = [
      { top: 0, height: 40 },
      { top: 48, height: 40 },
      { top: 96, height: 40 },
    ]
    expect(computeVerticalTarget(120, rows, 0)).toBe(2)
    expect(computeVerticalTarget(72, rows, 0)).toBe(1)
    expect(computeVerticalTarget(30, rows, 0)).toBe(0)
    expect(computeVerticalTarget(10, rows, 2)).toBe(0)
    expect(computeVerticalTarget(55, rows, 2)).toBe(1)
    expect(computeVerticalTarget(130, rows, 2)).toBe(2)
  })

  it('computes 2D grid reorder targets by hit rect then nearest center', () => {
    const grid = [
      { left: 0, top: 0, width: 100, height: 100 },
      { left: 110, top: 0, width: 100, height: 100 },
      { left: 0, top: 110, width: 100, height: 100 },
      { left: 110, top: 110, width: 100, height: 100 },
    ]
    expect(computeGridTarget(150, 50, grid, 0)).toBe(1)
    expect(computeGridTarget(150, 150, grid, 0)).toBe(3)
    expect(computeGridTarget(20, 200, grid, 1)).toBe(2)
    // Gap between cells snaps to closest center.
    expect(computeGridTarget(104, 140, grid, 0)).toBe(2)
  })
})
