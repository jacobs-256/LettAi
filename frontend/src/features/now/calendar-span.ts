/**
 * Multi-day events in the week and month grids. One event becomes one bar per
 * week it touches, clipped to that week's columns.
 */

export type SpanSegment = {
  id: string
  /** First column of this week, 0–6. */
  startCol: number
  /** Last column of this week, inclusive. */
  endCol: number
  lane: number
}

function dayStart(date: Date) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate())
}

function addDays(date: Date, days: number) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days)
}

/**
 * Local days an event occupies, as `[start, end)` midnights. A single day, or a
 * range that does not parse, is null so the cell keeps its own line.
 */
export function multiDayRange(startAt: string, endAt: string): { start: Date, end: Date } | null {
  const startMs = Date.parse(startAt)
  const endMs = Date.parse(endAt)
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs) || endMs <= startMs) return null
  const start = dayStart(new Date(startMs))
  const endMidnight = dayStart(new Date(endMs))
  // An end exactly at midnight does not include that day.
  const end = endMidnight.getTime() === endMs ? endMidnight : addDays(endMidnight, 1)
  if (end.getTime() <= addDays(start, 1).getTime()) return null
  return { start, end }
}

/** Bars for one week. Columns follow `week`, which is seven local days. */
export function weekSpanLayout(
  events: { id: string, startAt: string, endAt: string }[],
  week: Date[],
): SpanSegment[] {
  if (week.length !== 7) return []
  const first = dayStart(week[0])
  const days = Array.from({ length: 7 }, (_, index) => addDays(first, index).getTime())
  const placed: SpanSegment[] = []
  for (const event of events) {
    const range = multiDayRange(event.startAt, event.endAt)
    if (!range) continue
    const startCol = days.findIndex((day) => day >= range.start.getTime())
    let endCol = 6
    while (endCol >= 0 && days[endCol] >= range.end.getTime()) endCol -= 1
    if (startCol < 0 || startCol > endCol) continue
    placed.push({ id: event.id, startCol, endCol, lane: 0 })
  }
  placed.sort((a, b) => a.startCol - b.startCol || b.endCol - a.endCol || (a.id < b.id ? -1 : 1))
  const laneEnds: number[] = []
  for (const segment of placed) {
    let lane = laneEnds.findIndex((endCol) => endCol < segment.startCol)
    if (lane < 0) {
      lane = laneEnds.length
      laneEnds.push(segment.endCol)
    } else {
      laneEnds[lane] = segment.endCol
    }
    segment.lane = lane
  }
  return placed
}
