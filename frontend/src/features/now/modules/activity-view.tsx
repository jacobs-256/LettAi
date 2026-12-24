import { t } from '@/i18n'
import type { OverviewActivity, OverviewTagCount, WeekStartsOn } from '@/generated/accounts'
import { SenderAvatar } from '@/features/mail/sender-avatar'
import { cn } from '@/lib/utils'
import { compareWeeks, thisWeekChart } from '../activity'
import { ActivityChart } from '../activity-chart'
import { useCountUp, type EntranceMode } from '../motion'
import type { NowRenderEnv } from './types'
import { TagWeekView } from './tags-view'

function Metric({ label, value, mode, delta }: {
  label: string
  value: number
  mode: EntranceMode
  delta?: { sign: '+' | '-'; diff: number } | null
}) {
  const shown = useCountUp(value, mode === 'first')
  return (
    <div className="flex flex-col gap-0.5">
      <span className="text-xs text-muted-foreground">{label}</span>
      <div className="flex items-baseline gap-1.5">
        <span className="text-2xl font-semibold tracking-tight tabular-nums text-foreground">{shown}</span>
        {delta && (
          <span
            className={cn(
              'rounded-full px-1.5 py-px text-[11px] font-medium tabular-nums',
              delta.sign === '+'
                ? 'bg-primary/10 text-primary'
                : 'bg-foreground/6 text-muted-foreground',
            )}
          >
            {delta.sign}{delta.diff}
          </span>
        )}
      </div>
    </div>
  )
}

/**
 * The first row: this week's counts and chart on the left, the tag pie on the
 * right, both the same height. Either side fills the row when the other is empty.
 * The comparison sentences stay available to assistive tech; the numbers already show them.
 */
export function ActivityView({ activity, tags, now, weekStartsOn, language, mode, contactAccountId, onOpenContact, onOpenTag }: {
  activity?: OverviewActivity
  tags: OverviewTagCount[]
  now: Date
  weekStartsOn: WeekStartsOn
  language: string
  mode: EntranceMode
  /** Any account; avatars are looked up by address. */
  contactAccountId: string
  onOpenContact: NowRenderEnv['actions']['onOpenContact']
  onOpenTag: (tagId: string) => void
}) {
  const split = activity !== undefined && tags.length > 0
  return (
    <div className={cn('grid h-full grid-cols-1 items-stretch gap-8', split && 'xl:grid-cols-12')}>
      {activity && (
        <div data-slot="now-activity-card" className={cn('flex h-full flex-col gap-4 rounded-2xl bg-muted/50 p-4 sm:p-5', split && 'xl:col-span-8')}>
          <Metrics activity={activity} mode={mode} />
          <ActivityChart days={thisWeekChart(activity.days, now, weekStartsOn)} now={now} language={language} mode={mode} />
          <Lines activity={activity} contactAccountId={contactAccountId} onOpenContact={onOpenContact} />
        </div>
      )}
      {tags.length > 0 && (
        <div role="group" aria-label={t('now:tagWeek')} className={cn('flex h-full min-w-0 flex-col gap-3 rounded-2xl bg-muted/50 p-4 sm:p-5', split && 'xl:col-span-4')}>
          <p className="text-xs font-medium text-muted-foreground">{t('now:tagWeek')}</p>
          <div className="flex flex-1 items-center">
            <TagWeekView tags={tags} onOpenTag={onOpenTag} pieClassName="size-28" />
          </div>
        </div>
      )}
    </div>
  )
}

function Metrics({ activity, mode }: { activity: OverviewActivity; mode: EntranceMode }) {
  const complete = activity.previousWeekComplete
  const received = compareWeeks(activity.receivedLastWeek, activity.receivedPreviousWeek, complete)
  const sent = compareWeeks(activity.sentLastWeek, activity.sentPreviousWeek, complete)
  const showSent = activity.sentLastWeek + activity.sentPreviousWeek > 0
  const receivedDelta = received.kind === 'more' ? { sign: '+' as const, diff: received.diff }
    : received.kind === 'fewer' ? { sign: '-' as const, diff: received.diff } : null
  const sentDelta = sent.kind === 'more' ? { sign: '+' as const, diff: sent.diff }
    : sent.kind === 'fewer' ? { sign: '-' as const, diff: sent.diff } : null
  return (
    <div aria-hidden className="flex flex-wrap items-end gap-x-6 gap-y-2">
      <Metric label={t('now:metricReceived7d')} value={activity.receivedLastWeek} mode={mode} delta={receivedDelta} />
      {showSent && <Metric label={t('now:metricSent7d')} value={activity.sentLastWeek} mode={mode} delta={sentDelta} />}
      <Metric label={t('now:metricToday')} value={activity.today.received} mode={mode} />
    </div>
  )
}

function Lines({ activity, contactAccountId, onOpenContact }: {
  activity: OverviewActivity
  contactAccountId: string
  onOpenContact: NowRenderEnv['actions']['onOpenContact']
}) {
  const complete = activity.previousWeekComplete
  const received = compareWeeks(activity.receivedLastWeek, activity.receivedPreviousWeek, complete)
  const sent = compareWeeks(activity.sentLastWeek, activity.sentPreviousWeek, complete)
  const showSent = activity.sentLastWeek + activity.sentPreviousWeek > 0
  const { today } = activity
  return (
    <div data-slot="now-activity-lines" className="flex flex-col gap-2 text-sm text-muted-foreground">
      <p className="sr-only">
        <span>{t(`now:receivedWeek.${received.kind}`, { count: activity.receivedLastWeek, diff: 'diff' in received ? received.diff : 0 })}</span>
        {showSent && <span>{t(`now:sentWeek.${sent.kind}`, { count: activity.sentLastWeek, diff: 'diff' in sent ? sent.diff : 0 })}</span>}
        <span>
          {today.received === 0 ? t('now:todayNone')
            : today.unread > 0 ? t('now:todayUnread', { count: today.received, unread: today.unread })
              : t('now:todayAllRead', { count: today.received })}
        </span>
      </p>
      {activity.topContacts.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-1 gap-y-1 pt-0.5">
          <span className="mr-1">{t('now:topContacts')}</span>
          {activity.topContacts.map((contact) => (
            <button
              key={contact.address}
              type="button"
              onClick={() => onOpenContact(contact)}
              className="flex max-w-48 items-center gap-1.5 rounded-full bg-background/60 py-0.5 pr-2.5 pl-0.5 text-foreground outline-none hover:bg-background focus-visible:ring-2 focus-visible:ring-ring"
            >
              <SenderAvatar sender={{ name: contact.name, address: contact.address }} accountId={contactAccountId} size="sm" className="size-5 text-[9px]" />
              <span className="truncate">{contact.name?.trim() || contact.address}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
