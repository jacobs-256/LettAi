import { useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Tick02Icon } from '@hugeicons/core-free-icons'
import { HugeiconsIcon } from '@hugeicons/react'
import { Button } from '@/components/ui/button'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { ACCOUNT_COLORS } from '@/features/accounts/account-color'
import { errorText } from '@/i18n/errors'
import { LettaiClientError, type LettaiClient } from '@/lib/lettai-client'
import type { ScheduleEvent, ScheduleKind } from '@/lib/schedule-types'
import { cn } from '@/lib/utils'

function randomCalendarColor() {
  return ACCOUNT_COLORS[Math.floor(Math.random() * ACCOUNT_COLORS.length)].value
}

function pad(value: number) {
  return String(value).padStart(2, '0')
}

function dateValue(day: Date) {
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`
}

function dateTimeValue(day: Date) {
  return `${dateValue(day)}T${pad(day.getHours())}:${pad(day.getMinutes())}`
}

function parseLocal(value: string) {
  const [date, time] = value.split('T')
  const [year, month, day] = date.split('-').map(Number)
  if (!time) return new Date(year, month - 1, day)
  const [hour, minute] = time.split(':').map(Number)
  return new Date(year, month - 1, day, hour ?? 0, minute ?? 0)
}

function shiftDay(day: Date, amount: number) {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + amount)
}

/** Inclusive last day of an all-day entry. Stored ends are exclusive. */
function inclusiveEnd(event: ScheduleEvent) {
  const end = new Date(event.endAt)
  return event.allDay ? dateValue(shiftDay(end, -1)) : dateTimeValue(end)
}

/** `null` when blank, the trimmed link when it is http(s), otherwise invalid. */
function linkValue(value: string) {
  const trimmed = value.trim()
  if (!trimmed) return null
  try {
    const url = new URL(trimmed)
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname) return undefined
    return trimmed
  } catch {
    return undefined
  }
}

function failureText(error: unknown, fallback: (field: string | null) => string | null) {
  if (error instanceof LettaiClientError) {
    const field = 'field' in error.failure ? error.failure.field : null
    return fallback(typeof field === 'string' ? field : null) ?? errorText(error)
  }
  return errorText(error)
}

export function EventDialog({ client, day, hour, event, open, onClose, onSaved }: {
  client: LettaiClient
  day: Date
  /** Set when the user double-clicked an hour in day view. */
  hour?: number
  /** Set when the user double-clicked a LettAi event to edit it. */
  event?: ScheduleEvent
  open: boolean
  onClose: () => void
  onSaved: () => void
}) {
  const { t } = useTranslation('mail')
  const [kind, setKind] = useState<ScheduleKind>(() => event?.kind ?? 'event')
  const [title, setTitle] = useState(() => event?.title ?? '')
  const [allDay, setAllDay] = useState(() => event?.allDay ?? false)
  const [startValue, setStartValue] = useState(() => {
    if (event) return event.allDay ? dateValue(new Date(event.startAt)) : dateTimeValue(new Date(event.startAt))
    if (hour == null) return `${dateValue(day)}T09:00`
    return `${dateValue(day)}T${pad(hour)}:00`
  })
  const [endValue, setEndValue] = useState(() => {
    if (event) return inclusiveEnd(event)
    if (hour == null) return `${dateValue(day)}T10:00`
    return `${dateValue(day)}T${pad(Math.min(hour + 1, 23))}:${hour >= 23 ? '59' : '00'}`
  })
  const [location, setLocation] = useState(() => event?.location ?? '')
  const [url, setUrl] = useState(() => event?.url ?? '')
  const [notes, setNotes] = useState(() => event?.notes ?? '')
  const [error, setError] = useState<string | null>(null)
  const [openedAt] = useState(() => Date.now())
  const [saving, setSaving] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [deleting, setDeleting] = useState(false)

  async function remove() {
    if (!event) return
    setDeleting(true)
    setError(null)
    try {
      await client.schedulesDeleteEvent(event.id)
      onSaved()
      onClose()
    } catch (caught) {
      setConfirming(false)
      setError(failureText(caught, () => null))
    } finally {
      setDeleting(false)
    }
  }

  const startAt = parseLocal(allDay ? startValue.slice(0, 10) : startValue)
  const isPast = !Number.isNaN(startAt.getTime()) && (allDay ? shiftDay(startAt, 1).getTime() : startAt.getTime()) < openedAt

  async function submit(form: FormEvent) {
    form.preventDefault()
    const start = startValue.trim()
      ? parseLocal(allDay ? startValue.slice(0, 10) : startValue)
      : parseLocal(allDay ? dateValue(day) : `${dateValue(day)}T09:00`)
    if (!title.trim() || (kind === 'event' && !startValue.trim()) || Number.isNaN(start.getTime())) {
      setError(t('calendarEventInvalid'))
      return
    }
    let end = kind === 'task' || !endValue.trim()
      ? (allDay ? shiftDay(start, 1) : new Date(start.getTime() + 3_600_000))
      : parseLocal(allDay ? endValue.slice(0, 10) : endValue)
    if (allDay && kind === 'event' && endValue.trim()) end = shiftDay(end, 1)
    if (Number.isNaN(end.getTime()) || end <= start) {
      setError(t('calendarEventInvalid'))
      return
    }
    const link = linkValue(url)
    if (link === undefined) {
      setError(t('calendarUrlInvalid'))
      return
    }
    setSaving(true)
    setError(null)
    try {
      await client.schedulesSaveEvent({
        id: event?.id,
        title,
        location: kind === 'event' ? location : null,
        allDay,
        kind,
        url: link,
        notes,
        startAt: start.toISOString(),
        endAt: end.toISOString(),
      })
      onSaved()
      onClose()
    } catch (caught) {
      setError(failureText(caught, (field) => field === 'calendar.title' || field === 'calendar.time' ? t('calendarEventInvalid') : field === 'calendar.url' ? t('calendarUrlInvalid') : null))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose() }}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader><DialogTitle>{t(event ? 'calendarEditEvent' : 'calendarNewEvent')}</DialogTitle></DialogHeader>
        <form onSubmit={submit} className="grid gap-3 text-sm">
          <div role="tablist" className="grid grid-cols-2 gap-1 rounded-md bg-muted p-1">
            {(['event', 'task'] as const).map((tab) => (
              <button
                key={tab}
                type="button"
                role="tab"
                aria-selected={kind === tab}
                onClick={() => setKind(tab)}
                className={cn('rounded-sm px-2.5 py-1 text-xs font-medium transition-colors', kind === tab ? 'bg-background text-foreground shadow-xs' : 'text-muted-foreground hover:text-foreground')}
              >
                {tab === 'event' ? t('actionItemKindEvent') : t('actionItemKindTask')}
              </button>
            ))}
          </div>
          <div className="flex flex-col gap-1">
            <label htmlFor="calendar-item-title" className="text-xs text-muted-foreground">{t('actionItemFieldTitle')}</label>
            <Input id="calendar-item-title" value={title} onChange={(change) => setTitle(change.target.value)} disabled={saving} />
          </div>
          <div className="flex items-center justify-between gap-2">
            <label htmlFor="calendar-item-start" className="text-xs text-muted-foreground">{kind === 'event' ? t('actionItemFieldStart') : t('actionItemFieldDue')}</label>
            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
              <Checkbox
                checked={allDay}
                disabled={saving}
                onCheckedChange={(checked) => {
                  const next = checked === true
                  setAllDay(next)
                  setStartValue((current) => next ? current.slice(0, 10) : current.length === 10 ? `${current}T09:00` : current)
                  setEndValue((current) => next ? current.slice(0, 10) : current.length === 10 ? `${current}T10:00` : current)
                }}
              />
              {t('actionItemAllDay')}
            </label>
          </div>
          <Input id="calendar-item-start" type={allDay ? 'date' : 'datetime-local'} value={startValue} onChange={(change) => setStartValue(change.target.value)} disabled={saving} />
          {isPast && <p className="text-xs text-amber-600 dark:text-amber-400">{t('actionItemPastHint')}</p>}
          {kind === 'event' && (
            <>
              <div className="flex flex-col gap-1">
                <label htmlFor="calendar-item-end" className="text-xs text-muted-foreground">{t('actionItemFieldEnd')}</label>
                <Input id="calendar-item-end" type={allDay ? 'date' : 'datetime-local'} value={endValue} onChange={(change) => setEndValue(change.target.value)} disabled={saving} />
              </div>
              <div className="flex flex-col gap-1">
                <label htmlFor="calendar-item-location" className="text-xs text-muted-foreground">{t('actionItemFieldLocation')}</label>
                <Input id="calendar-item-location" value={location} onChange={(change) => setLocation(change.target.value)} disabled={saving} />
              </div>
            </>
          )}
          <div className="flex flex-col gap-1">
            <label htmlFor="calendar-item-url" className="text-xs text-muted-foreground">{t('actionItemFieldUrl')}</label>
            <Input id="calendar-item-url" type="url" value={url} onChange={(change) => setUrl(change.target.value)} disabled={saving} placeholder="https://" />
          </div>
          <div className="flex flex-col gap-1">
            <label htmlFor="calendar-item-notes" className="text-xs text-muted-foreground">{t('actionItemFieldNotes')}</label>
            <Textarea id="calendar-item-notes" rows={3} value={notes} onChange={(change) => setNotes(change.target.value)} disabled={saving} />
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter className={event ? 'sm:justify-between' : undefined}>
            {event && <Button type="button" variant="destructive" disabled={saving || deleting} onClick={() => setConfirming(true)}>{t('calendarDelete')}</Button>}
            <div className="flex flex-col-reverse gap-2 sm:flex-row sm:justify-end">
              <Button type="button" variant="ghost" onClick={onClose}>{t('calendarCancel')}</Button>
              <Button type="submit" disabled={saving || deleting}>{t('calendarSave')}</Button>
            </div>
          </DialogFooter>
        </form>
        <AlertDialog open={confirming} onOpenChange={(next) => { if (!deleting) setConfirming(next) }}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{t('calendarDeleteConfirmTitle')}</AlertDialogTitle>
              <AlertDialogDescription>{t(event?.manual === false ? 'calendarDeleteConfirmFeed' : 'calendarDeleteConfirmLocal')}</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel disabled={deleting}>{t('calendarCancel')}</AlertDialogCancel>
              <AlertDialogAction variant="destructive" disabled={deleting} onClick={() => { void remove() }}>{t('calendarDelete')}</AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </DialogContent>
    </Dialog>
  )
}

export function SubscribeDialog({ client, open, onClose, onChanged }: {
  client: LettaiClient
  open: boolean
  onClose: () => void
  onChanged: () => void
}) {
  const { t } = useTranslation('mail')
  const [url, setUrl] = useState('')
  const [name, setName] = useState('')
  const [color, setColor] = useState(randomCalendarColor)
  const [error, setError] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    if (open) setColor(randomCalendarColor())
  }, [open])

  async function submit(event: FormEvent) {
    event.preventDefault()
    setSaving(true)
    setError(null)
    try {
      await client.schedulesSubscribe({ url: url.trim(), name: name.trim() || null, color })
      setUrl('')
      setName('')
      setColor(randomCalendarColor())
      onChanged()
    } catch (caught) {
      setError(failureText(caught, (field) => {
        if (field === 'calendar.url') return t('calendarSubscribeUrlInvalid')
        if (caught instanceof LettaiClientError && caught.failure.code === 'syncNetwork') return t('calendarSubscribeFailed')
        if (caught instanceof LettaiClientError && caught.failure.code === 'conflict') return t('calendarSubscribeExists')
        return null
      }))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose() }}>
      <DialogContent>
        <DialogHeader><DialogTitle>{t('calendarNewSubscription')}</DialogTitle></DialogHeader>
        <form onSubmit={submit} className="grid gap-3">
          <Input value={url} onChange={(event) => setUrl(event.target.value)} placeholder={t('calendarSubscribeUrl')} aria-label={t('calendarSubscribeUrl')} />
          <Input value={name} onChange={(event) => setName(event.target.value)} placeholder={t('calendarSubscribeName')} aria-label={t('calendarSubscribeName')} />
          <div className="flex flex-wrap items-center gap-2" role="radiogroup" aria-label={t('calendarColor')}>
            {ACCOUNT_COLORS.map((preset) => {
              const selected = preset.value === color
              return (
                <button
                  key={preset.value}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  aria-label={preset.name}
                  title={preset.name}
                  disabled={saving}
                  onClick={() => setColor(preset.value)}
                  style={{ backgroundColor: preset.value }}
                  className={cn('flex size-6 items-center justify-center rounded-full text-white outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2', selected && 'ring-2 ring-foreground/60 ring-offset-2 ring-offset-background')}
                >
                  {selected && <HugeiconsIcon icon={Tick02Icon} className="size-3.5" aria-hidden="true" />}
                </button>
              )
            })}
          </div>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="submit" disabled={saving}>{t('calendarSubscribe')}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
