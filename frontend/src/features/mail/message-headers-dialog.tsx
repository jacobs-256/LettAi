import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Copy01Icon } from '@hugeicons/core-free-icons'
import { HugeiconsIcon } from '@hugeicons/react'
import { ErrorNotice } from '@/components/error-notice'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { toast } from '@/components/ui/toast'
import { errorText } from '@/i18n/errors'
import { clientFailure, type LettaiClient } from '@/lib/lettai-client'
import { HeaderAnalysis } from './header-analysis'

type HeaderLoad =
  | { key: string; text: string; truncated: boolean }
  | { key: string; failure: string }

/**
 * Shows the original header block of a downloaded message. Failure stays in
 * this dialog: the reader underneath keeps working.
 */
export function MessageHeadersDialog({ client, emailId, accountId, open, onOpenChange }: {
  client: LettaiClient
  emailId: string
  accountId?: string
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const { t } = useTranslation('mail')
  const [attempt, setAttempt] = useState(0)
  const [loaded, setLoaded] = useState<HeaderLoad | null>(null)
  const requestKey = open ? `${emailId}:${attempt}` : null
  const current = requestKey && loaded?.key === requestKey ? loaded : null
  const phase = !requestKey ? 'idle' : current ? ('failure' in current ? 'failed' : 'ready') : 'loading'
  const text = current && 'text' in current ? current.text : ''
  const truncated = current && 'truncated' in current ? current.truncated : false
  const failure = current && 'failure' in current ? current.failure : null

  useEffect(() => {
    if (!requestKey) return
    let cancelled = false
    void client.getMessageHeaders(emailId).then(
      (headers) => {
        if (cancelled) return
        setLoaded({ key: requestKey, text: headers.text, truncated: headers.truncated })
      },
      (error: unknown) => {
        if (cancelled) return
        setLoaded({ key: requestKey, failure: errorText(clientFailure(error)) })
      },
    )
    return () => { cancelled = true }
  }, [requestKey, emailId, client])

  const copy = () => {
    const clipboard = globalThis.navigator?.clipboard
    if (!clipboard?.writeText) {
      toast.error(t('messageHeadersCopyFailed'))
      return
    }
    void clipboard.writeText(text).then(
      () => toast.success(t('messageHeadersCopied')),
      () => toast.error(t('messageHeadersCopyFailed')),
    )
  }

  const headerBlock = (
    <div className="flex flex-col gap-2">
      <div className="relative">
        <pre
          aria-busy={phase === 'loading' || undefined}
          className="max-h-[min(60vh,520px)] min-h-24 overflow-auto rounded-lg bg-muted/50 p-3 pr-24 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap select-text"
        >
          {phase === 'loading' ? t('messageHeadersLoading') : text}
        </pre>
        {phase === 'ready' && text.length > 0 && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="absolute top-2 right-2 z-10 bg-background/90 shadow-sm backdrop-blur-sm"
            onClick={copy}
          >
            <HugeiconsIcon icon={Copy01Icon} />
            {t('copyHeaders')}
          </Button>
        )}
      </div>
      {phase === 'ready' && truncated && (
        <p className="text-xs text-muted-foreground">{t('messageHeadersTruncated')}</p>
      )}
    </div>
  )

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader className="pr-8">
          <DialogTitle>{t('messageHeadersTitle')}</DialogTitle>
          <DialogDescription>{t('messageHeadersHint')}</DialogDescription>
        </DialogHeader>
        {phase === 'failed' ? (
          <ErrorNotice message={failure} actionLabel={t('retry')} onAction={() => setAttempt((value) => value + 1)} />
        ) : phase === 'ready' && text.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('messageHeadersEmpty')}</p>
        ) : phase === 'ready' && text.length > 0 && typeof client.assistantStart === 'function' ? (
          <HeaderAnalysis key={emailId} client={client} emailId={emailId} accountId={accountId} headers={headerBlock} />
        ) : (
          headerBlock
        )}
      </DialogContent>
    </Dialog>
  )
}
