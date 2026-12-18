import { useEffect, useRef } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import type { LettaiClient } from '@/lib/lettai-client'
import { MACOS_CALENDAR_ID, type ScheduleSource } from '@/lib/schedule-types'

/** Calendars that refresh on the interval: subscriptions, and the Mac calendar once added. */
export function syncingCalendars(sources: ScheduleSource[]): ScheduleSource[] {
  return sources.filter((source) => Boolean(source.url) || source.id === MACOS_CALENDAR_ID)
}

/** When the oldest synced calendar should be read again, or null when nothing is synced. */
export function nextSubscriptionSync(sources: ScheduleSource[], syncMinutes: number, now = Date.now()): number | null {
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

/**
 * While the app is open, refresh subscriptions and the Mac calendar on the
 * saved interval. The calendar page does not have to stay open.
 */
export function CalendarSync({ client }: { client: LettaiClient }) {
  const queryClient = useQueryClient()
  const probe = useQuery({
    queryKey: ['schedules', 'sync'],
    queryFn: () => {
      const start = new Date()
      return client.schedulesWindow({ start: start.toISOString(), end: new Date(start.getTime() + 60_000).toISOString() })
    },
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  })
  const sources = probe.data?.sources ?? []
  const syncMinutes = probe.data?.syncMinutes ?? 30
  const rows = syncingCalendars(sources)
  const rowsRef = useRef(rows)
  rowsRef.current = rows
  const subscriptionKey = rows.map((source) => source.id).join('\n')

  useEffect(() => {
    const initial = rowsRef.current
    if (initial.length === 0) return
    let stopped = false
    let timer = 0
    const run = () => {
      const current = rowsRef.current
      if (stopped || current.length === 0) return
      const jobs = [
        ...current.filter((source) => source.url).map((source) => client.schedulesRefresh(source.id).catch(() => undefined)),
        ...(current.some((source) => source.id === MACOS_CALENDAR_ID) ? [client.schedulesImportMacos().catch(() => undefined)] : []),
      ]
      void Promise.all(jobs).finally(() => {
        if (stopped) return
        void queryClient.invalidateQueries({ queryKey: ['schedules'] })
        timer = window.setTimeout(run, syncMinutes * 60_000)
      })
    }
    const oldest = Math.min(...initial.map((source) => Date.parse(source.refreshedAt ?? '') || 0))
    timer = window.setTimeout(run, Math.max(0, oldest + syncMinutes * 60_000 - Date.now()))
    return () => {
      stopped = true
      window.clearTimeout(timer)
    }
  }, [client, queryClient, subscriptionKey, syncMinutes])

  return null
}
