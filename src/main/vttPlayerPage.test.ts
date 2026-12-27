import { describe, expect, it } from 'vitest'
import { vttPlayerPageHtml } from './vttPlayerPage'

describe('VTT player page', () => {
  it('gives a signed-in seat a D&D Beyond sidebar that can collapse to a rail', () => {
    const html = vttPlayerPageHtml()
    expect(html).toContain('id="ddb-sidebar"')
    expect(html).toContain('id="ddb-toggle"')
    expect(html).toContain('id="ddb-frame"')
    expect(html).toContain('D&amp;D Beyond')
    expect(html).toContain('ddb-collapsed')
    expect(html).toContain('https://www.dndbeyond.com/')
    expect(html).toContain('https://www.dndbeyond.com/sign-in')
    expect(html).toContain('id="ddb-window"')
    expect(html).toContain('id="ddb-focus"')
    expect(html).toContain('framed pane cannot keep a Beyond login')
    expect(html).toContain('Tableside never asks for or stores that password')
    expect(html).not.toMatch(/id="ddb-[^"]*password"/)
    expect(html).not.toContain('D&D Beyond password')
  })

  it('keeps map pan, zoom, and art markup on the player page', () => {
    const html = vttPlayerPageHtml()
    expect(html).toContain('Pan and zoom the map')
    expect(html).toContain('The DM is showing art. This view stays fixed.')
    expect(html).toContain('id="stage"')
    expect(html).toContain('id="map-stage"')
  })
})
