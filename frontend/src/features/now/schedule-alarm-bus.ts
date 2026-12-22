import type { ScheduleDueItem } from '@/generated/accounts'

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
