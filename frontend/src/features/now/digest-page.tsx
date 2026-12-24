import { useEffect, useRef, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { Mail01Icon } from '@hugeicons/core-free-icons'
import { HugeiconsIcon } from '@hugeicons/react'
import { ErrorNotice } from '@/components/error-notice'
import type { PeriodDigest, PeriodDigestCadence, PeriodDigestMail } from '@/generated/accounts'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type { LettaiClient } from '@/lib/lettai-client'
import { cn } from '@/lib/utils'

const DIGESTS_KEY = ['period-digests'] as const

const CADENCE_LABEL = {
  daily: 'mail:digestDaily',
  weekly: 'mail:digestWeekly',
  monthly: 'mail:digestMonthly',
} as const satisfies Record<PeriodDigestCadence, string>

function parseStamp(value: string) {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? null : date
}

function formatStamp(value: string, language: string, withTime: boolean) {
  const date = parseStamp(value)
  if (!date) return value
  return new Intl.DateTimeFormat(language, {
    month: 'short',
    day: 'numeric',
    ...(withTime ? { hour: '2-digit', minute: '2-digit' } : {}),
  }).format(date)
}

/** The name a person scans for in the list: a day, a week, or the month covered. */
function periodName(digest: PeriodDigest, language: string) {
  const start = parseStamp(digest.rangeStart)
  const end = parseStamp(digest.rangeEnd)
  if (!start || !end) return formatStamp(digest.rangeEnd, language, false)
  if (digest.cadence === 'monthly') {
    return new Intl.DateTimeFormat(language, { year: 'numeric', month: 'long' }).format(start)
  }
  if (digest.cadence === 'daily') return formatStamp(digest.rangeEnd, language, false)
  const sameMonth = start.getFullYear() === end.getFullYear() && start.getMonth() === end.getMonth()
  const startText = formatStamp(digest.rangeStart, language, false)
  const endText = sameMonth
    ? new Intl.DateTimeFormat(language, { day: 'numeric' }).format(end)
    : formatStamp(digest.rangeEnd, language, false)
  return `${startText} – ${endText}`
}

function DigestSections({
  digest,
  onOpenEmail,
  heading = 'h2',
}: {
  digest: PeriodDigest
  onOpenEmail: (email: { id: string; accountId: string }) => void
  /** Topic headings sit under the page title on Summaries, and under the module title on Now. */
  heading?: 'h2' | 'h3'
}) {
  useTranslation()
  const sections = digest.sections.length > 0
    ? digest.sections
    : [{ heading: '', body: digest.body, mails: digest.mails }]
  const split = sections.length > 1
  const Heading = heading
  return (
    <div className={cn('flex flex-col', split ? 'mt-10 gap-10' : 'mt-6')}>
      {sections.map((section, index) => {
        const title = section.heading.trim()
        return (
          <section key={`${section.heading}-${index}`} className={cn(split && 'flex gap-3')}>
            {split && (
              <span className="mt-1 w-5 shrink-0 text-right text-xs font-medium tabular-nums text-muted-foreground" aria-hidden>
                {index + 1}
              </span>
            )}
            <div className="min-w-0 flex-1">
              {split && title && <Heading className="text-lg font-semibold tracking-tight">{title}</Heading>}
              {section.body.trim() && (
                <p className={cn('text-sm leading-7 whitespace-pre-wrap text-foreground/80 select-text', split && title && 'mt-1.5')}>{section.body}</p>
              )}
              <RelatedMails mails={section.mails} onOpenEmail={onOpenEmail} />
            </div>
          </section>
        )
      })}
    </div>
  )
}

function RelatedMails({
  mails,
  onOpenEmail,
}: {
  mails: PeriodDigestMail[]
  onOpenEmail: (email: { id: string; accountId: string }) => void
}) {
  useTranslation()
  if (mails.length === 0) return null
  return (
    <div className="mt-5">
      <h3 className="text-xs font-medium text-muted-foreground">{t('mail:digestRelated')}</h3>
      <ul className="mt-2 flex flex-col gap-2">
        {mails.map((mail) => {
          const subject = mail.subject.trim() || t('mail:digestNoSubject')
          const note = mail.note.trim()
          const sender = mail.sender.trim()
          return (
            <li key={mail.emailId}>
              <button
                type="button"
                className="flex w-full items-start gap-2.5 rounded-xl bg-muted/40 px-3 py-2.5 text-left hover:bg-muted/70"
                aria-label={t('mail:digestOpenMessage', { subject })}
                onClick={() => onOpenEmail({ id: mail.emailId, accountId: mail.accountId })}
              >
                <HugeiconsIcon icon={Mail01Icon} className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1">
                  <span className="block text-sm font-medium leading-5">{subject}</span>
                  {sender && <span className="mt-0.5 block truncate text-xs text-muted-foreground">{sender}</span>}
                  {note && <span className="mt-1 block text-sm leading-6 text-foreground/70">{note}</span>}
                </span>
              </button>
            </li>
          )
        })}
      </ul>
    </div>
  )
}

function rangeText(digest: PeriodDigest, language: string) {
  return `${formatStamp(digest.rangeStart, language, true)} – ${formatStamp(digest.rangeEnd, language, true)}`
}

function PeriodList({
  items,
  selectedId,
  language,
  onSelect,
}: {
  items: PeriodDigest[]
  selectedId: string
  language: string
  onSelect: (id: string) => void
}) {
  useTranslation()
  const move = (fromId: string, delta: number) => {
    const index = items.findIndex((item) => item.id === fromId)
    const next = items[index + delta]
    if (!next) return
    onSelect(next.id)
    document.getElementById(`digest-period-${next.id}`)?.focus()
  }
  return (
    <div
      role="listbox"
      aria-label={t('mail:digestPeriods')}
      className="flex shrink-0 gap-1 overflow-x-auto bg-muted/40 px-3 py-3 md:w-72 md:flex-col md:overflow-y-auto md:px-2"
    >
      {items.map((digest) => {
        const active = digest.id === selectedId
        return (
          <button
            key={digest.id}
            id={`digest-period-${digest.id}`}
            type="button"
            role="option"
            aria-selected={active}
            onClick={() => onSelect(digest.id)}
            onKeyDown={(event) => {
              const delta = event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? -1 : 0
              if (!delta) return
              event.preventDefault()
              move(digest.id, delta)
            }}
            className={cn(
              'flex w-44 shrink-0 flex-col items-start gap-0.5 rounded-lg px-3 py-2 text-left md:w-full md:shrink',
              active ? 'bg-background shadow-sm' : 'hover:bg-foreground/5',
            )}
          >
            <span className="flex w-full items-baseline justify-between gap-2 text-xs text-muted-foreground">
              <span className="truncate tabular-nums">{periodName(digest, language)}</span>
              <span className="shrink-0">{t(CADENCE_LABEL[digest.cadence])}</span>
            </span>
            <span className={cn('line-clamp-2 text-sm', active && 'font-medium')}>{digest.title}</span>
          </button>
        )
      })}
    </div>
  )
}

function DigestReading({
  digest,
  language,
  onOpenEmail,
}: {
  digest: PeriodDigest
  language: string
  onOpenEmail: (email: { id: string; accountId: string }) => void
}) {
  useTranslation()
  const scroller = useRef<HTMLDivElement>(null)
  useEffect(() => {
    scroller.current?.scrollTo(0, 0)
  }, [digest.id])
  return (
    <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto px-6 py-8 md:px-12">
      <article className="max-w-2xl">
        <h1 className="text-2xl font-semibold tracking-tight text-balance">{digest.title}</h1>
        <p className="mt-2 text-sm text-muted-foreground tabular-nums">
          {t(CADENCE_LABEL[digest.cadence])}
          <span aria-hidden> · </span>
          {rangeText(digest, language)}
        </p>
        <DigestSections digest={digest} onOpenEmail={onOpenEmail} />
      </article>
    </div>
  )
}

const PAGE_MS = 3_000

/** One Now card per subject. A single subject stays put; several take turns. */
function digestPages(digest: PeriodDigest) {
  const sections = digest.sections.length > 0
    ? digest.sections
    : [{ heading: '', body: digest.body, mails: digest.mails }]
  return sections
    .map((section) => ({ heading: section.heading.trim(), body: section.body.trim().replace(/\s+/g, ' ') }))
    .filter((page) => page.heading !== '' || page.body !== '')
}

/** The newest saved summary, for the Now page. Nothing when the feature is off or none exist yet. */
export function LatestDigest({
  client,
  enabled,
  onOpen,
  className,
}: {
  client: LettaiClient
  enabled: boolean
  onOpen: () => void
  className?: string
}) {
  const { i18n } = useTranslation()
  const query = useQuery({
    queryKey: DIGESTS_KEY,
    queryFn: () => client.periodDigestsList(),
    enabled,
    refetchInterval: enabled ? 60_000 : false,
  })
  const digest = query.data?.items[0]
  if (!enabled || !digest) return null
  return <LatestDigestCard digest={digest} language={i18n.language} onOpen={onOpen} className={className} />
}

function LatestDigestCard({ digest, language, onOpen, className }: { digest: PeriodDigest; language: string; onOpen: () => void; className?: string }) {
  const pages = digestPages(digest)
  const [index, setIndex] = useState(0)
  const [paused, setPaused] = useState(false)
  const [seenId, setSeenId] = useState(digest.id)
  if (seenId !== digest.id) {
    setSeenId(digest.id)
    setIndex(0)
  } else if (pages.length > 0 && index >= pages.length) {
    setIndex(0)
  }
  const page = pages.length === 0 ? 0 : index % pages.length
  useEffect(() => {
    if (paused || pages.length < 2) return
    const timer = setInterval(() => setIndex((current) => (current + 1) % pages.length), PAGE_MS)
    return () => clearInterval(timer)
  }, [paused, pages.length, digest.id])
  return (
    <section
      aria-label={t('mail:digestView')}
      className={className}
      onPointerEnter={() => setPaused(true)}
      onPointerLeave={() => setPaused(false)}
    >
      <div className="flex items-baseline justify-between gap-3 px-3">
        <h2 className="text-xs font-medium text-muted-foreground">{t('mail:digestView')}</h2>
        <button type="button" className="text-xs text-muted-foreground hover:text-foreground" onClick={onOpen}>{t('mail:digestOpenAll')}</button>
      </div>
      <button type="button" onClick={onOpen} className="mt-2 block w-full overflow-hidden rounded-xl px-3 py-2 text-left hover:bg-foreground/5">
        <span className="block text-sm font-medium">{digest.title}</span>
        <span className="mt-0.5 block text-xs text-muted-foreground tabular-nums">
          {t(CADENCE_LABEL[digest.cadence])}
          <span aria-hidden> · </span>
          {rangeText(digest, language)}
        </span>
        {pages.length > 0 && (
          <span className="mt-2 block overflow-hidden rounded-lg bg-muted/40 px-2.5 py-2">
            <span
              className="flex transition-transform duration-500 ease-[cubic-bezier(0.2,0,0,1)] motion-reduce:transition-none"
              style={{ transform: `translateX(-${page * 100}%)` }}
            >
              {pages.map((item, dot) => (
                <span key={`${item.heading}-${dot}`} className="w-full shrink-0" aria-hidden={dot === page ? undefined : true}>
                  {item.heading && <span className="block truncate text-sm font-medium text-foreground">{item.heading}</span>}
                  {item.body && <span className="mt-0.5 line-clamp-2 block text-sm leading-6 text-muted-foreground">{item.body}</span>}
                </span>
              ))}
            </span>
          </span>
        )}
        {pages.length > 1 && (
          <span className="mt-2 flex items-center justify-center gap-1" aria-hidden>
            {pages.map((item, dot) => (
              <span key={`${item.heading}-${dot}`} className={cn('size-1 rounded-full', dot === page ? 'bg-foreground/70' : 'bg-foreground/25')} />
            ))}
          </span>
        )}
      </button>
    </section>
  )
}

/**
 * Saved summaries, newest period first. The list is for choosing a period;
 * the reading side is the one period, with the messages it points at.
 */
export function DigestPage({
  client,
  onOpenEmail,
}: {
  client: LettaiClient
  onOpenEmail: (email: { id: string; accountId: string }) => void
}) {
  const { i18n } = useTranslation()
  const [picked, setPicked] = useState<string | null>(null)
  const query = useQuery({
    queryKey: DIGESTS_KEY,
    queryFn: () => client.periodDigestsList(),
    refetchInterval: 60_000,
  })
  const items = query.data?.items ?? []
  const selected = items.find((item) => item.id === picked) ?? items[0] ?? null
  return (
    <section aria-label={t('mail:digestView')} data-slot="digest-page" className="flex min-h-0 flex-1 flex-col bg-background">
      {query.isError && items.length === 0 ? (
        <ErrorNotice
          layout="centered"
          message={errorText(query.error) || t('mail:digestFailed')}
          actionLabel={t('mail:retry')}
          onAction={() => { void query.refetch() }}
        />
      ) : items.length === 0 && !query.isPending ? (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center px-6 text-center">
          <h1 className="text-lg font-medium">{t('mail:digestView')}</h1>
          <p className="mt-2 max-w-sm text-sm text-muted-foreground">{t('mail:digestEmpty')}</p>
        </div>
      ) : selected ? (
        <div className="flex min-h-0 flex-1 flex-col md:flex-row">
          <PeriodList items={items} selectedId={selected.id} language={i18n.language} onSelect={setPicked} />
          <DigestReading digest={selected} language={i18n.language} onOpenEmail={onOpenEmail} />
        </div>
      ) : (
        <div aria-busy="true" className="min-h-0 flex-1" />
      )}
    </section>
  )
}
