import { describe, expect, it } from 'vitest'
import type { ScheduleEvent, ScheduleSource } from '@/lib/schedule-types'
import { scheduleWhen, visibleTodayEvents } from './today-events'

const source = (id: string, visible = true): ScheduleSource => ({
  id, name: id, color: '#2563eb', url: null, refreshedAt: null, error: null, visible,
})

const event = (patch: Partial<ScheduleEvent> & Pick<ScheduleEvent, 'id' | 'startAt'>): ScheduleEvent => ({
  sourceId: 'local',
  title: patch.id,
  location: null,
  endAt: new Date(Date.parse(patch.startAt) + 3_600_000).toISOString(),
  allDay: false,
  kind: 'event' as const,
  url: null,
  notes: null,
  manual: true,
  color: '#2563eb',
  ...patch,
})

describe('visibleTodayEvents', () => {
  it('drops hidden calendars and puts all-day events first', () => {
    const events = visibleTodayEvents([
      event({ id: 'later', startAt: '2026-12-18T15:00:00.000Z' }),
      event({ id: 'hidden', sourceId: 'secret', startAt: '2026-12-18T08:00:00.000Z' }),
      event({ id: 'day', startAt: '2026-12-18T00:00:00.000Z', allDay: true }),
      event({ id: 'early', startAt: '2026-12-18T09:00:00.000Z' }),
    ], [source('local'), source('secret', false)])
    expect(events.map((item) => item.id)).toEqual(['day', 'early', 'later'])
  })
})

describe('scheduleWhen', () => {
  const now = Date.parse('2026-12-18T10:30:00.000Z')

  it('marks an event that has ended, one in progress, and one still ahead', () => {
    expect(scheduleWhen(event({ id: 'done', startAt: '2026-12-18T08:00:00.000Z', endAt: '2026-12-18T09:00:00.000Z' }), now)).toBe('past')
    expect(scheduleWhen(event({ id: 'live', startAt: '2026-12-18T10:00:00.000Z', endAt: '2026-12-18T11:00:00.000Z' }), now)).toBe('now')
    expect(scheduleWhen(event({ id: 'next', startAt: '2026-12-18T12:00:00.000Z' }), now)).toBe('later')
    expect(scheduleWhen(event({ id: 'day', startAt: '2026-12-18T00:00:00.000Z', allDay: true }), now)).toBe('later')
  })
})
