import { DEFAULT_MAIL_SETTINGS } from '@/features/mail/mail-defaults'
import { DEFAULT_ASSISTANT } from './settings-queries'
import { DEFAULT_APPEARANCE } from '@/lib/appearance'
import { render, screen, waitFor, within } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { testClient } from '@/features/accounts/test-fixtures'
import { ReceivingPane } from './receiving-pane'

const hostSupports = vi.hoisted(() => vi.fn((): boolean => true))
vi.mock('@/lib/host', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host')>()),
  supports: hostSupports,
}))

function show(client = testClient(), desktop = true) {
  hostSupports.mockImplementation(() => desktop)
  const view = render(<ReceivingPane client={client} />)
  return { client, ...view }
}

describe('receiving settings', () => {
  it('defaults focusedInbox on and unreadCountsMainListOnly off and persists changes', async () => {
    const { client } = show()
    const focused = await screen.findByRole('switch', { name: '启用聚焦收件箱' })
    const mainOnly = screen.getByRole('switch', { name: '未读计数仅统计主列表' })
    await waitFor(() => expect(focused).not.toBeDisabled())
    expect(focused).toBeChecked()
    expect(mainOnly).not.toBeChecked()

    await userEvent.click(focused)
    await waitFor(() => expect(focused).not.toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({ mail: { ...DEFAULT_MAIL_SETTINGS, focusedInbox: false } })

    await userEvent.click(mainOnly)
    await waitFor(() => expect(mainOnly).toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      mail: { ...DEFAULT_MAIL_SETTINGS, focusedInbox: false, unreadCountsMainListOnly: true },
    })
  })

  it('lets desktop users opt in to background inbox downloads and toggles the offline marker', async () => {
    const client = { ...testClient(), onInboxBodiesCached: () => () => undefined }
    const { unmount } = show(client)
    const bodies = await screen.findByRole('switch', { name: '自动下载邮件内容' })
    const attachments = screen.getByRole('switch', { name: '自动下载附件' })
    expect(bodies).not.toBeChecked()
    expect(attachments).not.toBeChecked()
    expect(attachments).toHaveAttribute('aria-disabled', 'true')
    await userEvent.click(bodies)
    await waitFor(() => expect(bodies).toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      mail: { ...DEFAULT_MAIL_SETTINGS, autoDownloadBodies: true },
    })
    expect(attachments).not.toHaveAttribute('aria-disabled', 'true')
    await userEvent.click(attachments)
    await waitFor(() => expect(attachments).toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      mail: { ...DEFAULT_MAIL_SETTINGS, autoDownloadBodies: true, autoDownloadAttachments: true },
    })
    await userEvent.click(bodies)
    await waitFor(() => expect(bodies).not.toBeChecked())
    expect(screen.queryByRole('alertdialog', { name: '同时关闭自动为新邮件打标签？' })).not.toBeInTheDocument()
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      mail: { ...DEFAULT_MAIL_SETTINGS, autoDownloadBodies: false, autoDownloadAttachments: false },
    })
    expect(screen.queryByRole('switch', { name: '提前下载近期收件箱邮件' })).not.toBeInTheDocument()
    const offlineMarker = screen.getByRole('switch', { name: '显示离线标记' })
    expect(offlineMarker).toBeChecked()

    await userEvent.click(offlineMarker)
    await waitFor(() => expect(offlineMarker).not.toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      appearance: { ...DEFAULT_APPEARANCE, showOfflineMarker: false },
    })

    unmount()
    show(client)
    await waitFor(() => expect(screen.getByRole('switch', { name: '自动下载邮件内容' })).not.toBeChecked())
    expect(screen.getByRole('switch', { name: '自动下载附件' })).not.toBeChecked()
    expect(screen.getByRole('switch', { name: '显示离线标记' })).not.toBeChecked()
  })

  it('asks before turning off content download while automatic tagging is on', async () => {
    const client = { ...testClient(), onInboxBodiesCached: () => () => undefined }
    await client.updateSettings({
      mail: { ...DEFAULT_MAIL_SETTINGS, autoDownloadBodies: true, autoDownloadAttachments: true },
      assistant: { ...DEFAULT_ASSISTANT, autoTag: true },
    })
    client.updateSettings.mockClear()
    show(client)
    const bodies = await screen.findByRole('switch', { name: '自动下载邮件内容' })
    await waitFor(() => expect(bodies).toBeChecked())
    await userEvent.click(bodies)
    const dialog = await screen.findByRole('alertdialog', { name: '同时关闭自动为新邮件打标签？' })
    expect(within(dialog).getByText('自动为新邮件打标签需要先下载邮件内容。关闭自动下载后，这个功能也会关闭。')).toBeInTheDocument()
    expect(client.updateSettings).not.toHaveBeenCalled()
    await userEvent.click(within(dialog).getByRole('button', { name: '取消' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument())
    expect(bodies).toBeChecked()
    expect(client.updateSettings).not.toHaveBeenCalled()

    await userEvent.click(bodies)
    const again = await screen.findByRole('alertdialog', { name: '同时关闭自动为新邮件打标签？' })
    await userEvent.click(within(again).getByRole('button', { name: '关闭' }))
    await waitFor(() => expect(client.updateSettings).toHaveBeenCalledWith({
      mail: expect.objectContaining({ autoDownloadBodies: false, autoDownloadAttachments: false }),
      assistant: expect.objectContaining({ autoTag: false }),
    }))
    await waitFor(() => expect(bodies).not.toBeChecked())
    await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument())
  })

  it('defaults auto-mark-as-read on, mark-read-on-archive-or-delete off, and rolls back failed saves', async () => {
    const { client, unmount } = show()
    const autoRead = await screen.findByRole('switch', { name: '打开邮件时自动标为已读' })
    const markOnMove = screen.getByRole('switch', { name: '归档或删除时自动标为已读' })
    await waitFor(() => expect(autoRead).not.toBeDisabled())
    expect(autoRead).toBeChecked()
    expect(markOnMove).not.toBeChecked()

    await userEvent.click(autoRead)
    await waitFor(() => expect(autoRead).not.toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({ mail: { ...DEFAULT_MAIL_SETTINGS, autoMarkAsRead: false } })

    await userEvent.click(markOnMove)
    await waitFor(() => expect(markOnMove).toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      mail: { ...DEFAULT_MAIL_SETTINGS, autoMarkAsRead: false, markReadOnArchiveOrDelete: true },
    })

    client.updateSettings.mockRejectedValueOnce(new Error('save failed'))
    await userEvent.click(autoRead)
    expect(await screen.findByText('设置保存失败')).toBeInTheDocument()
    expect(autoRead).not.toBeChecked()

    unmount()
    show(client)
    await waitFor(() => expect(screen.getByRole('switch', { name: '打开邮件时自动标为已读' })).not.toBeChecked())
    expect(screen.getByRole('switch', { name: '归档或删除时自动标为已读' })).toBeChecked()
  })

  it('saves conversation order and attachment display mode with live preview', async () => {
    const { client } = show()
    const orderGroup = await screen.findByRole('radiogroup', { name: '对话内的邮件顺序' })
    await waitFor(() => expect(within(orderGroup).getByRole('radio', { name: '最新在下' })).toBeChecked())
    await userEvent.click(within(orderGroup).getByRole('radio', { name: '最新在上' }))
    await waitFor(() => expect(client.updateSettings).toHaveBeenLastCalledWith({
      appearance: { ...DEFAULT_APPEARANCE, threadOrder: 'newestFirst' },
    }))

    const attachGroup = screen.getByRole('radiogroup', { name: '附件显示方式' })
    expect(within(attachGroup).getByRole('radio', { name: '完整列表' })).toBeChecked()
    await userEvent.click(within(attachGroup).getByRole('radio', { name: '紧凑' }))
    await waitFor(() => expect(client.updateSettings).toHaveBeenLastCalledWith({
      appearance: { ...DEFAULT_APPEARANCE, threadOrder: 'newestFirst', attachmentDisplay: 'compact' },
    }))
    expect(screen.getByRole('button', { name: '查看全部' })).toBeInTheDocument()
  })

  it('picks, toggles per-file prompting, and clears the default attachment download folder', async () => {
    const { client } = show()
    const askSwitch = await screen.findByRole('switch', { name: '每次下载前询问保存位置' })
    const chooseButton = screen.getByRole('button', { name: '选择文件夹…' })
    await waitFor(() => expect(chooseButton).not.toBeDisabled())
    expect(screen.getByText('未设置，下载附件时每次询问保存位置。')).toBeInTheDocument()
    expect(askSwitch).toBeChecked()
    expect(askSwitch).toHaveAttribute('aria-disabled', 'true')
    expect(screen.queryByRole('button', { name: '清除' })).not.toBeInTheDocument()

    await userEvent.click(chooseButton)
    expect(client.pickDownloadDirectory).toHaveBeenCalledOnce()
    expect(await screen.findByText('/Users/test/Downloads')).toBeInTheDocument()
    await waitFor(() => expect(askSwitch).not.toBeChecked())
    expect(askSwitch).not.toHaveAttribute('aria-disabled', 'true')

    await userEvent.click(askSwitch)
    await waitFor(() => expect(askSwitch).toBeChecked())
    expect(client.updateSettings).toHaveBeenLastCalledWith({
      general: expect.objectContaining({
        downloadDirectory: '/Users/test/Downloads',
        askDownloadLocation: true,
      }),
    })

    await userEvent.click(screen.getByRole('button', { name: '清除' }))
    expect(client.clearDownloadDirectory).toHaveBeenCalledOnce()
    expect(await screen.findByText('未设置，下载附件时每次询问保存位置。')).toBeInTheDocument()
    await waitFor(() => expect(askSwitch).toHaveAttribute('aria-disabled', 'true'))
    expect(askSwitch).toBeChecked()
  })

  it('hides the desktop download folder controls on a browser host while keeping attachment display', async () => {
    show(testClient(), false)
    await screen.findByRole('radiogroup', { name: '附件显示方式' })
    expect(screen.queryByRole('button', { name: '选择文件夹…' })).not.toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: '每次下载前询问保存位置' })).not.toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: '提前下载近期收件箱邮件' })).not.toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: '自动下载邮件内容' })).not.toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: '自动下载附件' })).not.toBeInTheDocument()
  })

  it('shows a centered load error with retry when settings fail to load', async () => {
    const client = testClient()
    client.getSettings.mockRejectedValueOnce(new Error('disk offline'))
    show(client)
    expect(await screen.findByText('无法读取设置')).toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: '启用聚焦收件箱' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: '重试' }))
    expect(await screen.findByRole('switch', { name: '启用聚焦收件箱' })).toBeChecked()
  })
})
