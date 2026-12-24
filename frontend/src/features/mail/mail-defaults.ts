import type { MailSettings } from '@/generated/accounts'

export const DEFAULT_MAIL_SETTINGS: MailSettings = {
  autoDownloadBodies: false,
  autoDownloadAttachments: false,
  autoCopyVerificationCodes: false,
  trashVerificationMailAfterCopy: false,
  syncWindow: 'days30',
  localRetention: 'all',
  junkAutoCleanup: 'week1',
  trashAutoCleanup: 'week1',
  detectActionItems: true,
  swipeLeft: 'archive',
  swipeRight: 'read',
  autoMarkAsRead: true,
  markReadOnArchiveOrDelete: false,
  focusedInbox: true,
  unreadCountsMainListOnly: false,
}
