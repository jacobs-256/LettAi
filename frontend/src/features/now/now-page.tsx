import { t } from '@/i18n'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { HugeiconsIcon } from '@hugeicons/react'
import { Alert02Icon, Cancel01Icon, MailUpload01Icon, SparklesIcon } from '@hugeicons/core-free-icons'
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query'
import type { Account, AccountSyncState, CodeCandidate, Folder, OutboxItem, OverviewCode } from '@/generated/accounts'
import { ErrorNotice } from '@/components/error-notice'
import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { AiMark } from '@/features/ai/ai-mark'
import { toast } from '@/components/ui/toast'
import { cn } from '@/lib/utils'
import { errorDetail } from '@/i18n/errors'
import { latestSettingsSnapshot } from '@/lib/settings-cache'
import type { LettaiClient } from '@/lib/lettai-client'
import { mailKeys } from '@/lib/query-client'
import { usePrefersReducedMotion } from '@/hooks/use-reduced-motion'
import { useSettings, useUpdateNow } from '@/features/settings/settings-queries'
import { accountIssues, accountProblem } from '@/features/accounts/account-status'
import { signInNeeded } from '@/features/accounts/sign-in-state'
import { emailQuery } from '@/features/mail/format'
import type { Mailbox } from '@/features/mail/mailbox'
import { readyVerificationCode, type VerificationCodes, type VerificationTarget } from '@/features/mail/use-verification-codes'
import { lineContext, lineKey, localDay, type LineContext, type NowKey } from './greeting'
import { useAmbientContext } from './ambient/context'
import { NowAmbient } from './ambient/now-ambient'
import { useNowAmbientMode, useNowAmbientScene } from './ambient/preference'
import { useNowMailActions } from './use-now-mail-actions'
import { nowSuggestions } from './now-suggestions'
import { useFirstVisitToday, useLastVisit, useMinuteClock } from './visit'
import { entranceMode, motionProps } from './motion'
import { useFreshCodes } from './use-fresh-codes'
import { GreetingIcon } from './greeting-icon'
import { dayStarts } from './activity'
import { SummaryLine } from './summary-line'
import { useSharedAssistantChat } from '@/features/ai/assistant-chat-context'
import { useAssistantUsable } from '@/features/ai/use-assistant-usable'
import type { OpenEmailConversation } from '@/features/ai/chat-history'
import { NowChatShell } from './now-chat'
import { useNowSummary } from './use-now-summary'
import { ANCHORED_ID, suppressed } from './modules/arrange'
import { visibleTodayEvents } from './today-events'
import { TodaySchedule } from './today-schedule'
import { LatestDigest } from './digest-page'
import { OVERVIEW_CODES } from './modules/codes'
import { DEFAULT_NOW } from './modules/defaults'
import { UNREAD_ROWS } from './modules/inbox'
import { ModuleSection } from './modules/module-section'
import { moduleById } from './modules/registry'
import { useSnoozed } from './modules/snooze'
import type { AttentionItem, NowContext, NowData, NowModule, NowModuleId, NowRenderEnv, ShownCode } from './modules/types'
import { useModuleOrder } from './modules/use-module-order'

/** The unified inbox with the Unread filter, newest first, as the workbench asks for it. */
const UNREAD_QUERY = emailQuery({ folderRole: 'inbox', archive: 'exclude', unread: true, limit: UNREAD_ROWS })
/** Unread priority mail in the unified inbox, surfaced ahead of general unread mail. */
const PRIORITY_UNREAD_QUERY = emailQuery({ folderRole: 'inbox', archive: 'exclude', unread: true, priority: true, limit: UNREAD_ROWS })
/** How many of 12 columns a module wants. Alerts stay a full row; the rest share a row in pairs. */
const PREFERRED_SPAN: Record<NowModuleId, number> = {
  attention: 12,
  codes: 6,
  drafts: 6,
  away: 6,
  inbox: 6,
  cleanup: 6,
  activity: 12,
}

const SPAN_CLASS: Record<number, string> = {
  6: 'xl:col-span-6',
  8: 'xl:col-span-8',
  12: 'xl:col-span-12',
}

/**
 * Packs modules into full-width rows, stretching a short last row so nothing sits in a hole.
 * When today's schedule sits beside the inbox, that pair is its own row: inbox takes 8, the schedule the rest.
 */
function moduleSpans(modules: NowModule[], inboxWithSchedule = false): Map<NowModuleId, string> {
  const placed: { id: NowModuleId; span: number }[] = []
  let row: { id: NowModuleId; span: number }[] = []
  let used = 0
  const flush = () => {
    if (row.length === 0) return
    const slack = 12 - used
    if (slack > 0) row[row.length - 1] = { ...row[row.length - 1], span: row[row.length - 1].span + slack }
    placed.push(...row)
    row = []
    used = 0
  }
  for (const module of modules) {
    if (inboxWithSchedule && module.id === 'inbox') {
      if (used > 0) flush()
      row.push({ id: module.id, span: 8 })
      used = 12
      flush()
      continue
    }
    const span = PREFERRED_SPAN[module.id]
    if (used > 0 && used + span > 12) flush()
    row.push({ id: module.id, span })
    used += span
    if (used === 12) flush()
  }
  flush()
  return new Map(placed.map((item) => [item.id, SPAN_CLASS[item.span]]))
}

export type NowPageProps = {
  client: LettaiClient
  /** In the user's display order. */
  accounts: Account[]
  accountIds?: string[] | null
  folders: Folder[]
  syncStates: Record<string, AccountSyncState>
  draftCount: number
  /** Unfinished sends, as the outbox view lists them. */
  outbox: OutboxItem[]
  onSelectMailbox: (mailbox: Mailbox) => void
  /** The unified inbox with the Unread filter on. */
  onOpenUnread: () => void
  /** The unified inbox with the Priority filter on. */
  onOpenPriority?: () => void
  /** The unified inbox drilled into a Focused Inbox category sub-view. */
  onOpenCategory?: (category: 'notifications' | 'newsletters') => void
  /** One person's mail across folders and accounts, in the workbench's contact view. */
  onOpenContact: (contact: { address: string; name: string | null }) => void
  onOpenAccount: (accountId: string) => void
  /** Shows the message in the reader, in the view it belongs to. */
  onOpenEmail: (email: { id: string; accountId: string }) => void
  /** Opens a draft the assistant wrote, in the compose window. */
  onOpenDraft?: (draftId: string) => void
  /** A conversation started under an email opens that email instead of this page's dialog. */
  onOpenEmailConversation?: OpenEmailConversation
  /** Opens the quick AI connection dialog when the user clicks the gentle setup strip. */
  onConnectAi?: () => void
  /** Changes when something outside (the command palette) asks to start typing to the assistant. */
  focusInputToken?: number
  /** Open on the conversation rather than the overview: the assistant's island just handed it over. */
  openConversation?: boolean
  /** The workbench's shared verification-code controller: recognition and copying behave as in the list and reader. */
  verification: VerificationCodes
}

/**
 * The Now page (now-page.md): a greeting and what is going on in the mailbox,
 * all computed on this device. It fills the island; the content sits in one
 * column, vertically centred while it is shorter than the island and
 * scrolling when taller. Sections appear only with content.
 */
export const NOW_AI_PROMPT_DISMISSED_KEY = 'lettai.now.aiPromptDismissed'

function readAiPromptDismissed(): boolean {
  try { return localStorage.getItem(NOW_AI_PROMPT_DISMISSED_KEY) === '1' } catch { return false }
}

export function NowPage({ client, accounts, accountIds, folders, syncStates, draftCount, outbox, onSelectMailbox, onOpenUnread, onOpenPriority, onOpenCategory, onOpenContact, onOpenAccount, onOpenEmail, onOpenDraft, onOpenEmailConversation, onConnectAi, focusInputToken, openConversation = false, verification }: NowPageProps) {
  const ambientContext = useAmbientContext()
  const { now, language, segment } = ambientContext
  const minute = useMinuteClock()
  const since = useLastVisit()
  const firstToday = useFirstVisitToday()
  const reducedMotion = usePrefersReducedMotion()
  // The day's first visit plays the full entrance, later ones a lighter one; reduced motion neither.
  const mode = entranceMode(firstToday, reducedMotion)
  const settings = useSettings(client)
  // The conversation lives above this page (it survives leaving it); the input shows only while the assistant is usable.
  const chat = useSharedAssistantChat()
  const assistant = useAssistantUsable(client)
  const assistantEnabled = settings.data?.settings.assistant.enabled ?? true
  const [aiPromptDismissed, setAiPromptDismissed] = useState(readAiPromptDismissed)
  const dismissAiPrompt = () => {
    setAiPromptDismissed(true)
    try { localStorage.setItem(NOW_AI_PROMPT_DISMISSED_KEY, '1') } catch { /* ignore storage errors */ }
  }
  const showAiPrompt = Boolean(onConnectAi && assistantEnabled && !assistant.usable && !aiPromptDismissed)
  const chatOn = chat !== null && assistant.usable
  // Sunday through Saturday, the same week the calendar shows. Not the message
  // list's first day of the week. Recomputed when the day clock passes midnight.
  const weekStartsOn = 'sunday' as const
  const starts = dayStarts(now, weekStartsOn)
  const profileScoped = accountIds != null
  const scopeKey = JSON.stringify(accountIds ?? null)
  const overview = useQuery({
    queryKey: [...mailKeys.overview(since, starts), scopeKey],
    queryFn: () => client.getMailOverview({ since, dayStarts: starts, ...(profileScoped ? { accountIds } : {}) }),
    placeholderData: (previous, query) => query?.queryKey.at(-1) === scopeKey ? previous : undefined,
  })
  // Under the mail list keys, so read marks, deletions and sync rounds update it like any list.
  const sources = JSON.stringify(accounts.map(({ id, mailboxSourceId }) => [id, mailboxSourceId]).sort())
  const unreadQuery = profileScoped ? { ...UNREAD_QUERY, accountIds } : UNREAD_QUERY
  const priorityQuery = profileScoped ? { ...PRIORITY_UNREAD_QUERY, accountIds } : PRIORITY_UNREAD_QUERY
  const unreadList = useInfiniteQuery({
    queryKey: mailKeys.emails(sources, unreadQuery),
    queryFn: () => client.listEmails(unreadQuery),
    initialPageParam: null as string | null,
    getNextPageParam: () => null,
  })
  const priorityUnreadList = useInfiniteQuery({
    queryKey: mailKeys.emails(sources, priorityQuery),
    queryFn: () => client.listEmails(priorityQuery),
    initialPageParam: null as string | null,
    getNextPageParam: () => null,
  })
  const refetchUnread = unreadList.refetch
  const refetchPriorityUnread = priorityUnreadList.refetch
  useInboxRefresh(folders, syncStates, () => Promise.all([refetchUnread(), refetchPriorityUnread()]))

  // Nothing but the backdrop until both answers are in (or failed), so the
  // greeting never moves once shown; after that it stays.
  const [shown, setShown] = useState(false)
  if (!shown && !overview.isPending && !unreadList.isPending) setShown(true)
  const todayKey = localDay(now)
  const todayRange = useMemo(() => {
    const [year, month, day] = todayKey.split('-').map(Number)
    const start = new Date(year, month - 1, day)
    const end = new Date(year, month - 1, day + 1)
    return { start: start.toISOString(), end: end.toISOString() }
  }, [todayKey])
  const todaySchedule = useQuery({
    queryKey: ['schedules', todayRange.start, todayRange.end],
    queryFn: () => client.schedulesWindow(todayRange),
    staleTime: 30_000,
  })
  const todayEvents = visibleTodayEvents(todaySchedule.data?.events ?? [], todaySchedule.data?.sources ?? [])

  const data = overview.data
  // The AI sentence starts once the overview is in, for the same period the page shows.
  const summary = useNowSummary({ client, enabled: !profileScoped, ready: data !== undefined, since, dayStarts: starts })
  const freshCodes = useFreshCodes(data?.verificationCodes ?? [])
  const freshCandidates = useFreshCodes(data?.codeCandidates ?? [])
  useCodeTargets(verification, [...freshCodes, ...freshCandidates])
  // Only codes the shared recognizer has confirmed, so every one shown can be copied. A candidate
  // (a likely verification mail the overview found no code in yet) counts once the recognizer says so.
  const codes = [...freshCodes, ...freshCandidates].flatMap((code): ShownCode[] => {
    const ready = readyVerificationCode(verification.status(code.emailId))
    return ready ? [{ emailId: code.emailId, accountId: code.accountId, from: code.from, receivedAt: code.receivedAt, ready }] : []
  }).sort((a, b) => Date.parse(b.receivedAt) - Date.parse(a.receivedAt)).slice(0, OVERVIEW_CODES)

  // Needs attention: accounts that stopped, sends that failed or may not have gone. Drafts are a module of their own.
  const attention: AttentionItem[] = accounts.flatMap((account): AttentionItem[] => {
    const sync = syncStates[account.id]
    if (accountProblem(account, sync) !== 'stopped') return []
    const issues = accountIssues(account, sync)
    const key = issues.needsTrust ? 'now:accountConfirm'
      : signInNeeded(account, issues.stoppedForSignIn) ? 'now:accountSignIn' : 'now:accountStopped'
    return [{ id: `account:${account.id}`, icon: Alert02Icon, tone: 'alert', avatar: account, label: t(key, { account: account.displayName }), onClick: () => onOpenAccount(account.id) }]
  })
  const failed = outbox.filter((item) => item.state === 'failed').length
  const unknown = outbox.filter((item) => item.state === 'unknown').length
  if (failed > 0) attention.push({ id: 'failed', icon: MailUpload01Icon, tone: 'alert', label: t('now:outboxFailed', { count: failed }), onClick: () => onSelectMailbox({ kind: 'outbox' }) })
  if (unknown > 0) attention.push({ id: 'unknown', icon: MailUpload01Icon, tone: 'alert', label: t('now:outboxUnknown', { count: unknown }), onClick: () => onSelectMailbox({ kind: 'outbox' }) })
  // Drafts never set the "attention" line: they pile up and never clear themselves.
  const urgent = attention.length > 0

  // Unread in the unified inbox, as the sidebar counts it; unknown counts show nothing.
  const inboxes = folders.filter((folder) => folder.selectable && folder.role === 'inbox')
  const unread = inboxes.every((folder) => folder.countsKnown) ? inboxes.reduce((total, folder) => total + folder.unreadCount, 0) : 0
  const accountUnread = accounts.length >= 2
    ? accounts.flatMap((account) => {
      const folder = inboxes.find((item) => item.accountId === account.id)
      return folder && folder.countsKnown ? [{ account, folder, unread: folder.unreadCount }] : []
    })
    : []
  const priorityItems = priorityUnreadList.data?.pages[0]?.items ?? []
  const priorityIds = new Set(priorityItems.map((email) => email.id))
  const unreadRows = [
    ...priorityItems,
    ...(unreadList.data?.pages[0]?.items ?? []).filter((email) => !priorityIds.has(email.id)),
  ].slice(0, UNREAD_ROWS)
  const focusedInboxOn = settings.data?.settings.mail.focusedInbox ?? true
  const inboxRows = focusedInboxOn && data?.focusedUnread !== undefined ? data.focusedUnread : unreadRows
  const categoryUnread = focusedInboxOn ? data?.categoryUnread : undefined
  const starredUnread = data?.starredUnread ?? 0
  const priorityUnread = data?.priorityUnread ?? 0
  const newMail = data?.newMail.total ?? 0
  const attachments = data?.recentAttachments ?? []
  const moduleData: NowData = {
    attention,
    draftCount,
    codes,
    inbox: { newMail, unread, starredUnread, priorityUnread, categoryUnread, rows: inboxRows, accountUnread },
    attachments,
    activity: data?.activity,
    tagWeek: data?.tagWeek ?? [],
    away: { sinceTime: Date.parse(since), ms: now.getTime() - Date.parse(since), total: newMail, senders: data?.newMail.senders ?? [] },
    unreadSenders: data?.unreadSenders ?? [],
  }
  const [ambientMode] = useNowAmbientMode()
  const [ambientScene] = useNowAmbientScene()
  const [inConversation, setInConversation] = useState(openConversation)
  const mailActions = useNowMailActions(client)
  const context = lineContext(now, language, { attention: urgent, newMail, unread })
  const nothingPending = data !== undefined && attention.length === 0 && draftCount === 0 && newMail === 0 && unread === 0
    && starredUnread === 0 && priorityUnread === 0 && (categoryUnread?.notifications ?? 0) === 0 && (categoryUnread?.newsletters ?? 0) === 0
    && codes.length === 0

  const defaultId = settings.data?.settings.compose.defaultAccountId
  const name = (accounts.find((account) => account.id === defaultId) ?? accounts[0])?.senderName?.trim() || null
  const greeting = name ? t(`now:greetingNamed.${segment}`, { name }) : t(`now:greeting.${segment}`)
  const date = new Intl.DateTimeFormat(language, { month: 'long', day: 'numeric', weekday: 'long' }).format(now)
  const quietBadge = nothingPending ? (
    <div data-slot="now-quiet-badge" className="inline-flex w-fit items-center gap-2 rounded-full bg-muted/55 px-3.5 py-1.5 text-sm text-muted-foreground">
      <HugeiconsIcon aria-hidden icon={SparklesIcon} className="size-3.5 shrink-0 text-primary/70" />
      <span>{context.kind !== 'clear' ? t('now:allClear') : t('now:quietMoment')}</span>
    </div>
  ) : null

  // The order is worked out once for the stay; hiding and snoozing apply as they happen.
  const nowSettings = settings.data?.settings.now ?? DEFAULT_NOW
  const sinceTime = Date.parse(since)
  const slots = useModuleOrder(shown && !settings.isPending, nowSettings, { now, awayMs: now.getTime() - sinceTime, firstToday, data: moduleData } satisfies NowContext)
  const { snoozed, snooze, restore } = useSnoozed()
  const today = localDay(now)
  const updateNow = useUpdateNow(client)
  const queryClient = useQueryClient()

  const hideForever = (module: NowModule) => {
    const current = latestSettingsSnapshot(queryClient)?.settings.now ?? nowSettings
    if (current.hidden.includes(module.id)) return
    const failure = () => toast.error(t('now:hideFailed'))
    updateNow.mutate({ hidden: [...current.hidden, module.id] }, { onError: failure })
    toast.info(t('now:hidden', { module: module.title() }), {
      description: t('now:hiddenHint'),
      action: {
        label: t('now:undo'),
        onClick: () => {
          const latest = latestSettingsSnapshot(queryClient)?.settings.now ?? current
          updateNow.mutate({ hidden: latest.hidden.filter((id) => id !== module.id) }, { onError: failure })
        },
      },
    })
  }
  const hideToday = (module: NowModule) => {
    snooze(module.id, module.signature(moduleData))
    // The module's button is gone with it; the toast offers the way back.
    toast.info(t('now:hiddenToday', { module: module.title() }), {
      action: { label: t('now:undo'), onClick: () => restore(module.id) },
    })
  }
  const env: NowRenderEnv = {
    data: moduleData,
    language,
    minute,
    mode,
    sinceTime,
    now,
    weekStartsOn,
    verification,
    contactAccountId: accounts[0]?.id ?? '',
    accountIds,
    client,
    folders,
    mailActions,
    actions: { onSelectMailbox, onOpenUnread, onOpenPriority, onOpenCategory, onOpenContact, onOpenAccount, onOpenEmail },
  }
  // A failed overview is reported once, where its first module would be.
  const overviewFailed = overview.isError && data === undefined
  let overviewReported = false
  let index = 1
  const next = () => index++
  const visibleModules: NowModule[] = []
  const errorAt = new Set<NowModuleId>()
  for (const id of slots ?? ([] as NowModuleId[])) {
    const module = moduleById(id)
    if (suppressed(module, nowSettings, snoozed, moduleData, today)) continue
    if (overviewFailed && module.fromOverview && !overviewReported) {
      overviewReported = true
      errorAt.add(module.id)
    }
    if (module.hasContent(moduleData)) visibleModules.push(module)
  }
  // Activity sits under the greeting at full width, outside the paired rows.
  const activity = visibleModules.find((module) => module.id === ANCHORED_ID)
  const layoutModules = visibleModules.filter((module) => module.id !== ANCHORED_ID)
  const scheduleBesideInbox = todayEvents.length > 0 && layoutModules.some((module) => module.id === 'inbox')
  const spans = moduleSpans(layoutModules, scheduleBesideInbox)
  const blocks: ReactNode[] = []
  let errorRendered = false
  const renderModule = (module: NowModule, className: string | undefined) => {
    if (errorAt.has(module.id)) {
      errorRendered = true
      blocks.push(
        <div key="overview-error" {...motionProps(mode, next(), 'px-3 xl:col-span-12')}>
          <ErrorNotice message={t('now:overviewFailed')} detail={errorDetail(overview.error)} actionLabel={t('now:retry')} onAction={() => void overview.refetch()} actionDisabled={overview.isFetching} />
        </div>,
      )
    }
    blocks.push(
      <ModuleSection
        key={module.id}
        title={module.title()}
        compact={module.compact}
        mode={mode}
        index={next()}
        className={className}
        menu={module.hideable ? { onHideToday: () => hideToday(module), onHideForever: () => hideForever(module) } : undefined}
      >
        {module.render(env)}
      </ModuleSection>,
    )
  }
  const pushSchedule = (className: string) => {
    blocks.push(
      <div key="today-schedule" {...motionProps(mode, next(), className)}>
        <TodaySchedule events={todayEvents} now={now.getTime()} language={language} onOpen={() => onSelectMailbox({ kind: 'calendar' })} />
      </div>,
    )
  }
  if (activity) renderModule(activity, 'xl:col-span-12')
  for (const module of layoutModules) {
    if (scheduleBesideInbox && module.id === 'inbox') {
      renderModule(module, cn(spans.get(module.id), 'h-full'))
      pushSchedule('h-full xl:col-span-4')
      continue
    }
    renderModule(module, spans.get(module.id))
  }
  if (todayEvents.length > 0 && !scheduleBesideInbox) pushSchedule('xl:col-span-12')
  if (overviewReported && !errorRendered) {
    blocks.push(
      <div key="overview-error" {...motionProps(mode, next(), 'px-3 xl:col-span-12')}>
        <ErrorNotice message={t('now:overviewFailed')} detail={errorDetail(overview.error)} actionLabel={t('now:retry')} onAction={() => void overview.refetch()} actionDisabled={overview.isFetching} />
      </div>,
    )
  }

  // The conversation view keeps this much of the overview: the greeting and, when known, the unread count.
  const chatSummary = unread > 0 ? `${greeting} · ${t('ai:chat.summaryUnread', { count: unread })}` : greeting
  const suggestions = nowSuggestions(moduleData)

  return (
    <div data-slot="now-page" className="relative min-h-0 flex-1 overflow-hidden bg-background">
      <NowAmbient context={ambientContext} scene={ambientScene} mode={ambientMode} dimmed={inConversation} />
      <NowChatShell
        client={client}
        chat={chat}
        usable={assistant.usable}
        globalMailScope={profileScoped}
        service={assistant.service}
        summary={chatSummary}
        suggestions={suggestions}
        onConversationChange={setInConversation}
        onOpenEmail={onOpenEmail}
        onOpenDraft={onOpenDraft ?? noop}
        onOpenEmailConversation={onOpenEmailConversation}
        accounts={accounts}
        folders={folders}
        onSelectMailbox={onSelectMailbox}
        focusToken={focusInputToken}
        openConversation={openConversation}
      >
      <div className="relative h-full overflow-y-auto">
        {/* Content starts at the top. The bottom spacer only keeps the last block clear of the input. */}
        <div className="flex min-h-full flex-col px-5 sm:px-10">
          <div aria-hidden className="h-10 shrink-0 sm:h-14" />
          {shown && (
            <div data-slot="now-content" className="grid w-full shrink-0 grid-cols-1 items-stretch gap-x-8 gap-y-8 xl:grid-cols-12">
              <header className="flex flex-col gap-4 px-3 xl:col-span-12 xl:flex-row xl:items-end xl:justify-between">
                <div {...motionProps(mode, 0, 'min-w-0 max-w-3xl flex-1')}>
                  <p className="text-sm text-muted-foreground">{date}</p>
                  <h1 className="mt-1 text-3xl font-semibold tracking-tight text-balance"><GreetingIcon segment={segment} mode={mode} />{greeting}</h1>
                  <SummaryLine client={client} preset={data ? summaryLine(now, context) : null} summary={summary} mode={mode} />
                </div>
                {quietBadge}
              </header>

              {blocks}

              {showAiPrompt && (
                <div
                  data-slot="now-ai-prompt"
                  {...motionProps(mode, next(), 'flex flex-wrap items-center gap-2.5 rounded-2xl bg-muted/45 px-4 py-2.5 text-xs text-muted-foreground xl:col-span-12')}
                >
                  <AiMark className="size-3.5 shrink-0" />
                  <span className="min-w-0 flex-1 leading-relaxed">{t('now:aiPrompt')}</span>
                  <div className="flex shrink-0 items-center gap-1">
                    <Button type="button" variant="ghost" size="sm" onClick={onConnectAi} className="h-7 px-2.5 text-xs font-medium text-foreground">
                      {t('now:aiPromptConnect')}
                    </Button>
                    <IconButton label={t('now:aiPromptDismiss')} size="icon-xs" onClick={dismissAiPrompt} className="text-muted-foreground hover:text-foreground">
                      <HugeiconsIcon icon={Cancel01Icon} strokeWidth={2} className="size-3.5" aria-hidden="true" />
                    </IconButton>
                  </div>
                </div>
              )}

              <LatestDigest
                client={client}
                enabled={settings.data?.settings.assistant.periodDigest.enabled === true}
                onOpen={() => onSelectMailbox({ kind: 'digest' })}
                className="xl:col-span-12"
              />
            </div>
          )}
          {/* Room for the input when it is there, so the last block can scroll clear of it. */}
          <div aria-hidden className={cn('shrink-0', chatOn ? 'min-h-[calc(var(--chat-footer-h,0px)+2rem)]' : 'min-h-16')} />
        </div>
      </div>
      </NowChatShell>
    </div>
  )
}

const noop = () => undefined

/**
 * Refetches the unread list when a sync round changed an inbox: the workbench
 * only marks other lists stale, and this one is on screen.
 */
function useInboxRefresh(folders: Folder[], syncStates: Record<string, AccountSyncState>, refetch: () => unknown) {
  const revision = JSON.stringify(folders.filter((folder) => folder.selectable && folder.role === 'inbox').map((folder) => [
    folder.id,
    syncStates[folder.accountId]?.generation ?? 0,
    syncStates[folder.accountId]?.folders.find((state) => state.folderId === folder.id)?.dataRevision ?? 0,
  ]).sort())
  const seen = useRef(revision)
  useEffect(() => {
    if (seen.current === revision) return
    seen.current = revision
    void refetch()
  }, [revision, refetch])
}

/** Asks the shared controller to recognize the codes and candidates; nothing while the page is gone. */
function useCodeTargets(verification: VerificationCodes, codes: (OverviewCode | CodeCandidate)[]) {
  const key = JSON.stringify(codes.map((code): VerificationTarget => ({ emailId: code.emailId, bodyState: code.bodyState })))
  const targets = useMemo(() => JSON.parse(key) as VerificationTarget[], [key])
  const request = verification.requestVisible
  useEffect(() => { request(targets) }, [request, targets])
  useEffect(() => () => { request([]) }, [request])
}

function summaryLine(now: Date, context: LineContext) {
  const key: NowKey = lineKey(now, context)
  switch (context.kind) {
    case 'newMail': return t(key, { count: context.count })
    case 'holiday': return t(key, { holiday: t(`now:holidays.${context.holiday}`) })
    case 'solarTerm': return t(key, { term: t(`now:solarTerms.${context.term}`) })
    default: return t(key)
  }
}
