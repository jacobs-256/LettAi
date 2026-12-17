import type { ReactElement, ReactNode } from 'react'
import { ContextMenu as ContextMenuPrimitive } from '@base-ui/react/context-menu'
import { HugeiconsIcon } from '@hugeicons/react'
import { ArrowRight01Icon, Delete02Icon, FolderRemoveIcon, MailOpen01Icon } from '@hugeicons/core-free-icons'
import { useTranslation } from 'react-i18next'
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
} from '@/components/ui/context-menu'
import { t } from '@/i18n'
import { anchorContextMenuAt } from '@/lib/context-menu-anchor'

export type MarkAllReadMenuAction = {
  enabled: boolean
  onTrigger: () => void
}

type FolderContextMenuProps = {
  /** Target name for the menu's accessible label. */
  label: string
  /** Opens this folder or view; omitted for non-selectable container nodes. */
  onOpen?: () => void
  /** Marks all unread mail in this scope (including subfolders) as read. */
  markAllRead?: MarkAllReadMenuAction
  /** Extra items shown only for folders inside the local container. */
  localActions?: ReactNode
  /** Extra items for a folder that lives on the mail server. */
  serverActions?: ReactNode
  /** Empties a Junk or Trash folder after the user confirms. */
  onEmpty?: () => void
  /** Deletes a user-created folder on the mail server. */
  onDeleteFolder?: () => void
  children: ReactElement
}

/** Right-click / menu-key actions for a sidebar folder, unified view, or rail inbox button. */
export function FolderContextMenu({
  label,
  onOpen,
  markAllRead,
  localActions,
  serverActions,
  onEmpty,
  onDeleteFolder,
  children,
}: FolderContextMenuProps) {
  useTranslation()
  const hasPrimary = Boolean(onOpen || markAllRead)
  const extras = Boolean(localActions || serverActions)
  const trailing = Boolean(onEmpty || onDeleteFolder)
  if (!hasPrimary && !extras && !trailing) return children

  return (
    <ContextMenuPrimitive.Root>
      <ContextMenuPrimitive.Trigger
        render={children}
        onContextMenu={(event) => { anchorContextMenuAt(event, event.currentTarget) }}
      />
      <ContextMenuContent aria-label={t('mail:folderMenu.label', { label })} className="min-w-44">
        {onOpen && (
          <ContextMenuItem onClick={onOpen}>
            <HugeiconsIcon icon={ArrowRight01Icon} />
            {t('mail:folderMenu.open')}
          </ContextMenuItem>
        )}
        {markAllRead && (
          <ContextMenuItem disabled={!markAllRead.enabled} onClick={markAllRead.onTrigger}>
            <HugeiconsIcon icon={MailOpen01Icon} />
            {t('mail:folderMenu.markAllRead')}
          </ContextMenuItem>
        )}
        {hasPrimary && extras && <ContextMenuSeparator />}
        {serverActions}
        {serverActions && localActions && <ContextMenuSeparator />}
        {localActions}
        {(onEmpty || onDeleteFolder) && (hasPrimary || extras) && <ContextMenuSeparator />}
        {onEmpty && (
          <ContextMenuItem variant="destructive" onClick={onEmpty}>
            <HugeiconsIcon icon={Delete02Icon} />
            {t('mail:emptyFolder')}
          </ContextMenuItem>
        )}
        {onDeleteFolder && (
          <ContextMenuItem variant="destructive" onClick={onDeleteFolder}>
            <HugeiconsIcon icon={FolderRemoveIcon} />
            {t('mail:serverFolderDelete')}
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenuPrimitive.Root>
  )
}
