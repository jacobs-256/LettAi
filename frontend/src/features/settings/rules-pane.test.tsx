import { render, screen } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import { testClient } from '@/features/accounts/test-fixtures'
import { RulesPane } from './rules-pane'

describe('mail rules settings', () => {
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
