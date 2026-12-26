// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import VttSharePanel from './VttSharePanel'
import { emptyVttHostState, type VttHostState } from '../../../shared/vtt'

const sharing: VttHostState = {
  ...emptyVttHostState(),
  listening: true,
  sharing: true,
  hostStatus: 'Sharing',
  hostDetail: 'Players open the one table link in a laptop browser and sign in with a Tableside password.',
  tableLink: 'https://127.0.0.1:17443/t/abc123',
  mapTokens: [{ id: 'nessa', label: 'Nessa Pike', kind: 'pc' }],
  seats: [
    {
      id: 'seat-1',
      username: 'mira',
      characterName: 'Sister Vale',
      status: 'signed-in',
      tokenLabel: 'Unassigned',
      assignedTokenId: null,
      lastSeenAt: null
    }
  ]
}

describe('VttSharePanel', () => {
  it('lets the DM share a local table without claiming internet setup passed', async () => {
    const user = userEvent.setup()
    const onShare = vi.fn()
    render(<VttSharePanel onShare={onShare} />)
    expect(screen.getByRole('region', { name: 'Remote table' })).toBeTruthy()
    expect(screen.getByText('Host status')).toBeTruthy()
    expect(screen.getByText('Off')).toBeTruthy()
    expect(screen.getByText('None')).toBeTruthy()
    expect(screen.getByText(/not verified/)).toBeTruthy()
    expect(screen.queryByText(/discord/i)).toBeNull()
    expect(screen.queryByText(/email/i)).toBeNull()
    await user.click(screen.getByRole('button', { name: 'Share table' }))
    expect(onShare).toHaveBeenCalledOnce()
  })

  it('shows seats and DM controls after share', async () => {
    const user = userEvent.setup()
    const onKick = vi.fn()
    const onRemove = vi.fn()
    const onResetPassword = vi.fn()
    const onAssignToken = vi.fn()
    render(
      <VttSharePanel
        state={sharing}
        onKick={onKick}
        onRemove={onRemove}
        onResetPassword={onResetPassword}
        onAssignToken={onAssignToken}
      />
    )
    expect(screen.getByText('https://127.0.0.1:17443/t/abc123')).toBeTruthy()
    expect(screen.getByText('Sister Vale')).toBeTruthy()
    expect(screen.getByText('mira')).toBeTruthy()
    expect(screen.getByText('Signed in')).toBeTruthy()
    expect(screen.getByLabelText('Assign token for Sister Vale')).toBeTruthy()
    await user.selectOptions(screen.getByLabelText('Assign token for Sister Vale'), 'nessa')
    await user.click(screen.getByRole('button', { name: 'Kick' }))
    await user.click(screen.getByRole('button', { name: 'Reset password' }))
    await user.click(screen.getByRole('button', { name: 'Remove seat' }))
    expect(onAssignToken).toHaveBeenCalledWith('seat-1', 'nessa')
    expect(onKick).toHaveBeenCalledWith('seat-1')
    expect(onResetPassword).toHaveBeenCalledWith('seat-1')
    expect(onRemove).toHaveBeenCalledWith('seat-1')
  })
})
