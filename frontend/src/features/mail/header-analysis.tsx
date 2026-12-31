import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import type { ErrorCode } from '@/generated/accounts'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { AiConsentDialog } from '@/features/ai/ai-consent-dialog'
import { AiMark } from '@/features/ai/ai-mark'
import { Markdown } from '@/features/ai/markdown-view'
import { useAssistantRun } from '@/features/ai/use-assistant-run'
import { useAssistantUsable } from '@/features/ai/use-assistant-usable'
import { errorText } from '@/i18n/errors'
import { LettaiClientError, type LettaiClient } from '@/lib/lettai-client'
import { cn } from '@/lib/utils'
import { useSettings } from '@/features/settings/settings-queries'

const failureCode = (error: unknown): ErrorCode => {
  const code = error instanceof LettaiClientError ? error.failure.code : null
  return code && code !== 'hostUnavailable' && code !== 'transport' ? code : 'internal'
}

const PANE = 'max-h-[min(60vh,520px)] min-h-24 overflow-auto rounded-lg bg-muted/50'

/**
 * Switches between the raw header block and an AI explanation of it. Each pane
 * scrolls on its own, so a long explanation does not stretch the dialog.
 * Without a usable assistant, only the raw headers are shown.
 */
export function HeaderAnalysis({ client, emailId, accountId, headers }: {
  client: LettaiClient
  emailId: string
  accountId?: string
  headers: ReactNode
}) {
  const { t } = useTranslation('mail')
  const { usable, service } = useAssistantUsable(client, 'summary')
  const settings = useSettings(client)
  const excluded = Boolean(accountId && settings.data?.settings.assistant.excludedAccounts.includes(accountId))
  const run = useAssistantRun(client)
  const [tab, setTab] = useState('headers')
  const [asked, setAsked] = useState(false)
  const [saved, setSaved] = useState<string | null>(null)
  const [startError, setStartError] = useState<ErrorCode | null>(null)
  const [consenting, setConsenting] = useState(false)
  const picked = useRef(false)
  const again = useRef(false)

  useEffect(() => {
    if (!usable || excluded || typeof client.assistantHeaderAnalysis !== 'function') return
    let alive = true
    client.assistantHeaderAnalysis(emailId).then(
      (found) => {
        if (!alive || !found?.text.trim()) return
        setSaved(found.text)
        if (!picked.current) setTab('explanation')
      },
      () => undefined,
    )
    return () => { alive = false }
  }, [client, emailId, excluded, usable])

  if (!usable || excluded) return headers

  const begin = (fresh = false) => {
    again.current = fresh
    picked.current = true
    setTab('explanation')
    setAsked(true)
    setStartError(null)
    void run.start({ type: 'headerAnalysis', emailId, fresh }).catch((error: unknown) => setStartError(failureCode(error)))
  }

  const state = asked ? run.state : 'idle'
  const error = startError ?? (state === 'failed' ? run.error : null)
  const phase = error
    ? 'error'
    : state === 'starting' || state === 'running'
      ? 'working'
      : state === 'awaitingConsent'
        ? 'consent'
        : (asked ? run.text.trim() : saved?.trim())
          ? 'done'
          : 'idle'
  const text = asked ? run.text : (saved ?? '')
  const openLink = (url: string) => { void client.openExternalLink(url).catch(() => undefined) }

  return (
    <Tabs value={tab} onValueChange={(value) => { picked.current = true; setTab(value) }}>
      <TabsList aria-label={t('messageHeadersViewLabel')}>
        <TabsTrigger value="headers">{t('messageHeadersTitle')}</TabsTrigger>
        <TabsTrigger value="explanation">{t('explainHeaders')}</TabsTrigger>
      </TabsList>
      <TabsContent value="headers">{headers}</TabsContent>
      <TabsContent value="explanation" className={cn(PANE, 'flex flex-col gap-2 p-3 text-sm')} aria-busy={phase === 'working' || undefined}>
          {phase === 'idle' && (
            <div className="flex flex-1 flex-col items-start justify-center gap-3">
              <p className="text-xs text-muted-foreground">{t('explainHeadersHint', { service })}</p>
              <Button type="button" variant="outline" size="sm" onClick={() => begin(false)}>
                <AiMark />
                {t('explainHeaders')}
              </Button>
            </div>
          )}
          {phase !== 'idle' && (
            <div className="flex items-center gap-1.5 text-xs">
              <AiMark />
              <span className="font-medium">{t('explainHeadersTitle')}</span>
              <span className="flex-1" />
              {phase === 'working' && (
                <Button type="button" variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={run.cancel}>
                  {t('explainHeadersStop')}
                </Button>
              )}
              {phase === 'done' && (
                <Button type="button" variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={() => begin(true)}>
                  {t('explainHeadersAgain')}
                </Button>
              )}
            </div>
          )}
          {phase === 'consent' && (
            <div className="flex flex-wrap items-center gap-2">
              <span className="min-w-0 flex-1">{t('explainHeadersConsent', { service })}</span>
              <Button type="button" size="sm" variant="outline" className="h-6 text-xs" onClick={() => setConsenting(true)}>
                {t('summaryAllow')}
              </Button>
            </div>
          )}
          {phase === 'error' && (
            <div className="flex flex-wrap items-center gap-2">
              <span className="min-w-0 flex-1 select-text">{t('explainHeadersFailed')}{error ? ` · ${errorText({ code: error })}` : ''}</span>
              <Button type="button" size="sm" variant="outline" className="h-6 text-xs" onClick={() => begin(again.current)}>{t('explainHeadersRetry')}</Button>
            </div>
          )}
          {phase === 'working' && !run.text.trim() && <span className="text-muted-foreground">{t('explainHeadersWorking')}</span>}
          {(phase === 'working' || phase === 'done') && text.trim() && (
            <Markdown text={text} streaming={phase === 'working'} onOpenLink={openLink} className="text-sm" />
          )}
          {phase === 'done' && asked && run.finishedReason === 'length' && (
            <p className="text-xs text-muted-foreground">{t('explainHeadersCut')}</p>
          )}
      </TabsContent>
      <AiConsentDialog
        client={client}
        service={service}
        open={consenting}
        onOpenChange={setConsenting}
        onGranted={() => begin(again.current)}
      />
    </Tabs>
  )
}
