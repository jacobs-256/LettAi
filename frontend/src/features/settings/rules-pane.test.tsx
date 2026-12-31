import { act, render, screen } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { QueryClientProvider } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'
import { exampleAccount, testClient } from '@/features/accounts/test-fixtures'
import type { Folder } from '@/generated/accounts'
import { createQueryClient, mailKeys } from '@/lib/query-client'
import { RulesPane } from './rules-pane'

describe('mail rules settings', () => {
  it('offers a folder created after the rules page was opened', async () => {
    const client = testClient()
    const account = exampleAccount({ displayName: 'jacobs@xthings.com' })
    client.listAccounts.mockResolvedValue([account])
    const folder = (id: string, name: string, parentId: string | null, role: Folder['role']): Folder => ({
      id, accountId: account.id, parentId, name, role, selectable: true, countsKnown: true,
      unreadCount: 0, totalCount: 0, archivedCount: 0, origin: 'remote', archivedUnreadCount: 0,
    })
    const inbox = folder('inbox', 'INBOX', null, 'inbox')
    const older = folder('f9555', '9555', inbox.id, 'other')
    const created = folder('inner', '内部邮件', inbox.id, 'other')
    client.listFolders.mockResolvedValue([inbox, older])
    const queryClient = createQueryClient()
    render(
      <QueryClientProvider client={queryClient}>
        <RulesPane client={client} />
      </QueryClientProvider>,
    )
    await userEvent.click(await screen.findByRole('button', { name: '新建规则' }))
    await userEvent.click(screen.getByRole('combobox', { name: '选择文件夹' }))
    expect(screen.getByRole('option', { name: '9555' })).toBeInTheDocument()
    expect(screen.queryByRole('option', { name: '内部邮件' })).not.toBeInTheDocument()

    client.listFolders.mockResolvedValue([inbox, older, created])
    await act(async () => { await queryClient.invalidateQueries({ queryKey: mailKeys.tree() }) })
    expect(await screen.findByRole('option', { name: '内部邮件' })).toBeInTheDocument()
  })

  it('opens the editor and saves a rule', async () => {
    const client = testClient()
    render(<RulesPane client={client} />)
    await userEvent.click(await screen.findByRole('button', { name: '新建规则' }))
    const [name, value] = screen.getAllByRole('textbox')
    await userEvent.type(name, '商店通知')
    await userEvent.type(value, 'shopify.com')
    await userEvent.click(screen.getByRole('combobox', { name: '执行' }))
    await userEvent.click(await screen.findByRole('option', { name: '标为已读' }))
    await userEvent.click(screen.getByRole('button', { name: '确定' }))
    expect(client.saveMailRule).toHaveBeenCalledWith(expect.objectContaining({
      name: '商店通知',
      accountIds: [],
      matchMode: 'any',
      conditions: [{ field: 'from', operator: 'contains', value: 'shopify.com' }],
      actions: [{ kind: 'markRead' }],
    }))
  })
})
