import { render, screen, within } from '@/test/render'
import { describe, expect, it, vi } from 'vitest'
import { useProvideSettingsShortcut } from '@/features/app-menu/commands'
import { SHORTCUTS } from './shortcuts'
import { ShortcutHelpDialog } from './shortcut-help'

function WithSettingsShortcut({ available, children }: { available: boolean; children: React.ReactNode }) {
  useProvideSettingsShortcut(available)
  return children
}

function dialog({ singleKeyOff = false, available = true }: { singleKeyOff?: boolean; available?: boolean } = {}) {
  const onOpenSettings = vi.fn()
  const view = render(
    <WithSettingsShortcut available={available}>
      <ShortcutHelpDialog open onOpenChange={() => undefined} onOpenSettings={onOpenSettings} singleKeyOff={singleKeyOff} />
    </WithSettingsShortcut>,
  )
  return { ...view, onOpenSettings, dialog: within(screen.getByRole('dialog', { name: '键盘快捷键' })) }
}

describe('shortcut help dialog', () => {
  it('lists every shortcut by group and dims only the single keys when they are off', () => {
    const view = dialog()
    for (const name of ['浏览', '处理', '回复']) expect(screen.getByRole('heading', { name })).toBeInTheDocument()
    const listed = [...view.baseElement.querySelectorAll('[data-shortcut]')].map((row) => row.getAttribute('data-shortcut'))
    expect(listed).toEqual(SHORTCUTS.map((item) => item.id))
    expect(view.baseElement.querySelector('[data-off]')).toBeNull()
    expect(screen.queryByText('单键快捷键已关闭，带修饰键的快捷键和 Esc 仍可用。')).not.toBeInTheDocument()
    view.unmount()

    const off = dialog({ singleKeyOff: true }).baseElement
    expect(screen.getByText('单键快捷键已关闭，带修饰键的快捷键和 Esc 仍可用。')).toBeInTheDocument()
    const dimmed = [...off.querySelectorAll('[data-off]')].map((row) => row.getAttribute('data-shortcut'))
    expect(dimmed).toEqual(SHORTCUTS.filter((item) => item.singleKey).map((item) => item.id))
    const compose = off.querySelector<HTMLElement>('[data-shortcut="compose"]')!
    expect(compose).not.toHaveAttribute('data-off')
    expect(within(compose).getByText('N')).toBeInTheDocument()
    expect(within(off.querySelector<HTMLElement>('[data-shortcut="archive"]')!).getByText('（已关闭）')).toBeInTheDocument()
  })

  it('leaves Settings out when no app menu handles its shortcut', () => {
    const { baseElement } = dialog({ available: false })
    expect(baseElement.querySelector('[data-shortcut="compose"]')).not.toBeNull()
    expect(baseElement.querySelector('[data-shortcut="settings"]')).toBeNull()
  })
})
