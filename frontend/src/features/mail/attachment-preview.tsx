import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { HugeiconsIcon } from '@hugeicons/react'
import { Cancel01Icon, Download04Icon, FullScreenIcon, MinimizeScreenIcon, RefreshIcon, ZoomInIcon, ZoomOutIcon } from '@hugeicons/core-free-icons'
import type { AttachmentSummary } from '@/generated/accounts'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { Button } from '@/components/ui/button'
import { ErrorNotice } from '@/components/error-notice'
import { Spinner } from '@/components/ui/spinner'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import { attachmentPreviewUrl } from '@/lib/host/body'
import type { AttachmentPreviewKind, LettaiClient } from '@/lib/lettai-client'
import { cn } from '@/lib/utils'
import { classifyAttachmentVisual, documentPreviewKind, documentPreviewLimit, isPreviewableImageAttachment } from './attachment-format'
import { formatSize } from './format'
import { MAX_ZOOM, MIN_ZOOM, ZOOM_STEP, clampZoom, previewZoomStyle, usePreviewFullscreen, usePreviewPointerZoom } from './preview-frame'

type PreviewState =
  | { phase: 'loading' }
  | { phase: 'ready'; url: string; kind: AttachmentPreviewKind | 'image' }
  | { phase: 'tooLarge' }
  | { phase: 'unsupported' }
  | { phase: 'failed'; detail?: string }

function appIsDark(): boolean {
  return document.documentElement.classList.contains('dark')
}

/** What the window can show before any network call. The effect only fills in the bytes. */
function idlePreview(attachment: AttachmentSummary, client: LettaiClient): PreviewState {
  if (isPreviewableImageAttachment(attachment) && client.attachmentImagePreview) return { phase: 'loading' }
  const kind = documentPreviewKind(attachment)
  if (!kind) return { phase: 'unsupported' }
  if (!client.prepareAttachmentPreview) return { phase: 'failed' }
  if (attachment.size > documentPreviewLimit(kind)) return { phase: 'tooLarge' }
  return { phase: 'loading' }
}

function AttachmentFileList({
  files,
  selectedId,
  onSelect,
}: {
  files: AttachmentSummary[]
  selectedId: string
  onSelect: (attachment: AttachmentSummary) => void
}) {
  return (
    <nav aria-label={t('mail:attachments')} className="flex w-56 shrink-0 flex-col gap-0.5 overflow-y-auto border-r border-border/60 p-2">
      {files.map((file) => {
        const name = file.filename || t('mail:unnamedAttachment')
        const visual = classifyAttachmentVisual(file)
        const selected = file.id === selectedId
        return (
          <button
            key={file.id}
            type="button"
            aria-current={selected ? 'true' : undefined}
            title={name}
            onClick={() => onSelect(file)}
            className={cn(
              'flex items-center gap-2 rounded-md px-2 py-1.5 text-left focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none',
              selected ? 'bg-accent text-accent-foreground' : 'hover:bg-muted',
            )}
          >
            <HugeiconsIcon icon={visual.icon} className={cn('size-4 shrink-0', visual.iconClass)} />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-xs font-medium">{name}</span>
              <span className="block truncate text-[11px] text-muted-foreground tabular-nums">{formatSize(file.size)}</span>
            </span>
          </button>
        )
      })}
    </nav>
  )
}

/**
 * In-app preview of one message's attachments. The left list switches files
 * without closing the window. Images use a blob URL. HTML, PDF and text load
 * only a body-protocol URL: HTML and text get an empty sandbox, PDF gets
 * scripts so the built-in viewer can run, still without a same origin.
 */
export function AttachmentPreviewDialog({
  open,
  onOpenChange,
  client,
  emailId,
  attachment,
  attachments,
  onSelect,
  onSave,
  loadingPercent = null,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  client: LettaiClient
  emailId: string
  attachment: AttachmentSummary
  /** Every regular attachment on this message. Omitted, the window shows one file. */
  attachments?: AttachmentSummary[]
  onSelect?: (attachment: AttachmentSummary) => void
  onSave?: () => void
  loadingPercent?: number | null
}) {
  useTranslation()
  const files = useMemo(
    () => (attachments && attachments.length > 0 ? attachments : [attachment]),
    [attachments, attachment],
  )
  const showList = files.length > 1 && Boolean(onSelect)
  const filename = attachment.filename || t('mail:unnamedAttachment')
  const { ref: frameRef, expanded, toggle } = usePreviewFullscreen(open)
  const stageRef = useRef<HTMLDivElement>(null)
  const previewKey = open ? `${emailId}\0${attachment.id}` : ''
  const [trackedKey, setTrackedKey] = useState(previewKey)
  const [zoom, setZoom] = useState(1)
  const [state, setState] = useState<PreviewState>(() => (previewKey ? idlePreview(attachment, client) : { phase: 'loading' }))
  if (trackedKey !== previewKey) {
    setTrackedKey(previewKey)
    setZoom(1)
    setState(previewKey ? idlePreview(attachment, client) : { phase: 'loading' })
  }
  const coverGestures = usePreviewPointerZoom(open && state.phase === 'ready', stageRef, zoom, setZoom)

  useEffect(() => {
    if (!open) return undefined
    const previewImage = isPreviewableImageAttachment(attachment) ? client.attachmentImagePreview : undefined
    if (previewImage) {
      let cancelled = false
      let objectUrl: string | null = null
      previewImage(emailId, attachment.id).then(
        (bytes) => {
          if (cancelled) return
          objectUrl = URL.createObjectURL(new Blob([bytes]))
          setState({ phase: 'ready', kind: 'image', url: objectUrl })
        },
        (cause: unknown) => {
          if (!cancelled) setState({ phase: 'failed', detail: errorText(cause) })
        },
      )
      return () => {
        cancelled = true
        if (objectUrl) URL.revokeObjectURL(objectUrl)
      }
    }
    const prepare = client.prepareAttachmentPreview
    const release = client.releaseAttachmentPreview
    const hinted = documentPreviewKind(attachment)
    if (!prepare || !hinted || attachment.size > documentPreviewLimit(hinted)) return undefined
    let cancelled = false
    let token: string | null = null
    prepare(emailId, attachment.id).then(
      (prepared) => {
        if (cancelled) {
          release?.(emailId, prepared.documentToken).catch(() => undefined)
          return
        }
        if (prepared.kind !== 'html' && prepared.kind !== 'pdf' && prepared.kind !== 'text' && prepared.kind !== 'page') {
          setState({ phase: 'failed' })
          return
        }
        token = prepared.documentToken
        const dark = prepared.kind === 'text' && appIsDark()
        setState({
          phase: 'ready',
          kind: prepared.kind,
          url: attachmentPreviewUrl(emailId, attachment.id, prepared.documentToken, { dark }),
        })
      },
      () => {
        if (!cancelled) setState({ phase: 'failed' })
      },
    )
    return () => {
      cancelled = true
      if (token) release?.(emailId, token).catch(() => undefined)
    }
  }, [open, client, emailId, attachment])

  useEffect(() => {
    if (!open) return
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      const selectOffset = event.key === 'ArrowDown' || event.key === 'ArrowRight'
        ? 1
        : event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? -1 : 0
      if (selectOffset !== 0 && onSelect && files.length > 1) {
        event.preventDefault()
        const index = files.findIndex((file) => file.id === attachment.id)
        const next = files[(index + selectOffset + files.length) % files.length]
        if (next) onSelect(next)
        return
      }
      if (event.key === '+' || event.key === '=') {
        event.preventDefault()
        setZoom((value) => clampZoom(value + ZOOM_STEP))
      } else if (event.key === '-') {
        event.preventDefault()
        setZoom((value) => clampZoom(value - ZOOM_STEP))
      } else if (event.key === '0') {
        event.preventDefault()
        setZoom(1)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, onSelect, files, attachment.id])

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        ref={frameRef}
        showCloseButton={false}
        className={cn(
          'flex max-w-none flex-col gap-0 overflow-hidden bg-background/95 p-0 backdrop-blur-md sm:max-w-none',
          expanded ? 'h-dvh w-dvw rounded-none' : showList ? 'h-[min(86vh,780px)] w-[min(94vw,1180px)]' : 'h-[min(86vh,780px)] w-[min(92vw,1040px)]',
        )}
      >
        <DialogTitle className="sr-only">{filename}</DialogTitle>
        <div className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border/60 px-4">
          <span className="min-w-0 truncate text-sm font-medium" title={filename}>{filename}</span>
          <div className="flex shrink-0 items-center gap-1">
            <Button type="button" variant="ghost" size="icon-sm" aria-label={t('mail:zoomOut')} title={t('mail:zoomOut')}
              disabled={state.phase !== 'ready' || zoom <= MIN_ZOOM} onClick={() => setZoom((value) => clampZoom(value - ZOOM_STEP))}>
              <HugeiconsIcon icon={ZoomOutIcon} className="size-4" />
            </Button>
            <button type="button" aria-label={t('mail:resetZoom')} title={t('mail:zoomGesture')} onClick={() => setZoom(1)}
              disabled={state.phase !== 'ready'}
              className="min-w-11 rounded-md px-1.5 py-1 text-center text-xs text-muted-foreground tabular-nums transition-colors hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none disabled:pointer-events-none disabled:opacity-40">
              {Math.round(zoom * 100)}%
            </button>
            <Button type="button" variant="ghost" size="icon-sm" aria-label={t('mail:zoomIn')} title={t('mail:zoomIn')}
              disabled={state.phase !== 'ready' || zoom >= MAX_ZOOM} onClick={() => setZoom((value) => clampZoom(value + ZOOM_STEP))}>
              <HugeiconsIcon icon={ZoomInIcon} className="size-4" />
            </Button>
            {zoom !== 1 && (
              <Button type="button" variant="ghost" size="icon-sm" aria-label={t('mail:resetZoom')} title={t('mail:resetZoom')} onClick={() => setZoom(1)}>
                <HugeiconsIcon icon={RefreshIcon} className="size-3.5" />
              </Button>
            )}
            <Button type="button" variant="ghost" size="icon-sm"
              aria-label={expanded ? t('appMenu:exitFullscreen') : t('appMenu:toggleFullscreen')}
              title={expanded ? t('appMenu:exitFullscreen') : t('appMenu:toggleFullscreen')}
              onClick={() => void toggle()}>
              <HugeiconsIcon icon={expanded ? MinimizeScreenIcon : FullScreenIcon} className="size-4" />
            </Button>
            {onSave && (
              <Button type="button" variant="ghost" size="sm" onClick={onSave} aria-label={t('mail:saveAttachment', { filename })}>
                <HugeiconsIcon icon={Download04Icon} className="size-4" />
                {t('mail:save')}
              </Button>
            )}
            <Button type="button" variant="ghost" size="icon-sm" onClick={() => onOpenChange(false)} aria-label={t('mail:closeAttachmentPreview')}>
              <HugeiconsIcon icon={Cancel01Icon} className="size-4" />
            </Button>
          </div>
        </div>
        <div className="flex min-h-0 flex-1">
          {showList && onSelect && (
            <AttachmentFileList files={files} selectedId={attachment.id} onSelect={onSelect} />
          )}
          <div ref={stageRef} className="relative min-h-0 min-w-0 flex-1 bg-muted/30">
            <div
              aria-hidden
              className="absolute inset-0 z-10"
              style={{ pointerEvents: coverGestures ? 'auto' : 'none' }}
            />
            {state.phase === 'loading' && (
              <div className="flex h-full flex-col items-center justify-center gap-2">
                <Spinner aria-label={state.phase === 'loading' && isPreviewableImageAttachment(attachment) ? t('mail:loadingImage') : t('mail:loadingAttachmentPreview')} />
                {loadingPercent !== null && (
                  <span className="text-xs text-muted-foreground tabular-nums">{loadingPercent}%</span>
                )}
              </div>
            )}
            {state.phase === 'tooLarge' && (
              <div className="flex h-full items-center justify-center p-6">
                <ErrorNotice message={t('mail:attachmentPreviewTooLarge')} />
              </div>
            )}
            {state.phase === 'unsupported' && (
              <div className="flex h-full items-center justify-center p-6">
                <ErrorNotice message={t('mail:attachmentPreviewUnsupported')} />
              </div>
            )}
            {state.phase === 'failed' && (
              <div className="flex h-full items-center justify-center p-6">
                <ErrorNotice
                  message={isPreviewableImageAttachment(attachment) ? t('mail:imageLoadFailed') : t('mail:attachmentPreviewFailed')}
                  detail={state.detail}
                />
              </div>
            )}
            {state.phase === 'ready' && state.kind === 'image' && (
              <div className={cn('h-full w-full', zoom > 1 ? 'overflow-auto' : 'flex items-center justify-center overflow-hidden')}>
                <div className="flex items-center justify-center" style={{ width: `${zoom * 100}%`, height: `${zoom * 100}%` }}>
                  <img
                    src={state.url}
                    alt={filename}
                    onDoubleClick={() => setZoom((value) => (value === 1 ? 2 : 1))}
                    onError={() => setState({ phase: 'failed', detail: t('mail:unsupportedImageFormat') })}
                    className="max-h-full max-w-full object-contain select-none"
                  />
                </div>
              </div>
            )}
            {state.phase === 'ready' && state.kind !== 'image' && (
              <div className={cn('h-full w-full', zoom > 1 ? 'overflow-auto' : 'flex items-center justify-center overflow-hidden')}>
                <div style={{ width: `${zoom * 100}%`, height: `${zoom * 100}%` }}>
                  <iframe
                    title={t('mail:previewAttachment', { filename })}
                    src={state.url}
                    sandbox={state.kind === 'pdf' || state.kind === 'page' ? 'allow-scripts' : ''}
                    referrerPolicy="no-referrer"
                    style={previewZoomStyle(zoom)}
                    className="border-0 bg-white"
                  />
                </div>
              </div>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
