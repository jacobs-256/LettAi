import { describe, expect, it } from 'vitest'
import { multiDayRange, weekSpanLayout } from './calendar-span'

const at = (year: number, month: number, day: number, hour = 0, minute = 0) => new Date(year, month, day, hour, minute).toISOString()

describe('multi-day bars', () => {
  const week = Array.from({ length: 7 }, (_, index) => new Date(2026, 11, 20 + index))

  it('draws one bar from the first day through the last, exclusive of the end midnight', () => {
    // 20–25 December, stored as local midnight on the 20th through midnight on the 26th.
    const segments = weekSpanLayout([{ id: 'new', startAt: at(2026, 11, 20), endAt: at(2026, 11, 26) }], week)
    expect(segments).toEqual([{ id: 'new', startCol: 0, endCol: 5, lane: 0 }])
  })

  it('leaves a single day in the cell', () => {
    expect(multiDayRange(at(2026, 11, 7), at(2026, 11, 8))).toBeNull()
    expect(weekSpanLayout([{ id: 'snow', startAt: at(2026, 11, 7), endAt: at(2026, 11, 8) }], week)).toEqual([])
  })

  it('clips a bar to the week and continues it on the next week', () => {
    const event = { id: 'rest', startAt: at(2026, 11, 31), endAt: at(2027, 0, 4) }
    const first = Array.from({ length: 7 }, (_, index) => new Date(2026, 11, 27 + index))
    const second = Array.from({ length: 7 }, (_, index) => new Date(2027, 0, 3 + index))
    expect(weekSpanLayout([event], first)).toEqual([{ id: 'rest', startCol: 4, endCol: 6, lane: 0 }])
    expect(weekSpanLayout([event], second)).toEqual([{ id: 'rest', startCol: 0, endCol: 0, lane: 0 }])
  })

  it('stacks overlapping bars and reuses a free lane', () => {
    const segments = weekSpanLayout([
      { id: 'long', startAt: at(2026, 11, 20), endAt: at(2026, 11, 24) },
      { id: 'overlap', startAt: at(2026, 11, 21), endAt: at(2026, 11, 23) },
      { id: 'after', startAt: at(2026, 11, 24), endAt: at(2026, 11, 26) },
    ], week)
    expect(segments.find((segment) => segment.id === 'long')).toMatchObject({ startCol: 0, endCol: 3, lane: 0 })
    expect(segments.find((segment) => segment.id === 'overlap')).toMatchObject({ startCol: 1, endCol: 2, lane: 1 })
    expect(segments.find((segment) => segment.id === 'after')).toMatchObject({ startCol: 4, endCol: 5, lane: 0 })
  })

  it('counts a timed event that crosses midnight as two days', () => {
    const range = multiDayRange(at(2026, 11, 20, 22), at(2026, 11, 21, 1))
    expect(range?.start).toEqual(new Date(2026, 11, 20))
    expect(range?.end).toEqual(new Date(2026, 11, 22))
  })
})
