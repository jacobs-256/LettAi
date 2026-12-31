import { mergeMockProfiles } from '@/lib/mock-profiles'
import { DEFAULT_MAIL_SETTINGS } from '@/features/mail/mail-defaults'
import { vi } from 'vitest'
import type { Account, AccountSyncState, FolderSyncState } from '@/generated/accounts'
import type { StartupStatus } from '@/generated/startup'
import { DEFAULT_APPEARANCE } from '@/lib/appearance'
import { LettaiClientError, type LettaiClient } from '@/lib/lettai-client'
import { DEFAULT_BADGE, DEFAULT_NOTIFICATIONS } from '@/features/notifications/defaults'
import { DEFAULT_NOW } from '@/features/now/modules/defaults'
import { DEFAULT_LAYOUT } from '@/features/shell/layout-defaults'
import { mockMcpAgents } from '@/features/mcp/mock-agents'

export function exampleAccount(): Account & { imap: import('@/generated/accounts').ConnectionConfig; smtp: import('@/generated/accounts').ConnectionConfig; authentication: Extract<Account['authentication'], { kind: 'password' }> }
export function exampleAccount(overrides: Partial<Account>): Account & { imap: import('@/generated/accounts').ConnectionConfig; smtp: import('@/generated/accounts').ConnectionConfig }
export function exampleAccount(overrides: Partial<Account> = {}): Account {
  return {
    id: 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', revision: 3,
    displayName: '工作邮箱', color: null, senderName: null, useProviderIcon: true, syncWindow: null, emailAddress: 'work@example.com', providerId: null,
    mailboxSourceId: 'source-a', imap: { host: 'imap.example.com', port: 993, tls: 'implicit', username: 'receive@example.com' },
    smtp: { host: 'smtp.example.com', port: 465, tls: 'implicit', username: 'send@example.com' },
    authentication: { kind: 'password', mode: 'shared', imap: { id: 'auth-a', generation: 1, passwordConfigured: true, trust: 'trusted' }, smtp: { id: 'auth-a', generation: 1, passwordConfigured: true, trust: 'trusted' } },
    route: { kind: 'direct' }, routeRevision: 1, defaultRouteRevision: null, connectionStatus: 'unverified',
    createdAt: '2026-10-16T00:00:00Z', updatedAt: '2026-10-16T00:00:00Z', ...overrides,
  }
}

/** Use the same account identity with an Exchange-only connection. */
export function exampleEwsAccount(base: ReturnType<typeof exampleAccount>): Account {
  const { imap, smtp, ...common } = base
  void smtp
  return {
    ...common, backend: 'ews', ews: { url: 'https://example.invalid/EWS/Exchange.asmx', username: imap.username },
    authentication: { kind: 'ewsNtlm', credential: exampleAccount().authentication.imap },
  }
}

export function exampleFolderSyncState(folderId: string, overrides: Partial<FolderSyncState> = {}): FolderSyncState {
  return { folderId, phase: 'idle', lastSyncedAt: '2026-10-18T08:00:00.000Z', failure: null, failureSince: null, dataRevision: 0, ...overrides }
}

/** A POP3 mailbox: `smtp` present makes it a sender, absent keeps it receive-only. */
export function examplePop3Account(overrides: Partial<Extract<Account, { backend: 'pop3' }>> = {}): Extract<Account, { backend: 'pop3' }> {
  const base: Account = {
    id: 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb', revision: 4,
    displayName: '旧邮箱', color: null, senderName: null, useProviderIcon: false, syncWindow: null,
    emailAddress: 'me@pop3.example.com', providerId: 'pop3', mailboxSourceId: 'source-p',
    backend: 'pop3',
    pop3: {
      host: 'pop3.example.com', port: 995, tls: 'implicit', username: 'me',
      leaveOnServer: 'keepForever', deleteOnServerWhenDeletedLocally: false, supportsUidl: true,
      markHistoryReadOnFirstSync: false,
    },
    authentication: { kind: 'pop3', pop3: { id: 'auth-p', generation: 1, credentialConfigured: true, trust: 'trusted' } },
    route: { kind: 'direct' }, routeRevision: 1, defaultRouteRevision: null,
    connectionStatus: 'unverified', createdAt: '2026-11-01T00:00:00Z', updatedAt: '2026-11-01T00:00:00Z',
  }
  return { ...base, ...overrides } as Extract<Account, { backend: 'pop3' }>
}

export function exampleSyncState(overrides: Partial<AccountSyncState> = {}): AccountSyncState {
  return {
    accountId: exampleAccount().id, mailboxSourceId: 'source-a', generation: 1, sequence: 1, folderRevision: 0,
    phase: 'idle', lastSyncedAt: '2026-10-18T08:00:00.000Z', failure: null, failureSince: null, folders: [], ...overrides,
  }
}

export function testClient(rows: Account[] = [], startup: StartupStatus = { state: 'ready', revision: 1 }) {
  let preferences: import('@/generated/accounts').AppSettings = { profiles: { profiles: [], activeProfileId: null, shortcutSlots: [] }, general: { language: 'zh-CN', autoUpdate: true, updateSource: 'github', closeBehavior: 'ask', releaseUiInBackground: false, showMenuBarIcon: true, hideDockInBackground: false, silentStart: false, singleKeyShortcuts: true, startupView: 'inbox', downloadDirectory: null, askDownloadLocation: true }, network: { route: { kind: 'system' } }, mail: DEFAULT_MAIL_SETTINGS, appearance: DEFAULT_APPEARANCE, security: { remoteImages: 'ask', senderAvatars: false, trustedImageSenders: [], trustedImageDomains: [] }, layout: DEFAULT_LAYOUT, notifications: DEFAULT_NOTIFICATIONS, badge: DEFAULT_BADGE, now: DEFAULT_NOW, compose: { defaultAccountId: '', undoSendSeconds: 0, openMode: 'window', quoteOriginal: true }, mcp: { enabled: false, allowTrash: false }, assistant: { enabled: true, model: null, consented: null, excludedAccounts: [], organize: 'direct' as const, aiDrafts: 'direct' as const, send: 'confirm' as const, instructions: '', saveHistory: true, readHtml: false, summary: { auto: 'off', senders: [], style: 'brief' as const, language: { mode: 'interface' as const }, collapsed: false }, actionItems: { autoExtract: false, promptDismissed: false }, autoTag: false, periodDigest: { enabled: false, cadence: 'daily' as const, time: '08:00' } }, translation: { provider: null, microsoftRegion: '', route: { kind: 'inherit' }, targetLanguage: 'auto', suggest: true, neverSuggest: [], alwaysTranslate: [], includeQuotes: false, comparisonLayout: 'inline', comparisonStyle: 'quote', consentedProvider: null, consentedAi: null } }
  let networkProxyPasswordConfigured = false
  let settingsRevision = 0
  let autostart = { enabled: false, available: true }
  let defaultMailClient = { isDefault: false, available: true, opensSystemSettings: false }
  const settingsSnapshot = () => ({ settings: preferences, effectiveLocale: preferences.general.language === 'en' ? 'en' as const : 'zh-CN' as const, revision: settingsRevision, stored: true, recovered: false })
  let mcpAgents = mockMcpAgents({ command: '/opt/LettAi/lettai-mcp', args: ['--discovery', '/data/mcp-discovery.json'], display: { command: '/opt/LettAi/lettai-mcp', discovery: '~/data/mcp-discovery.json' } })
  return {
    available: true,
    getAutostart: vi.fn<LettaiClient['getAutostart']>().mockImplementation(async () => ({ ...autostart })),
    setAutostart: vi.fn<LettaiClient['setAutostart']>().mockImplementation(async (enabled) => (autostart = { enabled, available: true })),
    getDefaultMailClient: vi.fn<LettaiClient['getDefaultMailClient']>().mockImplementation(async () => ({ ...defaultMailClient })),
    setDefaultMailClient: vi.fn<LettaiClient['setDefaultMailClient']>().mockImplementation(async () => (defaultMailClient = { ...defaultMailClient, isDefault: true })),
    getStartupStatus: vi.fn<LettaiClient['getStartupStatus']>().mockResolvedValue(startup),
    retryStartup: vi.fn<LettaiClient['retryStartup']>().mockResolvedValue(startup),
    listAccounts: vi.fn<LettaiClient['listAccounts']>().mockResolvedValue(rows),
    discoverEwsSettings: vi.fn<LettaiClient['discoverEwsSettings']>().mockResolvedValue({ status: 'notFound', endpoint: null, source: null, targetGrant: null }),
    getAccount: vi.fn<LettaiClient['getAccount']>().mockImplementation(async (id) => rows.find((row) => row.id === id) ?? exampleAccount()),
    createAccount: vi.fn<LettaiClient['createAccount']>().mockImplementation(async ({ config }) => exampleAccount({ useProviderIcon: config.useProviderIcon ?? true, syncWindow: config.syncWindow ?? null })),
    beginOAuthAccount: vi.fn<LettaiClient['beginOAuthAccount']>().mockResolvedValue({ sessionId: 'dddddddd-dddd-4ddd-8ddd-dddddddddddd' }),
    finishOAuthAccount: vi.fn<LettaiClient['finishOAuthAccount']>().mockResolvedValue({ kind: 'verified', emailAddress: 'lin@outlook.com' }),
    confirmOAuthMailbox: vi.fn<LettaiClient['confirmOAuthMailbox']>().mockImplementation(async ({ emailAddress }) => ({ kind: 'verified', emailAddress })),
    createOAuthAccount: vi.fn<LettaiClient['createOAuthAccount']>().mockImplementation(async ({ profile }) => exampleAccount({ useProviderIcon: profile.useProviderIcon, syncWindow: profile.syncWindow ?? null })),
    finishOAuthReauthorization: vi.fn<LettaiClient['finishOAuthReauthorization']>().mockImplementation(async () => exampleAccount()),
    cancelOAuthAccount: vi.fn<LettaiClient['cancelOAuthAccount']>().mockResolvedValue(undefined),
    reauthorizeOAuthAccount: vi.fn<LettaiClient['reauthorizeOAuthAccount']>().mockResolvedValue({ sessionId: 'dddddddd-dddd-4ddd-8ddd-dddddddddddd' }),
    updateConnection: vi.fn<LettaiClient['updateConnection']>().mockImplementation(async ({ accountId, expectedRevision }) => ({ ...(rows.find((row) => row.id === accountId) ?? exampleAccount()), revision: expectedRevision + 1 })),
    updateProfile: vi.fn<LettaiClient['updateProfile']>().mockImplementation(async ({ accountId, profile }) => ({ ...(rows.find((row) => row.id === accountId) ?? exampleAccount()), ...profile, useProviderIcon: profile.useProviderIcon ?? true, syncWindow: profile.syncWindow ?? null })),
    updateAccountRoute: vi.fn<LettaiClient['updateAccountRoute']>().mockImplementation(async ({ accountId, expectedRevision, route }) => {
      const base = rows.find((row) => row.id === accountId) ?? exampleAccount()
      const nextRoute: Account['route'] = route.kind === 'custom'
        ? {
            kind: 'custom',
            proxyKind: route.proxyKind,
            host: route.host,
            port: route.port,
            dns: route.dns,
            imageProxyDns: Boolean(route.imageProxyDns && route.confirmImageProxyDns),
            authentication: route.authentication ? { username: route.authentication.username, passwordConfigured: true, trust: 'trusted' } : null,
          }
        : { kind: route.kind }
      return { ...base, revision: expectedRevision + 1, route: nextRoute, routeRevision: base.routeRevision + 1 }
    }),
    removeAccount: vi.fn<LettaiClient['removeAccount']>().mockImplementation(async ({ accountId }) => ({ accountId, draftIds: [], credentialsPending: false })),
    onAccountRemoved: vi.fn<LettaiClient['onAccountRemoved']>().mockReturnValue(() => undefined),
    verifyAccountConnection: vi.fn<LettaiClient['verifyAccountConnection']>().mockImplementation(async (accountId, revision) => ({
      accountId, revision,
      imap: { status: 'verified', stage: 'complete', code: null },
      smtp: { status: 'verified', stage: 'complete', code: null },
    })),
    verifyDraftConnection: vi.fn<LettaiClient['verifyDraftConnection']>().mockResolvedValue({
      verificationId: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
      imap: { status: 'verified', stage: 'complete', code: null },
      smtp: { status: 'verified', stage: 'complete', code: null },
    }),
    openProviderHelp: vi.fn<LettaiClient['openProviderHelp']>().mockResolvedValue(undefined),
    listFolders: vi.fn<LettaiClient['listFolders']>().mockResolvedValue([]),
    createServerFolder: vi.fn<LettaiClient['createServerFolder']>().mockImplementation(async (accountId, name, parentId = null) => ({ id: 'server-folder', accountId, parentId, name: name.trim(), role: 'other', origin: 'remote', selectable: true, countsKnown: false, unreadCount: 0, totalCount: 0, archivedCount: 0, archivedUnreadCount: 0 })),
    createLocalFolder: vi.fn<LettaiClient['createLocalFolder']>().mockImplementation(async (name, parentId = null) => ({ id: 'local-folder', accountId: 'local', parentId, name: name.trim(), role: 'other', origin: 'local', selectable: true, countsKnown: true, unreadCount: 0, totalCount: 0, archivedCount: 0, archivedUnreadCount: 0 })),
    renameLocalFolder: vi.fn<LettaiClient['renameLocalFolder']>().mockImplementation(async (folderId, name) => ({ id: folderId, accountId: 'local', parentId: null, name, role: 'other', origin: 'local', selectable: true, countsKnown: true, unreadCount: 0, totalCount: 0, archivedCount: 0, archivedUnreadCount: 0 })),
    deleteLocalFolder: vi.fn<LettaiClient['deleteLocalFolder']>().mockImplementation(async (folderId) => ({ folderId, movedMessages: 0, trashFolderId: 'local-trash' })),
    deleteServerFolder: vi.fn<LettaiClient['deleteServerFolder']>().mockImplementation(async (folderId, _messages, targetFolderId = null) => ({ folderId, deletedMessages: 0, movedMessages: 0, targetFolderId })),
    saveEmailsToLocal: vi.fn<LettaiClient['saveEmailsToLocal']>().mockImplementation(async (emailIds) => ({ copiedIds: emailIds.map(() => 'local-copy'), deletion: null })),
    importLocalMessages: vi.fn<LettaiClient['importLocalMessages']>().mockResolvedValue(null),
    undoLocalImport: vi.fn<LettaiClient['undoLocalImport']>().mockResolvedValue(0),
    exportLocalMessage: vi.fn<LettaiClient['exportLocalMessage']>().mockResolvedValue('cancelled'),
    exportLocalFolder: vi.fn<LettaiClient['exportLocalFolder']>().mockResolvedValue('cancelled'),
    listSyncStates: vi.fn<LettaiClient['listSyncStates']>().mockResolvedValue(rows.map((account) => exampleSyncState({ accountId: account.id, mailboxSourceId: account.mailboxSourceId }))),
    setFlag: vi.fn<LettaiClient['setFlag']>().mockResolvedValue('queued'),
    onFlagWriteBack: vi.fn<LettaiClient['onFlagWriteBack']>().mockReturnValue(() => undefined),
    deleteEmails: vi.fn<LettaiClient['deleteEmails']>().mockResolvedValue({ batchId: 'batch-1', undoUntil: '2099-01-01T00:00:00.000Z', permanent: false, skippedIds: [] }),
    emptyFolder: vi.fn<LettaiClient['emptyFolder']>().mockResolvedValue({ count: 2, batchId: 'batch-1', undoUntil: '2099-01-01T00:00:00.000Z', permanent: false }),
    undoDelete: vi.fn<LettaiClient['undoDelete']>().mockResolvedValue(undefined),
    moveEmails: vi.fn<LettaiClient['moveEmails']>().mockResolvedValue({ batchId: 'move-1', undoUntil: '2099-01-01T00:00:00.000Z', undoable: true, serverCopiesGone: 0, skippedIds: [] }),
    undoMove: vi.fn<LettaiClient['undoMove']>().mockResolvedValue(undefined),
    getVerificationCode: vi.fn<LettaiClient['getVerificationCode']>().mockImplementation(async (emailId) => ({ emailId, state: 'notFound', code: null, recognitionId: null })),
    copyVerificationCode: vi.fn<LettaiClient['copyVerificationCode']>().mockImplementation(async (emailId) => ({ emailId, accountId: rows[0]?.id ?? 'account', cleanup: 'disabled', deletion: null })),
    undoVerificationCodeDelete: vi.fn<LettaiClient['undoVerificationCodeDelete']>().mockResolvedValue(undefined),
    onVerificationCodeCopied: vi.fn<LettaiClient['onVerificationCodeCopied']>().mockReturnValue(() => undefined),
    onVerificationCodeChanged: vi.fn<LettaiClient['onVerificationCodeChanged']>().mockReturnValue(() => undefined),
    archiveEmails: vi.fn<LettaiClient['archiveEmails']>().mockResolvedValue({ processedCount: 1, changedCount: 1, undoToken: 'archive-1', skippedIds: [] }),
    archiveInboxCategory: vi.fn<LettaiClient['archiveInboxCategory']>().mockResolvedValue({ processedCount: 0, changedCount: 0, undoToken: null, skippedIds: [] }),
    unarchiveEmails: vi.fn<LettaiClient['unarchiveEmails']>().mockResolvedValue({ processedCount: 1, changedCount: 1, undoToken: 'unarchive-1', skippedIds: [] }),
    setFlags: vi.fn<LettaiClient['setFlags']>().mockImplementation(async (emailIds) => ({ results: emailIds.map((emailId) => ({ emailId, outcome: 'queued' as const, code: null })) })),
    markScopeRead: vi.fn<LettaiClient['markScopeRead']>().mockResolvedValue({ changedCount: 0 }),
    selectEmails: vi.fn<LettaiClient['selectEmails']>().mockResolvedValue({ items: [], truncated: false }),
    listSenderRules: vi.fn<LettaiClient['listSenderRules']>().mockResolvedValue({ rules: [], ownAddresses: [] }),
    setSenderRule: vi.fn<LettaiClient['setSenderRule']>().mockResolvedValue({ isPriority: false, isBlocked: false }),
    listContactAggregations: vi.fn<LettaiClient['listContactAggregations']>().mockResolvedValue([]),
    setContactAggregation: vi.fn<LettaiClient['setContactAggregation']>().mockResolvedValue([]),
    renameContactAggregation: vi.fn<LettaiClient['renameContactAggregation']>().mockImplementation(async (address, customName, senderName) => ({
      address: address.trim().toLowerCase(),
      name: senderName?.trim() || null,
      senderName: senderName?.trim() || undefined,
      customName: customName?.trim() || undefined,
      displayName: customName?.trim() || senderName?.trim() || address.trim().toLowerCase(),
      multiSenderAddress: false,
      messageCount: 0,
      latestReceivedAt: null,
      createdAt: '2026-10-18T00:00:00.000Z',
    })),
    inspectContactAggregation: vi.fn<LettaiClient['inspectContactAggregation']>().mockImplementation(async (address) => ({
      address: address.trim().toLowerCase(),
      distinctSenderNames: [],
      distinctSenderCount: 0,
      isSharedAddress: false,
      existingSubRuleCount: 0,
      hasAddressRule: false,
    })),
    suggestContacts: vi.fn<LettaiClient['suggestContacts']>().mockResolvedValue([]),
    undoArchive: vi.fn<LettaiClient['undoArchive']>().mockResolvedValue(undefined),
    snoozeEmails: vi.fn<LettaiClient['snoozeEmails']>().mockResolvedValue({ processedCount: 1, changedCount: 1, undoToken: 'snooze-1', skippedIds: [] }),
    unsnoozeEmails: vi.fn<LettaiClient['unsnoozeEmails']>().mockResolvedValue({ processedCount: 1, changedCount: 1, undoToken: 'unsnooze-1', skippedIds: [] }),
    undoSnooze: vi.fn<LettaiClient['undoSnooze']>().mockResolvedValue(undefined),
    acknowledgeSnooze: vi.fn<LettaiClient['acknowledgeSnooze']>().mockResolvedValue(undefined),
    onSnoozeDue: vi.fn<LettaiClient['onSnoozeDue']>().mockReturnValue(() => undefined),
    onScheduleDue: vi.fn<LettaiClient['onScheduleDue']>().mockReturnValue(() => undefined),
    onMailStateChanged: vi.fn<LettaiClient['onMailStateChanged']>().mockReturnValue(() => undefined),
    onDeletions: vi.fn<LettaiClient['onDeletions']>().mockReturnValue(() => undefined),
    onMoves: vi.fn<LettaiClient['onMoves']>().mockReturnValue(() => undefined),
    refreshSync: vi.fn<LettaiClient['refreshSync']>().mockResolvedValue(undefined),
    listBackfillTasks: vi.fn<LettaiClient['listBackfillTasks']>().mockResolvedValue([]),
    loadOlderFolder: vi.fn<LettaiClient['loadOlderFolder']>().mockResolvedValue([]),
    controlBackfill: vi.fn<LettaiClient['controlBackfill']>().mockResolvedValue([]),
    onBackfill: vi.fn<LettaiClient['onBackfill']>().mockReturnValue(() => undefined),
    getAvatar: vi.fn<LettaiClient['getAvatar']>().mockResolvedValue(null),
    saveAttachmentArchive: vi.fn<LettaiClient['saveAttachmentArchive']>().mockResolvedValue({
      status: 'saved',
      revealToken: 'reveal-archive-1',
      usedDefaultDirectory: false,
      fallbackFromMissingDirectory: false,
    }),
    saveAttachment: vi.fn<LettaiClient['saveAttachment']>().mockResolvedValue({
      status: 'saved',
      revealToken: 'reveal-file-1',
      usedDefaultDirectory: false,
      fallbackFromMissingDirectory: false,
    }),
    attachmentImagePreview: vi.fn<NonNullable<LettaiClient['attachmentImagePreview']>>().mockResolvedValue(
      new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]).buffer,
    ),
    bodyImagePreview: vi.fn<NonNullable<LettaiClient['bodyImagePreview']>>().mockResolvedValue(
      new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]).buffer,
    ),
    revealSavedAttachment: vi.fn<LettaiClient['revealSavedAttachment']>().mockResolvedValue(undefined),
    prepareAttachmentPreview: vi.fn<NonNullable<LettaiClient['prepareAttachmentPreview']>>().mockResolvedValue({
      documentToken: 'preview-token',
      kind: 'html',
    }),
    releaseAttachmentPreview: vi.fn<NonNullable<LettaiClient['releaseAttachmentPreview']>>().mockResolvedValue(undefined),
    clearImageCache: vi.fn<LettaiClient['clearImageCache']>().mockResolvedValue(undefined),
    translationStatus: vi.fn<LettaiClient['translationStatus']>().mockImplementation(async (emailId) => ({ emailId, targetLanguage: 'en', detectedLanguage: null, detectionReliable: false, suggested: false, autoTranslate: false, translation: null })),
    translateEmail: vi.fn<LettaiClient['translateEmail']>().mockRejectedValue(new Error('not configured')),
    cancelTranslation: vi.fn<LettaiClient['cancelTranslation']>().mockResolvedValue(undefined),
    clearTranslation: vi.fn<LettaiClient['clearTranslation']>().mockResolvedValue(undefined),
    clearTranslations: vi.fn<LettaiClient['clearTranslations']>().mockResolvedValue(undefined),
    translationCacheStats: vi.fn<LettaiClient['translationCacheStats']>().mockResolvedValue({ count: 0, bytes: 0 }),
    translationKeys: vi.fn<LettaiClient['translationKeys']>().mockResolvedValue([]),
    setTranslationKey: vi.fn<LettaiClient['setTranslationKey']>().mockResolvedValue([]),
    removeTranslationKey: vi.fn<LettaiClient['removeTranslationKey']>().mockResolvedValue([]),
    translationProxyPassword: vi.fn<LettaiClient['translationProxyPassword']>().mockResolvedValue({ configured: false }),
    setTranslationProxyPassword: vi.fn<LettaiClient['setTranslationProxyPassword']>().mockResolvedValue({ configured: true }),
    removeTranslationProxyPassword: vi.fn<LettaiClient['removeTranslationProxyPassword']>().mockResolvedValue({ configured: false }),
    testTranslation: vi.fn<LettaiClient['testTranslation']>().mockRejectedValue(new Error('not configured')),
    aiState: vi.fn<LettaiClient['aiState']>().mockResolvedValue({ connections: [], defaultModel: null, translationModel: null, route: { kind: 'direct' }, proxyPasswordSet: false }),
    aiSaveConnection: vi.fn<LettaiClient['aiSaveConnection']>().mockRejectedValue(new Error('not configured')),
    aiRemoveConnection: vi.fn<LettaiClient['aiRemoveConnection']>().mockRejectedValue(new Error('not configured')),
    aiSaveModel: vi.fn<LettaiClient['aiSaveModel']>().mockRejectedValue(new Error('not configured')),
    aiRemoveModel: vi.fn<LettaiClient['aiRemoveModel']>().mockRejectedValue(new Error('not configured')),
    aiSetDefaultModel: vi.fn<LettaiClient['aiSetDefaultModel']>().mockRejectedValue(new Error('not configured')),
    aiSetTranslationModel: vi.fn<LettaiClient['aiSetTranslationModel']>().mockRejectedValue(new Error('not configured')),
    aiSetRoute: vi.fn<LettaiClient['aiSetRoute']>().mockRejectedValue(new Error('not configured')),
    aiSetProxyPassword: vi.fn<LettaiClient['aiSetProxyPassword']>().mockRejectedValue(new Error('not configured')),
    aiRemoveProxyPassword: vi.fn<LettaiClient['aiRemoveProxyPassword']>().mockRejectedValue(new Error('not configured')),
    aiCatalog: vi.fn<LettaiClient['aiCatalog']>().mockResolvedValue({ providers: [], updatedAt: null, stale: false, refreshError: null }),
    aiListModels: vi.fn<LettaiClient['aiListModels']>().mockResolvedValue([]),
    aiTest: vi.fn<LettaiClient['aiTest']>().mockRejectedValue(new Error('not configured')),
    aiProviderIcon: vi.fn<LettaiClient['aiProviderIcon']>().mockResolvedValue(null),
    onSyncState: vi.fn<LettaiClient['onSyncState']>().mockReturnValue(() => undefined),
    onResync: vi.fn<LettaiClient['onResync']>().mockReturnValue(() => undefined),
    listEmails: vi.fn<LettaiClient['listEmails']>().mockResolvedValue({ items: [], nextCursor: null, coverage: { headersComplete: true, bodiesComplete: true, indexedBodies: 0, syncedAfter: null, syncedBefore: null, windowCapped: false, historyReachedEnd: false } }),
    listMailTags: vi.fn<LettaiClient['listMailTags']>().mockResolvedValue([]),
    listMailRules: vi.fn<LettaiClient['listMailRules']>().mockResolvedValue([]),
    saveMailRule: vi.fn<LettaiClient['saveMailRule']>().mockImplementation(async (request) => ({
      id: request.id ?? 'rule-1',
      name: request.name,
      enabled: request.enabled,
      matchMode: request.matchMode,
      accountIds: request.accountIds,
      conditions: request.conditions,
      actions: request.actions,
      stopProcessing: request.stopProcessing,
      sortOrder: 0,
    })),
    deleteMailRule: vi.fn<LettaiClient['deleteMailRule']>().mockResolvedValue(undefined),
    setMailRuleEnabled: vi.fn<LettaiClient['setMailRuleEnabled']>().mockImplementation(async (id, enabled) => ({
       id, name: '规则', enabled, matchMode: 'any', accountIds: [], conditions: [], actions: [{ kind: 'markRead' }], stopProcessing: true, sortOrder: 0,
    })),
    reorderMailRules: vi.fn<LettaiClient['reorderMailRules']>().mockResolvedValue([]),
    applyMailRule: vi.fn<LettaiClient['applyMailRule']>().mockResolvedValue({ ruleId: 'rule-1', considered: 0, matched: 0 }),
    createMailTag: vi.fn<LettaiClient['createMailTag']>().mockImplementation(async (request) => ({
      id: 'tag-1',
      name: request.name,
      color: request.color,
      showInSidebar: true,
      sortOrder: 0,
      unreadCount: 0,
      totalCount: 0,
      createdAt: '2026-01-01T00:00:00Z',
      updatedAt: '2026-01-01T00:00:00Z',
    })),
    updateMailTag: vi.fn<LettaiClient['updateMailTag']>().mockImplementation(async (request) => ({
      id: request.id,
      name: request.name ?? 'Tag',
      color: request.color ?? '#2563eb',
      showInSidebar: request.showInSidebar ?? true,
      sortOrder: 0,
      unreadCount: 0,
      totalCount: 0,
      createdAt: '2026-01-01T00:00:00Z',
      updatedAt: '2026-01-01T00:00:00Z',
    })),
    deleteMailTag: vi.fn<LettaiClient['deleteMailTag']>().mockResolvedValue(undefined),
    reorderMailTags: vi.fn<LettaiClient['reorderMailTags']>().mockResolvedValue([]),
    setEmailTags: vi.fn<LettaiClient['setEmailTags']>().mockImplementation(async (request) => ({
      changedCount: request.emailIds.length,
      processedCount: request.emailIds.length,
      skippedIds: [],
    })),
    getMailOverview: vi.fn<LettaiClient['getMailOverview']>().mockResolvedValue({ newMail: { total: 0, accounts: [], latest: [], senders: [] }, starredUnread: 0, unreadSenders: [], verificationCodes: [], codeCandidates: [], recentAttachments: [], tagWeek: [], generatedAt: new Date(0).toISOString() }),
    mailStorageUsage: vi.fn<LettaiClient['mailStorageUsage']>().mockResolvedValue({ totalBytes: 0, accounts: [] }),
    schedulesWindow: vi.fn<LettaiClient['schedulesWindow']>().mockResolvedValue({ sources: [], events: [], syncMinutes: 30 }),
    schedulesSaveEvent: vi.fn<LettaiClient['schedulesSaveEvent']>().mockRejectedValue(new Error('unavailable')),
    schedulesDeleteEvent: vi.fn<LettaiClient['schedulesDeleteEvent']>().mockResolvedValue(undefined),
    schedulesSubscribe: vi.fn<LettaiClient['schedulesSubscribe']>().mockRejectedValue(new Error('unavailable')),
    schedulesRefresh: vi.fn<LettaiClient['schedulesRefresh']>().mockRejectedValue(new Error('unavailable')),
    schedulesDeleteSource: vi.fn<LettaiClient['schedulesDeleteSource']>().mockResolvedValue(undefined),
    schedulesSetVisible: vi.fn<LettaiClient['schedulesSetVisible']>().mockResolvedValue(undefined),
    schedulesSetSync: vi.fn<LettaiClient['schedulesSetSync']>().mockResolvedValue(undefined),
    schedulesImportMacos: vi.fn<LettaiClient['schedulesImportMacos']>().mockResolvedValue('unsupported'),
    getEmail: vi.fn<LettaiClient['getEmail']>().mockRejectedValue(new Error('not found')),
    getMessageHeaders: vi.fn<LettaiClient['getMessageHeaders']>().mockResolvedValue({ text: '', truncated: false }),
    getConversation: vi.fn<LettaiClient['getConversation']>().mockRejectedValue(new Error('not found')),
    fetchBody: vi.fn<LettaiClient['fetchBody']>().mockRejectedValue(new Error('unavailable')),
    requestPreviews: vi.fn<LettaiClient['requestPreviews']>().mockResolvedValue(undefined),
    onEmailPreviews: vi.fn<LettaiClient['onEmailPreviews']>().mockReturnValue(() => undefined),
    prepareBody: vi.fn<LettaiClient['prepareBody']>().mockResolvedValue({ documentToken: 'test-document' }),
    releaseBody: vi.fn<LettaiClient['releaseBody']>().mockResolvedValue(undefined),
    bodyDelivered: vi.fn<LettaiClient['bodyDelivered']>().mockResolvedValue(true),
    imageStatus: vi.fn<LettaiClient['imageStatus']>().mockResolvedValue([]),
    retryImages: vi.fn<LettaiClient['retryImages']>().mockResolvedValue({ documentToken: 'retry-document' }),
    bodyLinks: vi.fn<LettaiClient['bodyLinks']>().mockImplementation(async (_id, documentToken) => ({ documentToken, links: [] })),
    requestLink: vi.fn<LettaiClient['requestLink']>().mockResolvedValue(undefined),
    openLink: vi.fn<LettaiClient['openLink']>().mockResolvedValue({ mailto: null }),
    copyLink: vi.fn<NonNullable<LettaiClient['copyLink']>>().mockResolvedValue({ kind: 'web' }),
    openContextLink: vi.fn<NonNullable<LettaiClient['openContextLink']>>().mockResolvedValue({ mailto: null }),
    linkKind: vi.fn<NonNullable<LettaiClient['linkKind']>>().mockResolvedValue({ kind: 'web' }),
    onLinkRequest: vi.fn<LettaiClient['onLinkRequest']>().mockReturnValue(() => undefined),
    getCalendarItems: vi.fn<LettaiClient['getCalendarItems']>().mockResolvedValue([]),
    listDocumentActions: vi.fn<LettaiClient['listDocumentActions']>().mockImplementation(async (_id, documentToken) => ({ documentToken, items: [] })),
    onActionItemRequest: vi.fn<LettaiClient['onActionItemRequest']>().mockReturnValue(() => undefined),
    setActionItemStatus: vi.fn<LettaiClient['setActionItemStatus']>().mockResolvedValue(undefined),
    openActionItemCalendar: vi.fn<LettaiClient['openActionItemCalendar']>().mockResolvedValue('saved'),
    saveActionItemIcs: vi.fn<LettaiClient['saveActionItemIcs']>().mockResolvedValue('saved'),
    copyActionItemText: vi.fn<LettaiClient['copyActionItemText']>().mockResolvedValue(undefined),
    getActionItemCapabilities: vi.fn<LettaiClient['getActionItemCapabilities']>().mockResolvedValue({ calendarWrite: false, remindersWrite: false }),
    addActionItemNative: vi.fn<LettaiClient['addActionItemNative']>().mockResolvedValue('unsupported'),
    openCalendarPrivacySettings: vi.fn<LettaiClient['openCalendarPrivacySettings']>().mockResolvedValue(undefined),
    getSettings: vi.fn<LettaiClient['getSettings']>().mockImplementation(async () => settingsSnapshot()),
    listSystemFonts: vi.fn<LettaiClient['listSystemFonts']>().mockResolvedValue([
      { family: 'Georgia', label: 'Georgia' },
      { family: 'Menlo', label: 'Menlo' },
      { family: 'Noto Serif SC', label: 'Noto Serif SC' },
      { family: 'PingFang SC', label: '苹方-简' },
    ]),
    updateSettings: vi.fn<LettaiClient['updateSettings']>().mockImplementation(async (patch) => {
      preferences = {
        ...preferences,
        ...patch,
        general: patch.general ? { ...patch.general, downloadDirectory: preferences.general.downloadDirectory } : preferences.general,
        layout: { ...preferences.layout, ...patch.layout },
        profiles: mergeMockProfiles(preferences.profiles, patch.profiles),
      }
      settingsRevision += 1
      return settingsSnapshot()
    }),
    networkProxyPassword: vi.fn<LettaiClient['networkProxyPassword']>().mockImplementation(async () => ({ configured: networkProxyPasswordConfigured })),
    setNetworkProxyPassword: vi.fn<LettaiClient['setNetworkProxyPassword']>().mockImplementation(async () => {
      networkProxyPasswordConfigured = true
      return { configured: true }
    }),
    removeNetworkProxyPassword: vi.fn<LettaiClient['removeNetworkProxyPassword']>().mockImplementation(async () => {
      networkProxyPasswordConfigured = false
      return { configured: false }
    }),
    testNetworkRoute: vi.fn<LettaiClient['testNetworkRoute']>().mockImplementation(async (request) => ({
      ok: true,
      targetHost: 'github.com',
      targetPort: 443,
      checkedSystemProxy: request.kind === 'system',
      detectedSystemProxy: null,
      steps: request.kind === 'system'
        ? [{ step: 'targetConnect', status: 'passed', durationMs: 36, failure: null, httpStatus: null }]
        : [
            { step: 'proxyConnect', status: 'passed', durationMs: 3, failure: null, httpStatus: null },
            { step: 'targetConnect', status: 'passed', durationMs: 95, failure: null, httpStatus: null },
          ],
    })),
    pickDownloadDirectory: vi.fn<LettaiClient['pickDownloadDirectory']>().mockImplementation(async () => {
      const hadDirectory = Boolean(preferences.general.downloadDirectory)
      preferences = {
        ...preferences,
        general: {
          ...preferences.general,
          downloadDirectory: '/Users/test/Downloads',
          askDownloadLocation: hadDirectory ? preferences.general.askDownloadLocation : false,
        },
      }
      settingsRevision += 1
      return settingsSnapshot()
    }),
    clearDownloadDirectory: vi.fn<LettaiClient['clearDownloadDirectory']>().mockImplementation(async () => {
      preferences = {
        ...preferences,
        general: {
          ...preferences.general,
          downloadDirectory: null,
          askDownloadLocation: true,
        },
      }
      settingsRevision += 1
      return settingsSnapshot()
    }),
    onSettingsChanged: vi.fn<LettaiClient['onSettingsChanged']>().mockImplementation(async () => () => undefined),
    testNotification: vi.fn<LettaiClient['testNotification']>().mockResolvedValue(undefined),
    startCalendarAlarm: vi.fn<LettaiClient['startCalendarAlarm']>().mockResolvedValue(undefined),
    stopCalendarAlarm: vi.fn<LettaiClient['stopCalendarAlarm']>().mockResolvedValue(undefined),
    previewSound: vi.fn<LettaiClient['previewSound']>().mockResolvedValue(undefined),
    onNotificationOpen: vi.fn<LettaiClient['onNotificationOpen']>().mockReturnValue(() => undefined),
    createDraft: vi.fn<LettaiClient['createDraft']>().mockRejectedValue(new Error('unused')),
    createDraftFrom: vi.fn<LettaiClient['createDraftFrom']>().mockRejectedValue(new Error('unused')),
    listDrafts: vi.fn<LettaiClient['listDrafts']>().mockResolvedValue([]),
    getDraft: vi.fn<LettaiClient['getDraft']>().mockRejectedValue(new Error('unused')),
    prepareDraftBody: vi.fn<LettaiClient['prepareDraftBody']>().mockResolvedValue({ documentToken: 'test-draft-document' }),
    updateDraft: vi.fn<LettaiClient['updateDraft']>().mockRejectedValue(new Error('unused')),
    deleteDraft: vi.fn<LettaiClient['deleteDraft']>().mockResolvedValue(undefined),
    addAttachments: vi.fn<LettaiClient['addAttachments']>().mockResolvedValue(null),
    addDroppedAttachments: vi.fn<LettaiClient['addDroppedAttachments']>().mockResolvedValue(null),
    addInlineImages: vi.fn<LettaiClient['addInlineImages']>().mockResolvedValue(null),
    addInlineImageBytes: vi.fn<LettaiClient['addInlineImageBytes']>().mockRejectedValue(new Error('unused')),
    inlineImagePreview: vi.fn<LettaiClient['inlineImagePreview']>().mockRejectedValue(new Error('unused')),
    listIdentities: vi.fn<LettaiClient['listIdentities']>().mockResolvedValue([]),
    saveIdentity: vi.fn<LettaiClient['saveIdentity']>().mockResolvedValue([]),
    saveIdentitySmtp: vi.fn<LettaiClient['saveIdentitySmtp']>().mockResolvedValue([]),
    removeIdentitySmtp: vi.fn<LettaiClient['removeIdentitySmtp']>().mockResolvedValue([]),
    verifyIdentitySmtp: vi.fn<LettaiClient['verifyIdentitySmtp']>().mockResolvedValue({ status: 'verified', stage: 'complete', code: null }),
    saveIdentityPrimary: vi.fn<LettaiClient['saveIdentityPrimary']>().mockResolvedValue([]),
    listIdentitySuggestions: vi.fn<LettaiClient['listIdentitySuggestions']>().mockResolvedValue([]),
    dismissIdentitySuggestion: vi.fn<LettaiClient['dismissIdentitySuggestion']>().mockResolvedValue([]),
    deleteIdentity: vi.fn<LettaiClient['deleteIdentity']>().mockResolvedValue([]),
    setDefaultIdentity: vi.fn<LettaiClient['setDefaultIdentity']>().mockResolvedValue([]),
    onIdentitiesChanged: vi.fn<LettaiClient['onIdentitiesChanged']>().mockReturnValue(() => undefined),
    openPgpState: vi.fn<LettaiClient['openPgpState']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    previewOpenPgpImport: vi.fn<LettaiClient['previewOpenPgpImport']>().mockResolvedValue({ candidates: [], skipped: 0 }),
    importOpenPgpKeys: vi.fn<LettaiClient['importOpenPgpKeys']>().mockResolvedValue({ outcomes: [], state: { keys: [], ownAddresses: [], senderKeys: [] } }),
    deleteOpenPgpKey: vi.fn<LettaiClient['deleteOpenPgpKey']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    exportOpenPgpPublicKey: vi.fn<LettaiClient['exportOpenPgpPublicKey']>().mockResolvedValue(''),
    decryptOpenPgpMessage: vi.fn<LettaiClient['decryptOpenPgpMessage']>().mockResolvedValue({ status: 'notEncrypted' }),
    prepareOpenPgpBody: vi.fn<LettaiClient['prepareOpenPgpBody']>().mockResolvedValue({ documentToken: 'openpgp-token' }),
    generateOpenPgpKey: vi.fn<LettaiClient['generateOpenPgpKey']>().mockResolvedValue({ fingerprint: '', state: { keys: [], ownAddresses: [], senderKeys: [] } }),
    setOpenPgpExpiry: vi.fn<LettaiClient['setOpenPgpExpiry']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    revokeOpenPgpKey: vi.fn<LettaiClient['revokeOpenPgpKey']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    setOpenPgpSenderDefaults: vi.fn<LettaiClient['setOpenPgpSenderDefaults']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    lookupOpenPgpKey: vi.fn<LettaiClient['lookupOpenPgpKey']>().mockResolvedValue({ status: 'notFound' }),
    saveOpenPgpSecretKeyBackup: vi.fn<LettaiClient['saveOpenPgpSecretKeyBackup']>().mockResolvedValue({ status: 'downloaded' }),
    openPgpComposeStatus: vi.fn<LettaiClient['openPgpComposeStatus']>().mockResolvedValue({ senderKey: null, encryptByDefault: false, signByDefault: false, recipients: [] }),
    saveOpenPgpAttachment: vi.fn<LettaiClient['saveOpenPgpAttachment']>().mockResolvedValue({
      status: 'saved',
      revealToken: 'reveal-decrypted-1',
      usedDefaultDirectory: false,
      fallbackFromMissingDirectory: false,
    }),
    setOpenPgpSenderKey: vi.fn<LettaiClient['setOpenPgpSenderKey']>().mockResolvedValue({ keys: [], ownAddresses: [], senderKeys: [] }),
    listSignatures: vi.fn<LettaiClient['listSignatures']>().mockResolvedValue({ signatures: [], accountDefaults: [] }),
    saveSignature: vi.fn<LettaiClient['saveSignature']>().mockResolvedValue({ signatures: [], accountDefaults: [] }),
    deleteSignature: vi.fn<LettaiClient['deleteSignature']>().mockResolvedValue({ signatures: [], accountDefaults: [] }),
    setDefaultSignature: vi.fn<LettaiClient['setDefaultSignature']>().mockResolvedValue({ signatures: [], accountDefaults: [] }),
    setAccountDefaultSignature: vi.fn<LettaiClient['setAccountDefaultSignature']>().mockResolvedValue({ signatures: [], accountDefaults: [] }),
    addSignatureImages: vi.fn<LettaiClient['addSignatureImages']>().mockResolvedValue(null),
    addSignatureImageBytes: vi.fn<LettaiClient['addSignatureImageBytes']>().mockRejectedValue(new Error('unused')),
    signatureImagePreview: vi.fn<LettaiClient['signatureImagePreview']>().mockRejectedValue(new Error('unused')),
    onSignaturesChanged: vi.fn<LettaiClient['onSignaturesChanged']>().mockReturnValue(() => undefined),
    applyDraftSignature: vi.fn<LettaiClient['applyDraftSignature']>().mockRejectedValue(new Error('unused')),
    listTemplates: vi.fn<LettaiClient['listTemplates']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    saveTemplate: vi.fn<LettaiClient['saveTemplate']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    saveTemplateFromDraft: vi.fn<LettaiClient['saveTemplateFromDraft']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    deleteTemplate: vi.fn<LettaiClient['deleteTemplate']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    setDefaultTemplate: vi.fn<LettaiClient['setDefaultTemplate']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    setAccountDefaultTemplate: vi.fn<LettaiClient['setAccountDefaultTemplate']>().mockResolvedValue({ templates: [], defaults: [], accountDefaults: [] }),
    templateImagePreview: vi.fn<LettaiClient['templateImagePreview']>().mockRejectedValue(new Error('unused')),
    addTemplateAttachments: vi.fn<LettaiClient['addTemplateAttachments']>().mockResolvedValue(null),
    onTemplatesChanged: vi.fn<LettaiClient['onTemplatesChanged']>().mockReturnValue(() => undefined),
    applyDraftTemplate: vi.fn<LettaiClient['applyDraftTemplate']>().mockRejectedValue(new Error('unused')),
    removeAttachment: vi.fn<LettaiClient['removeAttachment']>().mockRejectedValue(new Error('unused')),
    attachmentPolicy: vi.fn<LettaiClient['attachmentPolicy']>().mockResolvedValue({ maxTotalBytes: 20 * 1024 * 1024, maxCount: 20, serverLimitMb: null }),
    onFilesDropped: vi.fn<LettaiClient['onFilesDropped']>().mockReturnValue(() => undefined),
    queueSend: vi.fn<LettaiClient['queueSend']>().mockRejectedValue(new Error('unused')),
    listOutbox: vi.fn<LettaiClient['listOutbox']>().mockResolvedValue([]),
    getOutbox: vi.fn<LettaiClient['getOutbox']>().mockRejectedValue(new Error('unused')),
    cancelOutbox: vi.fn<LettaiClient['cancelOutbox']>().mockRejectedValue(new Error('unused')),
    deleteFailedOutbox: vi.fn<LettaiClient['deleteFailedOutbox']>().mockRejectedValue(new Error('unused')),
    deleteOutbox: vi.fn<LettaiClient['deleteOutbox']>().mockRejectedValue(new Error('unused')),
    sendOutboxNow: vi.fn<LettaiClient['sendOutboxNow']>().mockRejectedValue(new Error('unused')),
    retryOutboxNow: vi.fn<LettaiClient['retryOutboxNow']>().mockRejectedValue(new Error('unused')),
    retrySentCopy: vi.fn<LettaiClient['retrySentCopy']>().mockRejectedValue(new Error('unused')),
    removeLocalCopy: vi.fn<LettaiClient['removeLocalCopy']>().mockRejectedValue(new Error('unused')),
    resolveUnknown: vi.fn<LettaiClient['resolveUnknown']>().mockRejectedValue(new Error('unused')),
    openComposer: vi.fn<LettaiClient['openComposer']>().mockResolvedValue(undefined),
    focusComposer: vi.fn<LettaiClient['focusComposer']>().mockResolvedValue(false),
    setInlineComposer: vi.fn<LettaiClient['setInlineComposer']>().mockResolvedValue(undefined),
    closeComposer: vi.fn<LettaiClient['closeComposer']>().mockResolvedValue(undefined),
    cancelComposerClose: vi.fn<LettaiClient['cancelComposerClose']>().mockResolvedValue(undefined),
    onOutbox: vi.fn<LettaiClient['onOutbox']>().mockReturnValue(() => undefined),
    onSentCopiesChanged: vi.fn<LettaiClient['onSentCopiesChanged']>().mockReturnValue(() => undefined),
    onDrafts: vi.fn<LettaiClient['onDrafts']>().mockReturnValue(() => undefined),
    onAppClosing: vi.fn<LettaiClient['onAppClosing']>().mockReturnValue(() => undefined),
    onAppCloseCancelled: vi.fn<LettaiClient['onAppCloseCancelled']>().mockReturnValue(() => undefined),
    onComposerCloseRequested: vi.fn<LettaiClient['onComposerCloseRequested']>().mockReturnValue(() => undefined),
    getUpdateState: vi.fn<LettaiClient['getUpdateState']>().mockResolvedValue({ canInstall: true, phase: 'idle' }),
    acknowledgeUpdateInstalled: vi.fn<LettaiClient['acknowledgeUpdateInstalled']>().mockResolvedValue(undefined),
    checkForUpdates: vi.fn<LettaiClient['checkForUpdates']>().mockResolvedValue({ canInstall: true, phase: 'idle' }),
    downloadUpdate: vi.fn<LettaiClient['downloadUpdate']>().mockResolvedValue({ canInstall: true, phase: 'idle' }),
    cancelUpdate: vi.fn<LettaiClient['cancelUpdate']>().mockResolvedValue({ canInstall: true, phase: 'available', version: '0.2.0', current: '0.1.0', notes: null, date: null }),
    restartToUpdate: vi.fn<LettaiClient['restartToUpdate']>().mockResolvedValue({ canInstall: true, phase: 'ready', version: '0.2.0', current: '0.1.0', notes: null, date: null }),
    openExternalLink: vi.fn<LettaiClient['openExternalLink']>().mockResolvedValue(undefined),
    getMcpStatus: vi.fn<LettaiClient['getMcpStatus']>().mockResolvedValue({ state: 'off' }),
    setMcpEnabled: vi.fn<LettaiClient['setMcpEnabled']>().mockImplementation(async (enabled) => {
      preferences = {
        ...preferences,
        mcp: { ...preferences.mcp, enabled, ...(enabled ? {} : { allowTrash: false }) },
      }
      settingsRevision += 1
      return enabled ? { state: 'running', clients: [] } : { state: 'off' }
    }),
    setMcpAllowTrash: vi.fn<LettaiClient['setMcpAllowTrash']>().mockImplementation(async (allowTrash) => {
      if (allowTrash && !preferences.mcp.enabled) {
        throw new LettaiClientError({ code: 'conflict', message: '', field: null })
      }
      preferences = { ...preferences, mcp: { ...preferences.mcp, allowTrash } }
      settingsRevision += 1
      return preferences.mcp.enabled ? { state: 'running', clients: [] } : { state: 'off' }
    }),
    getMcpClientConfig: vi.fn<LettaiClient['getMcpClientConfig']>().mockResolvedValue({ command: '/opt/LettAi/lettai-mcp', args: ['--discovery', '/data/mcp-discovery.json'], display: { command: '/opt/LettAi/lettai-mcp', discovery: '~/data/mcp-discovery.json' } }),
    getMcpAgents: vi.fn<LettaiClient['getMcpAgents']>().mockImplementation(async () => structuredClone(mcpAgents)),
    setupMcpAgent: vi.fn<LettaiClient['setupMcpAgent']>().mockImplementation(async (id, replace = false) => {
      const agent = mcpAgents.find((item) => item.id === id)!
      if (!agent.available) return { state: 'unavailable', agent: structuredClone(agent) }
      if (agent.method === 'deeplink') return { state: 'handoff', agent: structuredClone(agent) }
      if (agent.configuration === 'conflict' && !replace) return { state: 'conflict', agent: structuredClone(agent) }
      const state = agent.configuration === 'configured' ? 'unchanged' : 'configured'
      mcpAgents = mcpAgents.map((item) => item.id === id ? { ...item, configuration: 'configured' } : item)
      return { state, agent: structuredClone(mcpAgents.find((item) => item.id === id)!) }
    }),
    removeMcpAgent: vi.fn<LettaiClient['removeMcpAgent']>().mockImplementation(async (id) => {
      mcpAgents = mcpAgents.map((item) => item.id === id ? { ...item, configuration: 'missing' } : item)
      return { state: 'removed', agent: structuredClone(mcpAgents.find((item) => item.id === id)!) }
    }),
    diagnoseMcp: vi.fn<LettaiClient['diagnoseMcp']>().mockResolvedValue({ ok: true, code: 'ready', toolCount: 25 }),
    reportUiFailure: vi.fn<LettaiClient['reportUiFailure']>().mockResolvedValue(undefined),
    onMcpStatus: vi.fn<LettaiClient['onMcpStatus']>().mockReturnValue(() => undefined),
    assistantStart: vi.fn<LettaiClient['assistantStart']>(),
    assistantCancel: vi.fn<LettaiClient['assistantCancel']>().mockResolvedValue(undefined),
    assistantSnapshot: vi.fn<LettaiClient['assistantSnapshot']>(),
    assistantRespond: vi.fn<LettaiClient['assistantRespond']>().mockResolvedValue(undefined),
    assistantGrantConsent: vi.fn<LettaiClient['assistantGrantConsent']>().mockResolvedValue({ connectionId: '00000000-0000-4000-8000-0000000000a1', baseUrl: 'https://api.example.test/v1' }),
    assistantRevokeConsent: vi.fn<LettaiClient['assistantRevokeConsent']>().mockResolvedValue(undefined),
    onAssistantEvent: vi.fn<LettaiClient['onAssistantEvent']>().mockReturnValue(() => undefined),
    assistantListConversations: vi.fn<LettaiClient['assistantListConversations']>().mockResolvedValue({ items: [], nextCursor: null }),
    assistantGetConversation: vi.fn<LettaiClient['assistantGetConversation']>().mockRejectedValue(new Error('no conversation')),
    assistantDeleteConversation: vi.fn<LettaiClient['assistantDeleteConversation']>().mockResolvedValue(undefined),
    assistantClearConversations: vi.fn<LettaiClient['assistantClearConversations']>().mockResolvedValue(undefined),
    assistantEmailSummary: vi.fn<LettaiClient['assistantEmailSummary']>().mockResolvedValue(null),
    assistantHeaderAnalysis: vi.fn<LettaiClient['assistantHeaderAnalysis']>().mockResolvedValue(null),
    assistantEmailActionItems: vi.fn<LettaiClient['assistantEmailActionItems']>().mockResolvedValue(null),
    assistantClearEmailSummaries: vi.fn<LettaiClient['assistantClearEmailSummaries']>().mockResolvedValue(0),
    periodDigestsList: vi.fn<LettaiClient['periodDigestsList']>().mockResolvedValue({ items: [] }),
    composeAssistState: vi.fn<LettaiClient['composeAssistState']>().mockResolvedValue({ usable: false, consented: false, service: '' }),
    composeAssistGrantConsent: vi.fn<LettaiClient['composeAssistGrantConsent']>().mockResolvedValue({ connectionId: 'c1', baseUrl: 'https://api.example.test/v1' }),
    composeAssistStart: vi.fn<LettaiClient['composeAssistStart']>().mockRejectedValue(new Error('no compose run')),
    composeAssistCancel: vi.fn<LettaiClient['composeAssistCancel']>().mockResolvedValue(undefined),
    composeAssistSnapshot: vi.fn<LettaiClient['composeAssistSnapshot']>().mockRejectedValue(new Error('no compose run')),
    onAssistantConversationsChanged: vi.fn<LettaiClient['onAssistantConversationsChanged']>().mockReturnValue(() => undefined),
    onUpdateState: vi.fn<LettaiClient['onUpdateState']>().mockReturnValue(() => undefined),
    e2eeSyncStatus: vi.fn<LettaiClient['e2eeSyncStatus']>().mockResolvedValue({
      phase: 'unconfigured',
      autoSync: true,
      categories: { accounts: true, secrets: false, composeAssets: true, organize: true, preferences: true, calendars: true, networkRoutes: false },
      backend: null,
      route: { kind: 'inherit' },
      routePasswordConfigured: false,
      deviceId: null,
      vaultId: null,
      remoteAppVersion: null,
      remoteUpdatedByDevice: null,
      pendingChanges: 0,
      lastSyncAt: null,
      lastError: null,
      accountsNeedingOauth: [],
      accountsNeedingSecurityConfirmation: [],
      skippedAttachmentsCount: 0,
    }),
    e2eeSyncSaveConfig: vi.fn<LettaiClient['e2eeSyncSaveConfig']>(),
    e2eeSyncTestConnection: vi.fn<LettaiClient['e2eeSyncTestConnection']>(),
    e2eeSyncSetupOrUnlock: vi.fn<LettaiClient['e2eeSyncSetupOrUnlock']>(),
    e2eeSyncRunNow: vi.fn<LettaiClient['e2eeSyncRunNow']>(),
    e2eeSyncRestoreFromRemote: vi.fn<LettaiClient['e2eeSyncRestoreFromRemote']>(),
    e2eeSyncLock: vi.fn<LettaiClient['e2eeSyncLock']>(),
    e2eeSyncDisconnect: vi.fn<LettaiClient['e2eeSyncDisconnect']>(),
    e2eeSyncChangePassphrase: vi.fn<LettaiClient['e2eeSyncChangePassphrase']>(),
    e2eeSyncRecoveryKey: vi.fn<LettaiClient['e2eeSyncRecoveryKey']>(),
    e2eeSyncResetPassphrase: vi.fn<LettaiClient['e2eeSyncResetPassphrase']>(),
    e2eeSyncClearRemoteSecrets: vi.fn<LettaiClient['e2eeSyncClearRemoteSecrets']>(),
    onE2eeSync: vi.fn<LettaiClient['onE2eeSync']>().mockReturnValue(() => undefined),
    e2eeBackupExport: vi.fn<LettaiClient['e2eeBackupExport']>().mockResolvedValue('saved'),
    e2eeBackupPick: vi.fn<LettaiClient['e2eeBackupPick']>().mockResolvedValue(null),
    e2eeBackupPreview: vi.fn<LettaiClient['e2eeBackupPreview']>(),
    e2eeBackupImport: vi.fn<LettaiClient['e2eeBackupImport']>(),
    saveSyncRecoveryKey: vi.fn<LettaiClient['saveSyncRecoveryKey']>().mockResolvedValue('saved'),
  }
}
