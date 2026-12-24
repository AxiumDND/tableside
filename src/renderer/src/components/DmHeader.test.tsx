// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import DmHeader from './DmHeader'
import type { CampaignInfo } from '../../../shared/types'

const campaign = {
  name: 'Greystead',
  folder: '/tmp/greystead',
  system: undefined,
  tree: []
} as unknown as CampaignInfo

const noopHandlers = {
  onNewCampaign: () => {},
  onOpenCampaign: () => {},
  onToggleCombat: () => {},
  onToggleMusic: () => {},
  onToggleHelp: () => {}
}

describe('DmHeader', () => {
  it('renders campaign name and session buttons, not Tools', () => {
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        {...noopHandlers}
      />
    )
    expect(screen.getByText('Greystead')).toBeTruthy()
    for (const label of ['Campaign', 'Combat', 'Music', 'Help']) {
      expect(screen.getByRole('button', { name: new RegExp(label, 'i') })).toBeTruthy()
    }
    expect(screen.queryByRole('button', { name: 'Tools' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Hide sidebar' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Show right panel' })).toBeNull()
    expect(screen.getByRole('radio', { name: 'Table mode' }).getAttribute('aria-checked')).toBe('true')
    expect(screen.getByRole('radio', { name: 'VTT mode' }).getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(/second-monitor player view/)).toBeTruthy()
  })

  it('switches night mode from the header control', async () => {
    const user = userEvent.setup()
    const onSetTableMode = vi.fn()
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        tableMode="table"
        onSetTableMode={onSetTableMode}
        {...noopHandlers}
      />
    )
    await user.click(screen.getByRole('radio', { name: 'VTT mode' }))
    expect(onSetTableMode).toHaveBeenCalledWith('vtt')
  })

  it('shows VTT mode as current and that the remote table is not hosted', () => {
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        tableMode="vtt"
        {...noopHandlers}
      />
    )
    expect(screen.getByRole('radio', { name: 'VTT mode' }).getAttribute('aria-checked')).toBe('true')
    expect(screen.getByRole('radio', { name: 'Table mode' }).getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(/VTT mode · remote table not hosted/)).toBeTruthy()
  })

  it('shows a placeholder when no campaign is open', () => {
    render(
      <DmHeader
        campaign={null}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        {...noopHandlers}
      />
    )
    expect(screen.getByText('No campaign open')).toBeTruthy()
  })

  it('shows the combatant count and mixer indicator', () => {
    render(
      <DmHeader
        campaign={campaign}
        rightPanel="combat"
        combatCount={3}
        mixerActive={true}
        {...noopHandlers}
      />
    )
    expect(screen.getByRole('button', { name: /Combat \(3\)/ })).toBeTruthy()
    expect(screen.getByRole('button', { name: /Music ·/ })).toBeTruthy()
  })

  it('fires the matching toggle handler on click', async () => {
    const user = userEvent.setup()
    const onToggleCombat = vi.fn()
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        {...noopHandlers}
        onToggleCombat={onToggleCombat}
      />
    )
    await user.click(screen.getByRole('button', { name: /Combat/ }))
    expect(onToggleCombat).toHaveBeenCalledOnce()
  })

  it('opens a recent from the Campaign menu', async () => {
    const user = userEvent.setup()
    const onOpenRecent = vi.fn()
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        recentCampaigns={[
          { name: 'Greystead', folder: '/tmp/greystead' },
          { name: 'Other', folder: '/tmp/other' }
        ]}
        onOpenRecent={onOpenRecent}
        {...noopHandlers}
      />
    )
    await user.click(screen.getByRole('button', { name: 'Campaign' }))
    await user.click(screen.getByRole('menuitem', { name: /Other/ }))
    expect(onOpenRecent).toHaveBeenCalledWith('/tmp/other')
  })

  it('still shows Campaign when the only recent is the open folder', async () => {
    const user = userEvent.setup()
    render(
      <DmHeader
        campaign={campaign}
        rightPanel={null}
        combatCount={0}
        mixerActive={false}
        recentCampaigns={[{ name: 'Greystead', folder: '/tmp/greystead' }]}
        onOpenRecent={() => {}}
        {...noopHandlers}
      />
    )
    await user.click(screen.getByRole('button', { name: 'Campaign' }))
    expect(screen.getByRole('menuitem', { name: 'Open campaign…' })).toBeTruthy()
    expect(screen.getByRole('menuitem', { name: 'New campaign…' })).toBeTruthy()
    expect(screen.queryByText('Greystead')).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: /Greystead/ })).toBeNull()
  })
})
