import { MACOS_CALENDAR_ID, type ScheduleSource } from '@/lib/schedule-types'

/** Calendars that refresh on the interval: subscriptions, and the Mac calendar once added. */
export function syncingCalendars(sources: ScheduleSource[]): ScheduleSource[] {
  return sources.filter((source) => Boolean(source.url) || source.id === MACOS_CALENDAR_ID)
}

/** When the oldest synced calendar should be read again, or null when nothing is synced. */
export function nextSubscriptionSync(sources: ScheduleSource[], syncMinutes: number): number | null {
  const rows = syncingCalendars(sources)
  if (rows.length === 0 || syncMinutes <= 0) return null
  const oldest = Math.min(...rows.map((source) => Date.parse(source.refreshedAt ?? '') || 0))
  return oldest + syncMinutes * 60_000
}

/** `m:ss`, or `h:mm:ss` once an hour remains. */
export function formatSyncCountdown(remainingMs: number): string {
  const total = Math.max(0, Math.ceil(remainingMs / 1000))
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const seconds = total % 60
  if (hours > 0) return `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
  return `${minutes}:${String(seconds).padStart(2, '0')}`
}
