import type { Account, AccountSyncState, DayActivity, WeekStartsOn } from '@/generated/accounts'
import { accountProblem } from '@/features/accounts/account-status'
import { dateGroupBoundaries } from '@/features/mail/date-groups'

/**
 * The overview's `dayStarts`: local midnights from the start of last week
 * through today. The first seven are the previous calendar week; the rest are
 * this week so far. The Now page's week starts on Sunday, the same as the
 * calendar, and does not follow the message list's first day of the week.
 * Built from the local calendar date, so a day with a daylight-saving change
 * is 23 or 25 hours long.
 */
export function dayStarts(now: Date, weekStartsOn: WeekStartsOn = 'sunday'): string[] {
  const { lastWeek, today } = dateGroupBoundaries(now, weekStartsOn)
  const starts: string[] = []
  const cursor = new Date(lastWeek)
  while (cursor.getTime() <= today) {
    starts.push(new Date(cursor).toISOString())
    cursor.setDate(cursor.getDate() + 1)
  }
  return starts
}

/** The seven local days of the current week, future days included with no mail. */
export function thisWeekChart(days: DayActivity[], now: Date, weekStartsOn: WeekStartsOn = 'sunday'): DayActivity[] {
  const { thisWeek } = dateGroupBoundaries(now, weekStartsOn)
  const key = (time: number) => {
    const date = new Date(time)
    return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`
  }
  const byDay = new Map(days.map((day) => [key(Date.parse(day.start)), day]))
  return Array.from({ length: 7 }, (_, index) => {
    const start = new Date(thisWeek)
    start.setDate(start.getDate() + index)
    return byDay.get(key(start.getTime())) ?? { start: start.toISOString(), received: 0, sent: 0 }
  })
}

export type WeekComparison =
  | { kind: 'only' }
  | { kind: 'same' }
  | { kind: 'more' | 'fewer'; diff: number }

/**
 * How this week compares with last week: only when the cache
 * holds both weeks, and a small change (two messages or a tenth) counts as the same.
 */
export function compareWeeks(last: number, previous: number, complete: boolean): WeekComparison {
  if (!complete) return { kind: 'only' }
  const diff = last - previous
  if (Math.abs(diff) <= Math.max(2, Math.round(previous * 0.1))) return { kind: 'same' }
  return diff > 0 ? { kind: 'more', diff } : { kind: 'fewer', diff: -diff }
}

export type SyncSummary =
  | { kind: 'synced'; at: string }
  | { kind: 'syncing' }
  | { kind: 'issue' }

/**
 * One line for every account: a problem anywhere wins, then a round in
 * progress (or an account that has not finished one yet), else the oldest
 * last successful sync, so "synced 2 minutes ago" holds for every mailbox.
 * `null` with no accounts or before any account reported its state.
 */
export function syncSummary(accounts: Account[], syncStates: Record<string, AccountSyncState>): SyncSummary | null {
  if (accounts.length === 0) return null
  if (accounts.some((account) => accountProblem(account, syncStates[account.id]) !== null)) return { kind: 'issue' }
  const states = accounts.map((account) => syncStates[account.id])
  if (states.some((state) => state?.phase === 'syncing')) return { kind: 'syncing' }
  if (states.some((state) => state === undefined)) return null
  const times = states.map((state) => state && lastSynced(state))
  if (times.some((time) => time == null)) return { kind: 'syncing' }
  const oldest = Math.min(...times.map((time) => Date.parse(time!)))
  return { kind: 'synced', at: new Date(oldest).toISOString() }
}

/** The account's last full round, or else its folders' oldest one. */
function lastSynced(state: AccountSyncState): string | null {
  if (state.lastSyncedAt) return state.lastSyncedAt
  const folders = state.folders.map((folder) => folder.lastSyncedAt)
  if (folders.length === 0 || folders.some((time) => !time)) return null
  return folders.reduce((oldest, time) => (Date.parse(time!) < Date.parse(oldest!) ? time : oldest))
}
