import { useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Tick02Icon } from '@hugeicons/core-free-icons'
import { HugeiconsIcon } from '@hugeicons/react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { ACCOUNT_COLORS } from '@/features/accounts/account-color'
import { errorText } from '@/i18n/errors'
import { LettaiClientError, type LettaiClient } from '@/lib/lettai-client'
import { cn } from '@/lib/utils'

function randomCalendarColor() {
  return ACCOUNT_COLORS[Math.floor(Math.random() * ACCOUNT_COLORS.length)].value
}

function dateValue(day: Date) {
  return `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, '0')}-${String(day.getDate()).padStart(2, '0')}`
}

function atTime(value: string, time: string) {
  const [year, month, day] = value.split('-').map(Number)
  const [hour, minute] = time.split(':').map(Number)
  return new Date(year, month - 1, day, hour, minute)
}

function failureText(error: unknown, fallback: (field: string | null) => string | null) {
  if (error instanceof LettaiClientError) {
    const field = 'field' in error.failure ? error.failure.field : null
    return fallback(typeof field === 'string' ? field : null) ?? errorText(error)
  }
  return errorText(error)
}

export function EventDialog({ client, day, open, onClose, onSaved }: {
  client: LettaiClient
  day: Date
  open: boolean
  onClose: () => void
  onSaved: () => void
}) {
  const { t } = useTranslation('mail')
  const [title, setTitle] = useState('')
  const [date, setDate] = useState(() => dateValue(day))
  const [allDay, setAllDay] = useState(false)
  const [start, setStart] = useState('09:00')
  const [end, setEnd] = useState('10:00')
  const [location, setLocation] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)

  async function submit(event: FormEvent) {
    event.preventDefault()
    const startAt = allDay ? atTime(date, '00:00') : atTime(date, start)
    const endAt = allDay ? new Date(atTime(date, '00:00').getFullYear(), atTime(date, '00:00').getMonth(), atTime(date, '00:00').getDate() + 1) : atTime(date, end)
    if (!title.trim() || Number.isNaN(startAt.getTime()) || Number.isNaN(endAt.getTime()) || endAt <= startAt) {
      setError(t('calendarEventInvalid'))
      return
    }
    setSaving(true)
    setError(null)
    try {
      await client.schedulesSaveEvent({ title, location, allDay, startAt: startAt.toISOString(), endAt: endAt.toISOString() })
      onSaved()
      onClose()
    } catch (caught) {
      setError(failureText(caught, (field) => field === 'calendar.title' || field === 'calendar.time' ? t('calendarEventInvalid') : null))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose() }}>
      <DialogContent>
        <DialogHeader><DialogTitle>{t('calendarNewEvent')}</DialogTitle></DialogHeader>
        <form onSubmit={submit} className="grid gap-3">
          <Input value={title} onChange={(event) => setTitle(event.target.value)} placeholder={t('calendarEventTitle')} aria-label={t('calendarEventTitle')} />
          <Input type="date" value={date} onChange={(event) => setDate(event.target.value)} aria-label={t('calendarEventDate')} />
          <label className="flex items-center gap-2 text-sm text-muted-foreground">
            <input type="checkbox" checked={allDay} onChange={(event) => setAllDay(event.target.checked)} />
            {t('calendarAllDay')}
          </label>
          {!allDay && (
            <div className="grid grid-cols-2 gap-2">
              <Input type="time" value={start} onChange={(event) => setStart(event.target.value)} aria-label={t('calendarStart')} />
              <Input type="time" value={end} onChange={(event) => setEnd(event.target.value)} aria-label={t('calendarEnd')} />
            </div>
          )}
          <Input value={location} onChange={(event) => setLocation(event.target.value)} placeholder={t('calendarLocation')} aria-label={t('calendarLocation')} />
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={onClose}>{t('calendarCancel')}</Button>
            <Button type="submit" disabled={saving}>{t('calendarSave')}</Button>
          </DialogFooter>
        </form>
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
