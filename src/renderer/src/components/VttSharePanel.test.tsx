// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import VttSharePanel from './VttSharePanel'

describe('VttSharePanel', () => {
  it('shows host status and table link without a working internet table', () => {
    render(<VttSharePanel />)
    expect(screen.getByRole('region', { name: 'Remote table' })).toBeTruthy()
    expect(screen.getByText('Host status')).toBeTruthy()
    expect(screen.getByText('Off')).toBeTruthy()
    expect(screen.getByText('Table link')).toBeTruthy()
    expect(screen.getByText('None')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Share table' })).toHaveProperty('disabled', true)
    expect(screen.getByRole('button', { name: 'Copy table link' })).toHaveProperty('disabled', true)
    expect(screen.queryByText(/https:\/\//i)).toBeNull()
    expect(screen.queryByText(/discord/i)).toBeNull()
    expect(screen.queryByText(/email/i)).toBeNull()
  })
})
