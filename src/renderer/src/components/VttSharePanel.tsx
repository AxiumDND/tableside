import { VTT_SHARE_PLACEHOLDER } from '../../../shared/tableMode'

export default function VttSharePanel() {
  return (
    <section
      aria-label="Remote table"
      className="border-b border-line bg-panel px-4 py-2"
    >
      <div className="flex flex-wrap items-start gap-x-6 gap-y-2">
        <div className="min-w-[12rem]">
          <div className="text-[10px] uppercase tracking-wider text-muted">Host status</div>
          <div className="text-sm font-semibold text-amber">{VTT_SHARE_PLACEHOLDER.hostStatus}</div>
          <p className="mt-0.5 max-w-md text-[11px] text-muted">{VTT_SHARE_PLACEHOLDER.hostDetail}</p>
        </div>
        <div className="min-w-[12rem] flex-1">
          <div className="text-[10px] uppercase tracking-wider text-muted">Table link</div>
          <div className="text-sm text-parchment">{VTT_SHARE_PLACEHOLDER.tableLinkLabel}</div>
          <p className="mt-0.5 max-w-md text-[11px] text-muted">{VTT_SHARE_PLACEHOLDER.tableLinkDetail}</p>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <button
            type="button"
            disabled
            className="rounded border border-line px-3 py-1 text-sm text-muted"
            title="Share table needs the HTTPS host, which is not in this build"
          >
            Share table
          </button>
          <button
            type="button"
            disabled
            className="rounded border border-line px-3 py-1 text-sm text-muted"
            title="No table link until the remote host is running"
          >
            Copy table link
          </button>
        </div>
      </div>
      <p className="mt-2 text-[11px] text-muted">{VTT_SHARE_PLACEHOLDER.seatsDetail}</p>
    </section>
  )
}
