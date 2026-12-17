import { toast } from '@/components/ui/toast'
import { t } from '@/i18n'
import type { LettaiClient } from '@/lib/lettai-client'
import { LocalFolderDialog } from './local-folder-dialog'

export type ServerFolderTarget = {
  accountId: string
  parentId: string | null
  parentName?: string
}

/** Names a folder that is created on the account's mail server. */
export function ServerFolderDialog({ target, client, onClose, onCreated }: {
  target: ServerFolderTarget | null
  client: LettaiClient
  onClose: () => void
  onCreated: () => void
}) {
  if (!target) return null
  const child = target.parentId != null
  return (
    <LocalFolderDialog
      open
      title={child
        ? t('mail:serverFolderCreateChildTitle', { parent: target.parentName ?? '' })
        : t('mail:serverFolderCreateTitle')}
      description={t('mail:serverFolderCreateHint')}
      submitLabel={t('mail:serverFolderSubmit')}
      onClose={onClose}
      onSubmit={async (name) => {
        await client.createServerFolder(target.accountId, name, target.parentId)
        toast.success(t('mail:serverFolderCreated', { name: name.trim() }))
        onCreated()
      }}
    />
  )
}
