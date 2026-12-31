import { render, screen, waitFor } from '@/test/render'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { MailBodyShield } from './mail-body-shield'

function MailFrame() {
  return (
    <div data-mail-body-frame="" className="relative h-40">
      <iframe title="邮件 HTML 正文" />
      <MailBodyShield />
    </div>
  )
}

function shield() {
  return document.querySelector('[data-mail-body-shield]')
}

describe('mail body shield', () => {
  it('stays out of the way until a popup is open', async () => {
    render(<MailFrame />)
    await waitFor(() => expect(shield()).toBeNull())
  })

  it('closes an open popup when the mail body is clicked, and a click elsewhere too', async () => {
    const user = userEvent.setup()
    render(
      <>
        <Popover>
          <PopoverTrigger>发件人</PopoverTrigger>
          <PopoverContent>联系人卡片</PopoverContent>
        </Popover>
        <button type="button">列表</button>
        <MailFrame />
      </>,
    )

    await user.click(screen.getByRole('button', { name: '发件人' }))
    expect(await screen.findByText('联系人卡片')).toBeInTheDocument()
    await waitFor(() => expect(shield()).not.toBeNull())

    await user.click(shield()!)
    await waitFor(() => expect(screen.queryByText('联系人卡片')).not.toBeInTheDocument())
    await waitFor(() => expect(shield()).toBeNull())

    await user.click(screen.getByRole('button', { name: '发件人' }))
    expect(await screen.findByText('联系人卡片')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: '列表' }))
    await waitFor(() => expect(screen.queryByText('联系人卡片')).not.toBeInTheDocument())
  })
})
