import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Add01Icon, ArrowDown01Icon, ArrowLeft01Icon, ArrowRight01Icon, Delete02Icon, Mail01Icon, Settings01Icon } from '@hugeicons/core-free-icons'
import { IconButton } from '@/components/icon-button'
import { Checkbox } from '@/components/ui/checkbox'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import type { WeekStartsOn } from '@/generated/accounts'
import type { LettaiClient } from '@/lib/lettai-client'
import { MACOS_CALENDAR_ID, type ScheduleEvent } from '@/lib/schedule-types'
import { supports } from '@/lib/host'
import { mailKeys } from '@/lib/query-client'
import { cn } from '@/lib/utils'
import { lunarCaption, lunarDateLine } from './calendar'
import { weekSpanLayout } from './calendar-span'
import { formatSyncCountdown, nextSubscriptionSync } from './calendar-sync-time'
import { EventDialog, SubscribeDialog } from './schedule-dialogs'

type CalendarMode = 'day' | 'week' | 'month'

const WEEK_INDEX: Record<WeekStartsOn, number> = {
  sunday: 0,
  monday: 1,
  tuesday: 2,
  wednesday: 3,
  thursday: 4,
  friday: 5,
  saturday: 6,
}

function startOfDay(date: Date) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate())
}

function addDays(date: Date, days: number) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days)
}

function dayKey(date: Date) {
  return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`
}

function hourKey(date: Date) {
  return `${dayKey(date)}-${date.getHours()}`
}

function weekStart(cursor: Date, weekStartsOn: WeekStartsOn) {
  const day = startOfDay(cursor)
  return addDays(day, -((day.getDay() - WEEK_INDEX[weekStartsOn] + 7) % 7))
}

function monthDays(cursor: Date) {
  const count = new Date(cursor.getFullYear(), cursor.getMonth() + 1, 0).getDate()
  return Array.from({ length: count }, (_, index) => new Date(cursor.getFullYear(), cursor.getMonth(), index + 1))
}

/** Only the weeks that contain this month, so five- and six-week months share the screen evenly. */
function monthWeeks(cursor: Date, weekStartsOn: WeekStartsOn) {
  const first = weekStart(new Date(cursor.getFullYear(), cursor.getMonth(), 1), weekStartsOn)
  const last = new Date(cursor.getFullYear(), cursor.getMonth() + 1, 0)
  const weeks: Date[][] = []
  for (let start = first; start.getTime() <= last.getTime(); start = addDays(start, 7)) {
    weeks.push(Array.from({ length: 7 }, (_, index) => addDays(start, index)))
  }
  return weeks
}

/** Day starts the overview can count. The last start is not after now, and a past range keeps one closing bound. */
function boundsFor(mode: CalendarMode, cursor: Date, weekStartsOn: WeekStartsOn) {
  const now = new Date()
  if (mode === 'day') return hourBounds(cursor, now).map((hour) => hour.toISOString())
  const today = startOfDay(now)
  const visible = mode === 'month'
    ? monthDays(cursor)
    : mode === 'week'
      ? Array.from({ length: 7 }, (_, index) => addDays(weekStart(cursor, weekStartsOn), index))
      : []
  const counted = visible.filter((day) => day.getTime() <= today.getTime())
  if (counted.length === 0) return []
  const close = addDays(counted[counted.length - 1], 1)
  const starts = close.getTime() <= now.getTime() ? [...counted, close] : [...counted]
  if (starts.length === 1) starts.unshift(addDays(starts[0], -1))
  return starts.map((day) => day.toISOString())
}

/**
 * One start per hour that has begun. A finished day adds midnight as a closing
 * bound, because the last start otherwise runs until now. Before 01:00 there
 * is only one hour, so the previous hour is prepended and not shown.
 */
function hourBounds(cursor: Date, now: Date) {
  const start = startOfDay(cursor)
  const today = startOfDay(now)
  if (start.getTime() > today.getTime()) return []
  const lastHour = start.getTime() === today.getTime() ? now.getHours() : 23
  const hours = Array.from({ length: lastHour + 1 }, (_, hour) => new Date(start.getFullYear(), start.getMonth(), start.getDate(), hour))
  if (start.getTime() < today.getTime()) hours.push(addDays(start, 1))
  if (hours.length === 1) hours.unshift(new Date(start.getFullYear(), start.getMonth(), start.getDate(), -1))
  return hours
}

function shift(cursor: Date, mode: CalendarMode, amount: number) {
  if (mode === 'month') return new Date(cursor.getFullYear(), cursor.getMonth() + amount, 1)
  return addDays(cursor, mode === 'week' ? amount * 7 : amount)
}

function visibleRange(mode: CalendarMode, cursor: Date, weekStartsOn: WeekStartsOn) {
  if (mode === 'day') {
    const start = startOfDay(cursor)
    return { start: start.toISOString(), end: addDays(start, 1).toISOString() }
  }
  if (mode === 'week') {
    const start = weekStart(cursor, weekStartsOn)
    return { start: start.toISOString(), end: addDays(start, 7).toISOString() }
  }
  const weeks = monthWeeks(cursor, weekStartsOn)
  const first = weeks[0][0]
  const last = addDays(weeks[weeks.length - 1][6], 1)
  return { start: first.toISOString(), end: last.toISOString() }
}

function eventsOn(events: ScheduleEvent[], day: Date) {
  const start = startOfDay(day).getTime()
  const end = addDays(startOfDay(day), 1).getTime()
  return events.filter((event) => Date.parse(event.startAt) < end && Date.parse(event.endAt) > start)
}

function eventLabel(event: ScheduleEvent) {
  if (event.allDay) return event.title
  const time = new Date(event.startAt)
  const clock = `${String(time.getHours()).padStart(2, '0')}:${String(time.getMinutes()).padStart(2, '0')}`
  return `${clock} ${event.title}`
}

/** One lane under the date line: a 16px bar plus a 2px gap. */
const SPAN_LANE = 18

/** Distance from the top of a week row to the first bar. Week view also has a weekday label. */
function spanBandTop(showWeekday: boolean) {
  return (showWeekday ? 20 : 0) + 36
}

function EventLine({ event, label, selected, onSelect, onEdit, className }: { event: ScheduleEvent, label: string, selected: boolean, onSelect: (id: string) => void, onEdit: (event: ScheduleEvent) => void, className?: string }) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={(pointer) => { pointer.stopPropagation(); onSelect(event.id) }}
      onDoubleClick={(pointer) => { pointer.stopPropagation(); onEdit(event) }}
      className={cn('flex min-w-0 items-center gap-1 rounded px-1 text-left', className, selected && 'text-foreground')}
      style={selected ? { backgroundColor: `color-mix(in srgb, ${event.color} 28%, transparent)` } : undefined}
    >
      <span aria-hidden className={cn('shrink-0', event.kind === 'task' ? 'size-1.5 rounded-[2px]' : 'h-3 w-0.5 rounded-full')} style={{ backgroundColor: event.color }} />
      <span className="min-w-0 truncate">{label}</span>
    </button>
  )
}

export function CalendarPage({ client, accountIds, weekStartsOn = 'sunday' }: {
  client: LettaiClient
  accountIds?: string[] | null
  weekStartsOn?: WeekStartsOn
}) {
  const { t, i18n } = useTranslation('mail')
  const queryClient = useQueryClient()
  const [mode, setMode] = useState<CalendarMode>('month')
  const [cursor, setCursor] = useState(() => new Date())
  const [draft, setDraft] = useState<{ day: Date, hour: number | null } | { event: ScheduleEvent } | null>(null)
  const [selectedEventId, setSelectedEventId] = useState<string | null>(null)
  const [subscribing, setSubscribing] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [now, setNow] = useState(() => Date.now())
  const [importingMacos, setImportingMacos] = useState(false)
  const [macosNotice, setMacosNotice] = useState<string | null>(null)
  const starts = useMemo(() => boundsFor(mode, cursor, weekStartsOn), [mode, cursor, weekStartsOn])
  const range = useMemo(() => visibleRange(mode, cursor, weekStartsOn), [mode, cursor, weekStartsOn])
  const scopeKey = JSON.stringify(accountIds ?? null)
  const query = useQuery({
    queryKey: [...mailKeys.overview(null, starts), 'calendar', scopeKey],
    queryFn: () => client.getMailOverview({ since: null, dayStarts: starts, ...(accountIds != null ? { accountIds } : {}) }),
    staleTime: 30_000,
    enabled: starts.length >= 2,
  })
  const schedules = useQuery({
    queryKey: ['schedules', range.start, range.end],
    queryFn: () => client.schedulesWindow(range),
    staleTime: 30_000,
  })
  const sources = schedules.data?.sources ?? []
  const syncMinutes = schedules.data?.syncMinutes ?? 30
  const visibleIds = new Set(sources.filter((source) => source.visible !== false).map((source) => source.id))
  const events = (schedules.data?.events ?? []).filter((event) => visibleIds.has(event.sourceId))
  const reloadSchedules = () => queryClient.invalidateQueries({ queryKey: ['schedules'] })
  const nextSync = nextSubscriptionSync(sources, syncMinutes)
  useEffect(() => {
    if (!settingsOpen) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [settingsOpen])
  const counts = new Map((query.data?.activity?.days ?? []).map((day) => [dayKey(new Date(day.start)), day]))
  const hours = new Map((query.data?.activity?.days ?? []).map((day) => [hourKey(new Date(day.start)), day]))
  const today = startOfDay(new Date())
  const language = i18n.language
  const periodTitle = mode === 'month'
    ? new Intl.DateTimeFormat(language, { year: 'numeric', month: 'long' }).format(cursor)
    : mode === 'day'
      ? new Intl.DateTimeFormat(language, { year: 'numeric', month: 'long', day: 'numeric' }).format(cursor)
      : weekTitle(weekStart(cursor, weekStartsOn), language)
  const modes = [
    ['day', t('calendarDay')],
    ['week', t('calendarWeek')],
    ['month', t('calendarMonth')],
  ] as const
  const weekdayDates = Array.from({ length: 7 }, (_, index) => addDays(weekStart(new Date(2026, 0, 4), weekStartsOn), index))
  const weeks = monthWeeks(cursor, weekStartsOn)
  const stat = (day: Date) => {
    if (day.getTime() > today.getTime()) return null
    const row = counts.get(dayKey(day))
    return { received: row?.received ?? 0, sent: row?.sent ?? 0 }
  }
  const receivedLabel = t('calendarReceived')
  const sentLabel = t('calendarSent')

  return (
    <section aria-label={t('calendarView')} data-slot="calendar-page" className="flex min-h-0 flex-1 flex-col bg-background">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-4 px-5 py-4 sm:px-8">
        <h1 className="text-3xl font-semibold tracking-tight text-balance">{periodTitle}</h1>
        <div className="flex flex-wrap items-center gap-3">
          <div className="flex rounded-full bg-muted/70 p-1" role="tablist" aria-label={t('calendarView')}>
            {modes.map(([item, label]) => (
              <button key={item} type="button" role="tab" aria-selected={mode === item} onClick={() => setMode(item)} className={cn('rounded-full px-3 py-1 text-sm text-muted-foreground', mode === item && 'bg-background text-foreground shadow-sm')}>{label}</button>
            ))}
          </div>
          <div className="flex items-center gap-1">
            <button type="button" aria-label={t('calendarPeriodPrevious')} onClick={() => setCursor((value) => shift(value, mode, -1))} className="rounded-full p-2 text-muted-foreground hover:bg-muted hover:text-foreground"><HugeiconsIcon icon={ArrowLeft01Icon} className="size-4" /></button>
            <button type="button" onClick={() => setCursor(new Date())} className="rounded-full bg-muted/70 px-3 py-1.5 text-sm text-foreground">{t('calendarToday')}</button>
            <button type="button" aria-label={t('calendarPeriodNext')} onClick={() => setCursor((value) => shift(value, mode, 1))} className="rounded-full p-2 text-muted-foreground hover:bg-muted hover:text-foreground"><HugeiconsIcon icon={ArrowRight01Icon} className="size-4" /></button>
          </div>
          <DropdownMenu>
            <DropdownMenuTrigger
              render={<button type="button" aria-label={t('calendarAdd')} className="rounded-full bg-muted/70 p-2 text-foreground hover:bg-muted" />}
            >
              <HugeiconsIcon icon={Add01Icon} className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-36">
              <DropdownMenuItem onClick={() => setDraft({ day: startOfDay(cursor), hour: null })}>{t('calendarNewEvent')}</DropdownMenuItem>
              <DropdownMenuItem onClick={() => setSubscribing(true)}>{t('calendarNewSubscription')}</DropdownMenuItem>
              {supports('localCalendar') && (
                <DropdownMenuItem
                  disabled={sources.some((source) => source.id === MACOS_CALENDAR_ID) || importingMacos}
                  onClick={() => {
                    setImportingMacos(true)
                    setMacosNotice(null)
                    void client.schedulesImportMacos().then((outcome) => {
                      if (outcome === 'added') reloadSchedules()
                      else setMacosNotice(outcome === 'permissionDenied' ? t('calendarMacosDenied') : t('calendarMacosUnavailable'))
                    }).catch(() => setMacosNotice(t('calendarMacosUnavailable'))).finally(() => setImportingMacos(false))
                  }}
                >
                  {t('calendarSyncMacos')}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
          <Popover open={settingsOpen} onOpenChange={(open) => { setSettingsOpen(open); if (open) setNow(Date.now()) }}>
            <PopoverTrigger render={<button type="button" aria-label={t('calendarSettings')} className="rounded-full bg-muted/70 p-2 text-foreground hover:bg-muted" />}>
              <HugeiconsIcon icon={Settings01Icon} className="size-4" />
            </PopoverTrigger>
            <PopoverContent align="end" className="w-80 gap-3">
              <div>
                <p className="mb-2 flex items-baseline gap-2 text-xs text-muted-foreground">
                  <span>{t('calendarSyncEvery')}</span>
                  {nextSync != null && (
                    <span className="tabular-nums">
                      {nextSync <= now ? t('calendarSyncingNow') : t('calendarNextSync', { time: formatSyncCountdown(nextSync - now) })}
                    </span>
                  )}
                </p>
                <div role="radiogroup" aria-label={t('calendarSyncEvery')} className="flex rounded-full bg-muted p-0.5">
                  {([
                    [1, t('calendarSync1')],
                    [5, t('calendarSync5')],
                    [30, t('calendarSync30')],
                    [60, t('calendarSync60')],
                  ] as const).map(([minutes, label]) => (
                    <button key={minutes} type="button" role="radio" aria-checked={syncMinutes === minutes} onClick={() => { void client.schedulesSetSync(minutes).then(reloadSchedules) }} className={cn('flex-1 rounded-full px-1 py-1 text-xs text-muted-foreground', syncMinutes === minutes && 'bg-background text-foreground shadow-sm')}>{label}</button>
                  ))}
                </div>
              </div>
              <ul className="grid gap-0.5">
                {sources.map((source) => {
                  const name = source.id === 'local' ? t('calendarLocal') : source.id === MACOS_CALENDAR_ID ? t('calendarMacosName') : source.name
                  return (
                    <li key={source.id} className="flex items-center gap-1 rounded-md px-1 py-0.5 hover:bg-foreground/5">
                      <label className="flex min-w-0 flex-1 items-center gap-2 py-1 text-sm">
                        <Checkbox checked={source.visible !== false} aria-label={name} onCheckedChange={(checked) => { void client.schedulesSetVisible(source.id, checked === true).then(reloadSchedules) }} />
                        <span aria-hidden className="h-3.5 w-[3px] shrink-0 rounded-full" style={{ backgroundColor: source.color }} />
                        <span className="min-w-0 flex-1 truncate">{name}</span>
                      </label>
                      {source.id !== 'local' && (
                        <IconButton label={t('calendarDelete')} size="icon-sm" variant="ghost" onClick={() => { void client.schedulesDeleteSource(source.id).then(reloadSchedules) }}>
                          <HugeiconsIcon icon={Delete02Icon} />
                        </IconButton>
                      )}
                    </li>
                  )
                })}
              </ul>
            </PopoverContent>
          </Popover>
        </div>
      </div>
      {macosNotice && <p role="alert" className="px-5 pb-2 text-xs text-destructive sm:px-8">{macosNotice}</p>}
      {query.isError ? <p className="px-5 text-sm text-muted-foreground sm:px-8">{t('calendarUnavailable')}</p> : mode === 'day' ? (
        <DayView day={startOfDay(cursor)} future={startOfDay(cursor).getTime() > today.getTime()} hours={hours} events={eventsOn(events, startOfDay(cursor))} now={new Date()} language={language} receivedLabel={receivedLabel} sentLabel={sentLabel} futureLabel={t('calendarFuture')} onCreate={(hour) => setDraft({ day: startOfDay(cursor), hour })} selectedEventId={selectedEventId} onSelectEvent={setSelectedEventId} onEdit={(event) => setDraft({ event })} />
      ) : mode === 'week' ? (
        <EventWeek days={Array.from({ length: 7 }, (_, index) => addDays(weekStart(cursor, weekStartsOn), index))} events={events} language={language} today={today} numbersFor={stat} receivedLabel={receivedLabel} sentLabel={sentLabel} onCreate={(chosen) => setDraft({ day: startOfDay(chosen), hour: null })} selectedEventId={selectedEventId} onSelectEvent={setSelectedEventId} onEdit={(event) => setDraft({ event })} showWeekday />
      ) : (
        <div className="flex min-h-0 flex-1 flex-col border-t border-l border-foreground/10">
          <div className="grid shrink-0 grid-cols-7">
            {weekdayDates.map((day) => (
              <div key={day.getDay()} className={cn('border-r border-b border-foreground/10 px-2 py-2 text-center text-xs text-muted-foreground', isWeekend(day) && 'bg-muted/40')}>{new Intl.DateTimeFormat(language, { weekday: 'short' }).format(day)}</div>
            ))}
          </div>
          <div className="grid min-h-0 flex-1" style={{ gridTemplateRows: `repeat(${weeks.length}, minmax(0, 1fr))` }}>
            {weeks.map((days) => (
              <EventWeek key={dayKey(days[0])} days={days} events={events} language={language} today={today} numbersFor={(day) => day.getMonth() === cursor.getMonth() ? stat(day) : null} inMonth={(day) => day.getMonth() === cursor.getMonth()} receivedLabel={receivedLabel} sentLabel={sentLabel} onCreate={(chosen) => setDraft({ day: startOfDay(chosen), hour: null })} selectedEventId={selectedEventId} onSelectEvent={setSelectedEventId} onEdit={(event) => setDraft({ event })} ruled />
            ))}
          </div>
        </div>
      )}
      {draft && ('event' in draft
        ? <EventDialog key={draft.event.id} client={client} day={new Date(draft.event.startAt)} event={draft.event} open onClose={() => setDraft(null)} onSaved={reloadSchedules} />
        : <EventDialog key={`${dayKey(draft.day)}-${draft.hour ?? 'day'}`} client={client} day={draft.day} hour={draft.hour ?? undefined} open onClose={() => setDraft(null)} onSaved={reloadSchedules} />)}
      <SubscribeDialog client={client} open={subscribing} onClose={() => setSubscribing(false)} onChanged={reloadSchedules} />
    </section>
  )
}

function isWeekend(day: Date) {
  return day.getDay() === 0 || day.getDay() === 6
}

/** The solar caption: the first of a month names the month, and today is only the number inside the circle. */
function solarCaption(day: Date, language: string, isToday: boolean) {
  if (isToday) return String(day.getDate())
  if (language.startsWith('zh')) return day.getDate() === 1 ? `${day.getMonth() + 1}月1日` : `${day.getDate()}日`
  if (day.getDate() === 1) return new Intl.DateTimeFormat(language, { month: 'short', day: 'numeric' }).format(day)
  return String(day.getDate())
}

function EventWeek({ days, events, language, today, numbersFor, inMonth, receivedLabel, sentLabel, onCreate, selectedEventId, onSelectEvent, onEdit, showWeekday = false, ruled = false }: {
  days: Date[]
  events: ScheduleEvent[]
  language: string
  today: Date
  numbersFor: (day: Date) => { received: number, sent: number } | null
  /** Month grid hides single-day events outside the month. Week view shows every day. */
  inMonth?: (day: Date) => boolean
  receivedLabel: string
  sentLabel: string
  onCreate: (day: Date) => void
  selectedEventId: string | null
  onSelectEvent: (id: string | null) => void
  onEdit: (event: ScheduleEvent) => void
  showWeekday?: boolean
  ruled?: boolean
}) {
  const segments = weekSpanLayout(events, days)
  const lanes = segments.reduce((count, segment) => Math.max(count, segment.lane + 1), 0)
  const spanned = new Set(segments.map((segment) => segment.id))
  const top = spanBandTop(showWeekday)
  return (
    <div className={cn('relative grid min-h-0 grid-cols-7 overflow-hidden', showWeekday && 'flex-1')}>
      {days.map((day) => {
        const inside = inMonth ? inMonth(day) : true
        const listed = eventsOn(events, day).filter((event) => !spanned.has(event.id))
        return <DayCell key={dayKey(day)} day={day} inMonth={inside} language={language} today={today} numbers={numbersFor(day)} events={inside ? listed : []} receivedLabel={receivedLabel} sentLabel={sentLabel} onCreate={onCreate} selectedEventId={selectedEventId} onSelectEvent={onSelectEvent} onEdit={onEdit} showWeekday={showWeekday} ruled={ruled} spanRows={lanes} />
      })}
      {segments.map((segment) => {
        const event = events.find((item) => item.id === segment.id)
        if (!event) return null
        const selected = event.id === selectedEventId
        return (
          <button
            key={event.id}
            type="button"
            aria-pressed={selected}
            title={event.title}
            onClick={(pointer) => { pointer.stopPropagation(); onSelectEvent(event.id) }}
            onDoubleClick={(pointer) => { pointer.stopPropagation(); onEdit(event) }}
            className="absolute z-10 flex h-4 items-center truncate rounded-md px-1.5 text-left text-[11px] leading-4 text-white outline-none"
            style={{
              top: top + segment.lane * SPAN_LANE,
              left: `calc(${segment.startCol} * 100% / 7 + 2px)`,
              width: `calc(${segment.endCol - segment.startCol + 1} * 100% / 7 - 4px)`,
              backgroundColor: selected ? `color-mix(in srgb, ${event.color} 82%, transparent)` : event.color,
              boxShadow: selected ? 'inset 0 0 0 1px rgb(255 255 255 / 0.85)' : undefined,
            }}
          >
            {event.title}
          </button>
        )
      })}
    </div>
  )
}

function DayCell({ day, inMonth, language, today, numbers, events, receivedLabel, sentLabel, onCreate, selectedEventId, onSelectEvent, onEdit, showWeekday = false, ruled = false, spanRows = 0 }: {
  day: Date
  inMonth: boolean
  language: string
  today: Date
  numbers: { received: number, sent: number } | null
  events: ScheduleEvent[]
  receivedLabel: string
  sentLabel: string
  /** A double-click starts a new event on this day. A single click does not change the view. */
  onCreate?: (day: Date) => void
  selectedEventId: string | null
  onSelectEvent: (id: string | null) => void
  onEdit: (event: ScheduleEvent) => void
  showWeekday?: boolean
  /** Month grid: a line on the right and bottom, so each day is its own cell. */
  ruled?: boolean
  /** Empty rows reserved for bars that run across this week. */
  spanRows?: number
}) {
  const todayCell = inMonth && dayKey(day) === dayKey(today)
  const lunar = language.startsWith('zh') ? lunarCaption(day) : null
  const { t } = useTranslation('mail')
  const [expanded, setExpanded] = useState(false)
  const hidden = Math.max(0, events.length - 3)
  const shown = expanded ? events : events.slice(0, 3)
  return (
    <div onClick={() => onSelectEvent(null)} onDoubleClick={() => onCreate?.(day)} className={cn('flex min-h-0 flex-col px-1.5 py-1 text-left hover:bg-foreground/5', ruled && 'border-r border-b border-foreground/10', isWeekend(day) && 'bg-muted/40', !inMonth && 'text-muted-foreground/55')}>
      {showWeekday && <span className="mb-1 shrink-0 text-center text-xs leading-4 text-muted-foreground">{new Intl.DateTimeFormat(language, { weekday: 'short' }).format(day)}</span>}
      <span className="grid h-7 shrink-0 grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-1">
        <span className={cn('max-w-16 truncate text-[13px] leading-5', inMonth ? 'text-foreground/65' : undefined)}>{lunar}</span>
        <span className="flex min-w-0 justify-center">
          {numbers && <MailCount received={numbers.received} sent={numbers.sent} receivedLabel={receivedLabel} sentLabel={sentLabel} />}
        </span>
        <span className={cn('justify-self-end font-medium leading-none tabular-nums', todayCell ? 'flex size-7 items-center justify-center rounded-full bg-primary text-[13px] text-primary-foreground' : cn('text-[15px]', inMonth && 'text-foreground'))}>{solarCaption(day, language, todayCell)}</span>
      </span>
      <div className="mt-1 flex min-h-0 flex-1 flex-col">
        {spanRows > 0 && <div aria-hidden className="shrink-0" style={{ height: spanRows * SPAN_LANE }} />}
        <div className={cn('flex min-h-0 flex-1 flex-col gap-0.5', expanded ? 'overflow-y-auto' : 'overflow-hidden')}>
          {shown.map((event) => <EventLine key={event.id} event={event} label={eventLabel(event)} selected={event.id === selectedEventId} onSelect={onSelectEvent} onEdit={onEdit} className="text-[11px] leading-4 text-muted-foreground" />)}
          {hidden > 0 && (
            <button
              type="button"
              aria-expanded={expanded}
              aria-label={t(expanded ? 'calendarFewerEvents' : 'calendarMoreEvents', { count: hidden })}
              onClick={(pointer) => { pointer.stopPropagation(); setExpanded((open) => !open) }}
              onDoubleClick={(pointer) => pointer.stopPropagation()}
              className="inline-flex w-fit shrink-0 items-center gap-0.5 rounded px-1 text-[11px] leading-4 text-muted-foreground hover:bg-foreground/10 hover:text-foreground"
            >
              {!expanded && `+${hidden}`}
              <HugeiconsIcon icon={ArrowDown01Icon} aria-hidden className={cn('size-3 transition-transform', expanded && 'rotate-180')} />
            </button>
          )}
        </div>
      </div>
    </div>
  )
}

function weekTitle(start: Date, language: string) {
  const end = addDays(start, 6)
  const month = new Intl.DateTimeFormat(language, { year: 'numeric', month: 'long' })
  if (start.getMonth() === end.getMonth() && start.getFullYear() === end.getFullYear()) return month.format(start)
  const day = new Intl.DateTimeFormat(language, { month: 'short', day: 'numeric' })
  return `${day.format(start)} – ${day.format(end)}`
}

function DayView({ day, future, hours, events, now, language, receivedLabel, sentLabel, futureLabel, onCreate, selectedEventId, onSelectEvent, onEdit }: {
  day: Date
  future: boolean
  hours: Map<string, { received: number, sent: number }>
  events: ScheduleEvent[]
  now: Date
  language: string
  receivedLabel: string
  sentLabel: string
  futureLabel: string
  onCreate: (hour: number) => void
  selectedEventId: string | null
  onSelectEvent: (id: string | null) => void
  onEdit: (event: ScheduleEvent) => void
}) {
  const lunar = language.startsWith('zh') ? lunarDateLine(day) : null
  const allDay = events.filter((event) => event.allDay)
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 pb-6 sm:px-8" onClick={() => onSelectEvent(null)}>
      <div className="mb-3 flex items-start justify-between gap-4">
        <p className="text-sm text-muted-foreground">{new Intl.DateTimeFormat(language, { weekday: 'long' }).format(day)}</p>
        {lunar && <p className="text-sm text-muted-foreground">{lunar}</p>}
      </div>
      {allDay.length > 0 && (
        <div className="mb-3 flex flex-col gap-1">
          {allDay.map((event) => <EventLine key={event.id} event={event} label={event.title} selected={event.id === selectedEventId} onSelect={onSelectEvent} onEdit={onEdit} className="py-1 text-sm" />)}
        </div>
      )}
      {future && allDay.length === 0 && events.length === 0 && <p className="mb-3 text-sm text-muted-foreground">{futureLabel}</p>}
      <div>
        {Array.from({ length: 24 }, (_, hour) => {
          const at = new Date(day.getFullYear(), day.getMonth(), day.getDate(), hour)
          const row = future || at.getTime() > now.getTime() ? null : hours.get(hourKey(at))
          const hourEvents = events.filter((event) => !event.allDay && new Date(event.startAt).getHours() === hour && dayKey(new Date(event.startAt)) === dayKey(day))
          return (
            <div key={hour} className="relative h-16" onDoubleClick={() => onCreate(hour)}>
              <div className="flex items-center gap-3">
                <span className="w-11 shrink-0 -translate-y-1/2 text-[11px] tabular-nums text-muted-foreground">{`${String(hour).padStart(2, '0')}:00`}</span>
                <span className="h-px flex-1 bg-foreground/10" />
              </div>
              {row && (
                <div className="absolute top-3 left-0">
                  <MailCount received={row.received} sent={row.sent} receivedLabel={receivedLabel} sentLabel={sentLabel} />
                </div>
              )}
              {hourEvents.length > 0 && (
                <div className="absolute top-3 right-0 left-28 flex flex-col gap-1">
                  {hourEvents.map((event) => <EventLine key={event.id} event={event} label={eventLabel(event)} selected={event.id === selectedEventId} onSelect={onSelectEvent} onEdit={onEdit} className="text-xs" />)}
                </div>
              )}
            </div>
          )
        })}
      </div>
    </div>
  )
}

function MailCount({ received, sent, receivedLabel, sentLabel, showZero = false }: { received: number, sent: number, receivedLabel: string, sentLabel: string, showZero?: boolean }) {
  if (!showZero && received === 0 && sent === 0) return null
  return (
    <span aria-label={`${receivedLabel} ${received}，${sentLabel} ${sent}`} className="inline-flex max-w-full items-center gap-1 rounded-md bg-muted/55 px-1.5 py-0.5 text-[11px] leading-4 text-muted-foreground tabular-nums">
      <HugeiconsIcon icon={Mail01Icon} className="size-3 shrink-0" />
      <span className="truncate">{received}/{sent}</span>
    </span>
  )
}
