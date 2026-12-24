import { ipcMain } from 'electron'
import { IPC } from '../shared/ipc'
import {
  endVttShare,
  getVttState,
  kickVttSeat,
  removeVttSeat,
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
}
