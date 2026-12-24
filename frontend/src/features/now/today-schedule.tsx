import { t } from '@/i18n'
import type { ScheduleEvent } from '@/lib/schedule-types'
import { cn } from '@/lib/utils'
import { TODAY_SCHEDULE_LIMIT, scheduleWhen } from './today-events'

/** Today's events beside the inbox, the same height as that block. Hidden calendars are already filtered out. */
export function TodaySchedule({ events, now, language, onOpen }: {
  events: ScheduleEvent[]
  now: number
  language: string
  onOpen: () => void
}) {
  const shown = events.slice(0, TODAY_SCHEDULE_LIMIT)
  const more = events.length - shown.length
  const time = new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
  return (
    <section aria-label={t('now:todaySchedule')} data-slot="now-today-schedule" className="flex h-full min-w-0 flex-col gap-1 rounded-2xl bg-muted/50 p-4 sm:p-5">
      <h2 className="px-1 text-xs font-medium text-muted-foreground">{t('now:todaySchedule')}</h2>
      <ul className="flex flex-col">
        {shown.map((event) => {
          const when = scheduleWhen(event, now)
          const label = event.title.trim() || t('now:scheduleUntitled')
          const clock = event.allDay ? t('now:scheduleAllDay') : time.format(new Date(event.startAt))
          return (
            <li key={event.id}>
              <button
                type="button"
                onClick={onOpen}
                data-when={when}
                className={cn(
                  'flex w-full items-center gap-2 rounded-lg px-1 py-1 text-left text-sm hover:bg-foreground/5',
                  when === 'past' && 'text-muted-foreground/70',
                  when === 'now' && 'bg-foreground/5 font-medium',
                )}
              >
                <span aria-hidden className={cn('shrink-0', event.kind === 'task' ? 'size-2 rounded-[2px]' : 'h-3.5 w-[3px] rounded-full')} style={{ backgroundColor: event.color }} />
                <span className="w-12 shrink-0 text-xs tabular-nums text-muted-foreground">{clock}</span>
                <span className="min-w-0 flex-1 truncate">{label}</span>
              </button>
            </li>
          )
        })}
      </ul>
      {more > 0 && (
        <button type="button" onClick={onOpen} className="px-1 text-left text-xs text-muted-foreground hover:text-foreground">
          {t('now:scheduleMore', { count: more })}
        </button>
      )}
    </section>
  )
}
