import { ipcMain } from 'electron'
import { IPC } from '../shared/ipc'
import {
  endVttShare,
  getVttState,
  kickVttSeat,
  removeVttSeat,
  assignVttToken,
  resetVttPassword,
  rotateVttLink,
  shareVttTable,
  stopVttHost
} from './vttRuntime'

export function registerVttIpc(): void {
  ipcMain.handle(IPC.vttGetState, () => getVttState())
  ipcMain.handle(IPC.vttShare, () => shareVttTable())
  ipcMain.handle(IPC.vttEndShare, () => endVttShare())
  ipcMain.handle(IPC.vttStopHost, () => stopVttHost())
  ipcMain.handle(IPC.vttRotateLink, () => rotateVttLink())
  ipcMain.handle(IPC.vttKickSeat, (_e, id: unknown) => kickVttSeat(String(id ?? '')))
  ipcMain.handle(IPC.vttRemoveSeat, (_e, id: unknown) => removeVttSeat(String(id ?? '')))
  ipcMain.handle(IPC.vttResetPassword, (_e, id: unknown) => resetVttPassword(String(id ?? '')))
  ipcMain.handle(IPC.vttAssignToken, (_e, payload: unknown) => {
    const row = payload && typeof payload === 'object' ? (payload as { id?: unknown; tokenId?: unknown }) : {}
    const tokenId = typeof row.tokenId === 'string' && row.tokenId.trim() ? row.tokenId.trim() : null
    return assignVttToken(String(row.id ?? ''), tokenId)
  })
}
