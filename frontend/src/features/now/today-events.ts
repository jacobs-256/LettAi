import type { ScheduleEvent, ScheduleSource } from '@/lib/schedule-types'

/** How many of today's events the greeting row shows before "N more". */
export const TODAY_SCHEDULE_LIMIT = 5

export type ScheduleWhen = 'past' | 'now' | 'later'

/** Visible calendars only, all-day first, then by start time. */
export function visibleTodayEvents(events: ScheduleEvent[], sources: ScheduleSource[]): ScheduleEvent[] {
  const visible = new Set(sources.filter((source) => source.visible !== false).map((source) => source.id))
  return events.filter((event) => visible.has(event.sourceId)).sort((a, b) => {
    if (a.allDay !== b.allDay) return a.allDay ? -1 : 1
    const start = Date.parse(a.startAt) - Date.parse(b.startAt)
    if (start !== 0) return start
    return a.title.localeCompare(b.title)
  })
}

/** Where a timed event sits relative to `now`. All-day events stay with what is still ahead. */
export function scheduleWhen(event: ScheduleEvent, now: number): ScheduleWhen {
  if (event.allDay) return 'later'
  const start = Date.parse(event.startAt)
  const end = Date.parse(event.endAt)
  if (Number.isFinite(end) && end <= now) return 'past'
  if (Number.isFinite(start) && start <= now) return 'now'
  return 'later'
}
