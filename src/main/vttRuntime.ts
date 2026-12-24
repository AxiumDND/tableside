import { app, type BrowserWindow } from 'electron'
import { IPC } from '../shared/ipc'
import { emptyVttHostState, type VttHostState } from '../shared/vtt'
import {
  findNpcPortraitFile,
  findSrdItemFile,
  findSrdPortraitFile,
  findSrdSchoolFile,
  findStockArtFile
} from './mediaAssets'
import { getPlayerState, setPlayerState, setPlayerStateListener } from './playerOutput'
import { parseTabledmSrc } from './vttCampaign'
import { createVttTable, type VttTable } from './vttTable'

let table: VttTable | null = null
let getDmWindow: () => BrowserWindow | null = () => null
let getCampaignFolder: () => string | null = () => null

function dataDir(): string {
  return app.getPath('userData')
}

function emit(state: VttHostState): VttHostState {
  const win = getDmWindow()
  if (win && !win.isDestroyed()) win.webContents.send(IPC.vttState, state)
  return state
}

function resolveBundledAsset(src: string): string | null {
  const parsed = parseTabledmSrc(src)
  if (!parsed) return null
  if (parsed.kind === 'srd-portrait') return findSrdPortraitFile(parsed.name ?? '')
  if (parsed.kind === 'srd-item') return findSrdItemFile(parsed.name ?? '')
  if (parsed.kind === 'srd-school') return findSrdSchoolFile(parsed.name ?? '')
  if (parsed.kind === 'stock-art') return findStockArtFile(parsed.name ?? '')
  if (parsed.kind === 'npc-portrait') {
    return findNpcPortraitFile(parsed.race ?? '', parsed.gender ?? '', parsed.id ?? '')
  }
  return null
}

async function ensureTable(): Promise<VttTable> {
  if (!table) {
    table = createVttTable({
      dataDir: dataDir(),
      getCampaignFolder,
      getPlayerState,
      setPlayerState: (next) => {
        setPlayerState(next)
      },
      resolveBundledAsset,
      onMapNoteWritten: () => {
        const win = getDmWindow()
        if (win && !win.isDestroyed()) win.webContents.send(IPC.vttMapNoteChanged)
      },
      onChange: () => {
        if (table) emit(table.getState())
      }
    })
    await table.load()
    setPlayerStateListener(() => {
      void table?.refreshLiveMap().then(() => {
        if (table) emit(table.getState())
      })
    })
  }
  return table
}

export function configureVttRuntime(deps: {
  getDmWindow: () => BrowserWindow | null
  getCampaignFolder: () => string | null
}): void {
  getDmWindow = deps.getDmWindow
  getCampaignFolder = deps.getCampaignFolder
}

export async function getVttState(): Promise<VttHostState> {
  const current = await ensureTable()
  await current.refreshLiveMap()
  return current.getState()
}

export async function shareVttTable(): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.share())
}

export async function endVttShare(): Promise<VttHostState> {
  if (!table) return emptyVttHostState()
  return emit(await table.endShare())
}

export async function stopVttHost(): Promise<VttHostState> {
  if (!table) return emptyVttHostState()
  const state = await table.stop()
  return emit(state)
}

export async function rotateVttLink(): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.rotateLink())
}

export async function kickVttSeat(id: string): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.kickSeat(id))
}

export async function removeVttSeat(id: string): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.removeSeat(id))
}

export async function resetVttPassword(id: string): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.resetPassword(id))
}

export async function assignVttToken(id: string, tokenId: string | null): Promise<VttHostState> {
  const current = await ensureTable()
  return emit(await current.assignToken(id, tokenId))
}
