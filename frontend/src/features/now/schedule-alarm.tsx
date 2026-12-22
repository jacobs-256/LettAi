import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import type { ScheduleDueItem } from '@/generated/accounts'
import type { LettaiClient } from '@/lib/lettai-client'
import { Button } from '@/components/ui/button'

const listeners = new Set<(items: ScheduleDueItem[]) => void>()

/** Opens the in-app calendar reminder. Used by the calendar Test button. */
export function openScheduleAlarm(items: ScheduleDueItem[]) {
  if (items.length === 0) return
  for (const listener of listeners) listener(items)
}

export function subscribeScheduleAlarm(listener: (items: ScheduleDueItem[]) => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

function whenLabel(item: ScheduleDueItem, locale: string, allDay: string) {
  if (!item.startAt) return ''
  const start = new Date(item.startAt)
  if (Number.isNaN(start.getTime())) return ''
  if (item.allDay) {
    const day = new Intl.DateTimeFormat(locale, { month: 'long', day: 'numeric', weekday: 'short' }).format(start)
    return `${day} · ${allDay}`
  }
  const format = new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
  const end = item.endAt ? new Date(item.endAt) : null
  const startText = format.format(start)
  if (!end || Number.isNaN(end.getTime())) return startText
  return `${startText} – ${format.format(end)}`
}

export function ScheduleAlarm({ client, items, onClose }: {
  client: LettaiClient
  items: ScheduleDueItem[]
  onClose: () => void
}) {
  const { t, i18n } = useTranslation('mail')
  useEffect(() => {
    void client.startCalendarAlarm().catch(() => undefined)
    return () => { void client.stopCalendarAlarm().catch(() => undefined) }
  }, [client])
  return (
    <div className="fixed inset-0 z-[80] flex items-start justify-center bg-black/50 p-6">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="schedule-alarm-title"
        className="mt-[10vh] w-full max-w-md rounded-2xl bg-popover p-5 text-popover-foreground shadow-2xl ring-2 ring-amber-500"
      >
        <h2 id="schedule-alarm-title" className="pr-2 text-lg font-semibold">{t('scheduleAlarmTitle')}</h2>
        <p className="mt-1 text-sm text-muted-foreground">{t('scheduleAlarmHint')}</p>
        <ul className="mt-4 flex max-h-[50vh] flex-col gap-3 overflow-y-auto">
          {items.map((item) => {
            const title = item.title.trim() || t('scheduleDueUntitled')
            const when = whenLabel(item, i18n.language, t('scheduleAlarmAllDay'))
            return (
              <li key={item.id} className="rounded-xl bg-amber-500/10 px-3 py-3">
                <p className="text-xs font-medium text-amber-700 dark:text-amber-300">{item.kind === 'task' ? t('scheduleAlarmTask') : t('scheduleAlarmEvent')}</p>
                <p className="mt-1 text-base font-medium">{title}</p>
                {when && <p className="mt-1 text-sm">{when}</p>}
                {item.location?.trim() && <p className="mt-1 text-sm text-muted-foreground">{t('scheduleAlarmLocation', { location: item.location.trim() })}</p>}
                {item.notes?.trim() && <p className="mt-1 text-sm whitespace-pre-wrap text-muted-foreground">{item.notes.trim()}</p>}
                {item.url?.trim() && <p className="mt-1 truncate text-sm text-muted-foreground">{item.url.trim()}</p>}
              </li>
            )
          })}
        </ul>
        <div className="mt-4 flex justify-end">
          <Button type="button" autoFocus onClick={onClose}>{t('scheduleAlarmClose')}</Button>
        </div>
      </div>
    </div>
  )
}
