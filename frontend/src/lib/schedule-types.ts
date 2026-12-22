export type ScheduleSource = {
  id: string
  name: string
  color: string
  url: string | null
  refreshedAt: string | null
  error: string | null
  visible: boolean
}

/** The single macOS calendar source. It is absent until the user adds it. */
export const MACOS_CALENDAR_ID = 'macos'

export type ScheduleKind = 'event' | 'task'

export type ScheduleEvent = {
  id: string
  sourceId: string
  title: string
  location: string | null
  startAt: string
  endAt: string
  allDay: boolean
  kind: ScheduleKind
  url: string | null
  notes: string | null
  manual: boolean
  color: string
}

export type ScheduleWindow = {
  sources: ScheduleSource[]
  events: ScheduleEvent[]
  syncMinutes: number
}

export type SaveScheduleEvent = {
  id?: string | null
  title: string
  location?: string | null
  startAt: string
  endAt: string
  allDay: boolean
  kind?: ScheduleKind
  url?: string | null
  notes?: string | null
}

export type SubscribeSchedule = {
  url: string
  name?: string | null
  color: string
}
