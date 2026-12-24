import { app, type BrowserWindow } from 'electron'
import { IPC } from '../shared/ipc'
import { emptyVttHostState, type VttHostState } from '../shared/vtt'
import { createVttTable, type VttTable } from './vttTable'

let table: VttTable | null = null
let getDmWindow: () => BrowserWindow | null = () => null

function dataDir(): string {
  return app.getPath('userData')
}

function emit(state: VttHostState): VttHostState {
  const win = getDmWindow()
  if (win && !win.isDestroyed()) win.webContents.send(IPC.vttState, state)
  return state
}

async function ensureTable(): Promise<VttTable> {
  if (!table) {
    table = createVttTable({
      dataDir: dataDir(),
      onChange: () => {
        if (table) emit(table.getState())
      }
    })
    await table.load()
  }
  return table
}

export function configureVttRuntime(deps: { getDmWindow: () => BrowserWindow | null }): void {
  getDmWindow = deps.getDmWindow
}

export async function getVttState(): Promise<VttHostState> {
  const current = await ensureTable()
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
