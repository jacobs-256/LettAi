import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { t } from '@/i18n'
import { errorText } from '@/i18n/errors'
import type { Folder, ServerFolderRemoval } from '@/generated/accounts'
import { LettaiClientError, type LettaiClient } from '@/lib/lettai-client'
import { ErrorNotice } from '@/components/error-notice'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldLabel } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { toast } from '@/components/ui/toast'
import { folderLabel } from './mailbox'

function failureField(error: unknown): string | null {
  return error instanceof LettaiClientError ? error.failure.field : null
}

function destinationsFor(folder: Folder, folders: Folder[]): Folder[] {
  const blocked = new Set<string>([folder.id])
  let grew = true
  while (grew) {
    grew = false
    for (const item of folders) {
      if (item.parentId && blocked.has(item.parentId) && !blocked.has(item.id)) {
        blocked.add(item.id)
        grew = true
      }
    }
  }
  return folders.filter((item) => item.accountId === folder.accountId && item.origin === 'remote' && item.selectable && !blocked.has(item.id))
}

/** Confirms deleting a user-created server folder, and what to do with its mail. */
export function ServerFolderDeleteDialog({ folder, folders, client, onClose, onDeleted }: {
  folder: Folder | null
  folders: Folder[]
  client: LettaiClient
  onClose: () => void
  onDeleted: () => void
}) {
  useTranslation()
  const [forcedMail, setForcedMail] = useState(false)
  const [targetId, setTargetId] = useState<string | null>(null)
  const [busy, setBusy] = useState<'empty' | 'delete' | 'move' | null>(null)
  const [error, setError] = useState<unknown>(null)
  const [seenFolder, setSeenFolder] = useState(folder?.id ?? null)
  if (seenFolder !== (folder?.id ?? null)) {
    setSeenFolder(folder?.id ?? null)
    setForcedMail(false)
    setTargetId(null)
    setBusy(null)
    setError(null)
  }
  if (!folder) return null
  const name = folderLabel(folder)
  const hasChildren = folders.some((item) => item.parentId === folder.id)
  const destinations = destinationsFor(folder, folders)
  const chosenTarget = targetId && destinations.some((item) => item.id === targetId)
    ? targetId
    : (destinations.find((item) => item.role === 'inbox') ?? destinations[0])?.id ?? null
  const hasMail = forcedMail || !folder.countsKnown || folder.totalCount > 0
  const run = async (messages: 'empty' | 'delete' | 'move') => {
    if (busy) return
    setBusy(messages)
    setError(null)
    try {
      const removed: ServerFolderRemoval = await client.deleteServerFolder(
        folder.id,
        messages,
        messages === 'move' ? chosenTarget : null,
      )
      const target = folders.find((item) => item.id === removed.targetFolderId)
      if (removed.movedMessages > 0 && target) {
        toast.success(t('mail:serverFolderDeletedMoved', { count: removed.movedMessages, target: folderLabel(target), name }))
      } else if (removed.deletedMessages > 0) {
        toast.success(t('mail:serverFolderDeletedMessages', { count: removed.deletedMessages, name }))
      } else {
        toast.success(t('mail:serverFolderDeleted', { name }))
      }
      onDeleted()
      onClose()
    } catch (cause) {
      if (failureField(cause) === 'folder.messages') setForcedMail(true)
      else setError(cause)
    } finally {
      setBusy(null)
    }
  }
  return (
    <Dialog open onOpenChange={(next) => { if (!next && !busy) onClose() }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('mail:serverFolderDeleteTitle', { name })}</DialogTitle>
          <DialogDescription>
            {hasChildren
              ? t('mail:serverFolderDeleteChildren')
              : hasMail
                ? (folder.countsKnown && folder.totalCount > 0
                  ? t('mail:serverFolderDeleteHasMail', { count: folder.totalCount })
                  : t('mail:serverFolderDeleteUnknown'))
                : t('mail:serverFolderDeleteEmpty')}
          </DialogDescription>
        </DialogHeader>
        {!hasChildren && hasMail && (
          <div className="flex flex-col gap-3">
            <p className="text-xs text-muted-foreground">{t('mail:serverFolderDeleteMessagesHint')}</p>
            <Field>
              <FieldLabel htmlFor="server-folder-delete-target">{t('mail:serverFolderDeleteTarget')}</FieldLabel>
              <select
                id="server-folder-delete-target"
                className="h-8 w-full rounded-md bg-background px-2 text-xs ring-1 ring-foreground/10 outline-none focus-visible:ring-2 focus-visible:ring-ring"
                value={chosenTarget ?? ''}
                disabled={busy !== null || destinations.length === 0}
                onChange={(event) => setTargetId(event.target.value)}
              >
                {destinations.map((item) => (
                  <option key={item.id} value={item.id}>{folderLabel(item)}</option>
                ))}
              </select>
              <p className="text-xs text-muted-foreground">{t('mail:serverFolderDeleteMoveHint')}</p>
            </Field>
          </div>
        )}
        {error != null && <ErrorNotice message={t('mail:localFolderFailed')} detail={errorText(error)} />}
        <DialogFooter>
          <Button type="button" variant="ghost" onClick={onClose} disabled={busy !== null}>{t('mail:cancel')}</Button>
          {!hasChildren && !hasMail && (
            <Button type="button" variant="destructive" disabled={busy !== null} aria-busy={busy === 'empty' || undefined} onClick={() => { void run('empty') }}>
              {busy === 'empty' && <Spinner aria-hidden role="presentation" />}
              {t('mail:serverFolderDeleteConfirm')}
            </Button>
          )}
          {!hasChildren && hasMail && (
            <>
              <Button type="button" variant="destructive" disabled={busy !== null} aria-busy={busy === 'delete' || undefined} onClick={() => { void run('delete') }}>
                {busy === 'delete' && <Spinner aria-hidden role="presentation" />}
                {t('mail:serverFolderDeleteMessages')}
              </Button>
              <Button type="button" disabled={busy !== null || !chosenTarget} aria-busy={busy === 'move' || undefined} onClick={() => { void run('move') }}>
                {busy === 'move' && <Spinner aria-hidden role="presentation" />}
                {t('mail:serverFolderDeleteMoveConfirm')}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
