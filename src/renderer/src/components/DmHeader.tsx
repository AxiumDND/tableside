import type { CampaignInfo, RecentCampaign } from '../../../shared/types'
import { getSystemPack } from '../../../shared/systemPack'
import { TABLE_MODES, tableModeLabel, type TableMode } from '../../../shared/tableMode'
import { APP_NAME, APP_VERSION } from '../../../shared/version'
import appIcon from '../assets/icon.png'
import RecentCampaignMenu from './RecentCampaignMenu'

export type RightPanel = 'combat' | 'tools' | 'help' | 'music' | null

function buttonClass(active: boolean): string {
  return `rounded px-3 py-1 text-sm ${
    active ? 'bg-amber font-semibold text-on-amber' : 'border border-line hover:border-amber'
  }`
}

function modeButtonClass(active: boolean): string {
  return `rounded px-2 py-0.5 text-[11px] ${
    active ? 'bg-amber font-semibold text-on-amber' : 'text-muted hover:text-parchment'
  }`
}

export default function DmHeader({
  campaign,
  rightPanel,
  combatCount,
  mixerActive,
  tableMode = 'table',
  recentCampaigns = [],
  onNewCampaign,
  onOpenCampaign,
  onOpenRecent,
  onToggleCombat,
  onToggleMusic,
  onToggleHelp,
  onSetTableMode
}: {
  campaign: CampaignInfo | null
  rightPanel: RightPanel
  combatCount: number
  mixerActive: boolean
  tableMode?: TableMode
  recentCampaigns?: RecentCampaign[]
  onNewCampaign: () => void
  onOpenCampaign: () => void
  onOpenRecent?: (folder: string) => void
  onToggleCombat: () => void
  onToggleMusic: () => void
  onToggleHelp: () => void
  onSetTableMode?: (mode: TableMode) => void
}) {
  const tablePath =
    tableMode === 'vtt' ? 'VTT mode · remote table not hosted' : 'second-monitor player view'
  return (
    <header className="flex items-center gap-3 border-b border-line bg-panel px-4 py-2">
      <div>
        <div className="flex items-center gap-2">
          <img src={appIcon} alt="" className="h-7 w-7 rounded-sm" />
          <div className="flex items-baseline gap-2">
            <div className="font-display text-xl leading-none text-amber">{APP_NAME}</div>
            <div className="text-[11px] font-semibold tracking-wide text-amber-dim">v{APP_VERSION}</div>
          </div>
        </div>
        <div className="text-[11px] text-muted">
          {campaign
            ? `${getSystemPack(campaign.system).shortLabel} · ${tablePath}`
            : `Table tool · ${tablePath}`}
        </div>
      </div>
      <div
        role="radiogroup"
        aria-label="Night mode"
        className="flex shrink-0 rounded border border-line p-0.5"
      >
        {TABLE_MODES.map((mode) => {
          const selected = tableMode === mode
          return (
            <button
              key={mode}
              type="button"
              role="radio"
              aria-checked={selected}
              onClick={() => onSetTableMode?.(mode)}
              className={modeButtonClass(selected)}
            >
              {tableModeLabel(mode)}
            </button>
          )
        })}
      </div>
      <div className="ml-4 min-w-0 flex-1">
        <div className="truncate text-sm">{campaign?.name ?? 'No campaign open'}</div>
        <div className="truncate text-[11px] text-muted">{campaign?.folder ?? 'Choose a folder to begin'}</div>
      </div>
      <RecentCampaignMenu
        recentCampaigns={recentCampaigns}
        currentFolder={campaign?.folder}
        onOpenRecent={onOpenRecent}
        onOpenCampaign={onOpenCampaign}
        onNewCampaign={onNewCampaign}
      />
      <button type="button" onClick={onToggleCombat} className={buttonClass(rightPanel === 'combat')}>
        Combat
        {combatCount > 0 ? ` (${combatCount})` : ''}
      </button>
      <button type="button" onClick={onToggleMusic} className={buttonClass(rightPanel === 'music')}>
        Music
        {mixerActive ? ' ·' : ''}
      </button>
      <button type="button" onClick={onToggleHelp} className={buttonClass(rightPanel === 'help')}>
        Help &amp; settings
      </button>
    </header>
  )
}
