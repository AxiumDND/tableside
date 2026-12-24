import { emptyVttHostState, seatStatusLabel, type VttHostState } from '../../../shared/vtt'

export default function VttSharePanel({
  state = emptyVttHostState(),
  onShare,
  onEndShare,
  onCopyLink,
  onRotateLink,
  onKick,
  onRemove,
  onResetPassword,
  onAssignToken
}: {
  state?: VttHostState
  onShare?: () => void
  onEndShare?: () => void
  onCopyLink?: () => void
  onRotateLink?: () => void
  onKick?: (id: string) => void
  onRemove?: (id: string) => void
  onResetPassword?: (id: string) => void
  onAssignToken?: (id: string, tokenId: string | null) => void
}) {
  const pcTokens = (state.mapTokens ?? []).filter((token) => token.kind === 'pc')
  return (
    <section
      aria-label="Remote table"
      className="border-b border-line bg-panel px-4 py-2"
    >
      <div className="flex flex-wrap items-start gap-x-6 gap-y-2">
        <div className="min-w-[12rem]">
          <div className="text-[10px] uppercase tracking-wider text-muted">Host status</div>
          <div className="text-sm font-semibold text-amber">{state.hostStatus}</div>
          <p className="mt-0.5 max-w-md text-[11px] text-muted">{state.hostDetail}</p>
        </div>
        <div className="min-w-[12rem] flex-1">
          <div className="text-[10px] uppercase tracking-wider text-muted">Table link</div>
          <div className="break-all text-sm text-parchment">{state.tableLink ?? 'None'}</div>
          <p className="mt-0.5 max-w-xl text-[11px] text-muted">{state.setupNote}</p>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {state.sharing ? (
            <button
              type="button"
              onClick={onEndShare}
              className="rounded border border-line px-3 py-1 text-sm hover:border-amber"
            >
              End share
            </button>
          ) : (
            <button
              type="button"
              onClick={onShare}
              className="rounded bg-amber px-3 py-1 text-sm font-semibold text-on-amber"
            >
              Share table
            </button>
          )}
          <button
            type="button"
            disabled={!state.tableLink}
            onClick={onCopyLink}
            className="rounded border border-line px-3 py-1 text-sm hover:border-amber disabled:text-muted"
          >
            Copy table link
          </button>
          <button
            type="button"
            disabled={!state.listening}
            onClick={onRotateLink}
            className="rounded border border-line px-3 py-1 text-sm hover:border-amber disabled:text-muted"
            title="Old links stop working. Usernames and passwords still work on the new link."
          >
            Rotate table link
          </button>
        </div>
      </div>
      <div className="mt-2">
        <div className="text-[10px] uppercase tracking-wider text-muted">
          Seats ({state.seats.length}/{state.seatCap})
        </div>
        {state.seats.length === 0 ? (
          <p className="mt-0.5 text-[11px] text-muted">
            No seats yet. A player opens the table link, chooses a username and password, and sets a
            character name.
          </p>
        ) : (
          <table className="mt-1 w-full text-left text-[12px]">
            <thead className="text-[10px] uppercase tracking-wider text-muted">
              <tr>
                <th className="py-1 pr-3 font-normal">Character name</th>
                <th className="py-1 pr-3 font-normal">Login</th>
                <th className="py-1 pr-3 font-normal">Status</th>
                <th className="py-1 pr-3 font-normal">Token</th>
                <th className="py-1 font-normal">Actions</th>
              </tr>
            </thead>
            <tbody>
              {state.seats.map((seat) => (
                <tr key={seat.id} className="border-t border-line">
                  <td className="py-1 pr-3">{seat.characterName}</td>
                  <td className="py-1 pr-3">{seat.username}</td>
                  <td className="py-1 pr-3">{seatStatusLabel(seat.status)}</td>
                  <td className="py-1 pr-3">
                    <label className="sr-only" htmlFor={`assign-${seat.id}`}>
                      Assign token for {seat.characterName}
                    </label>
                    <select
                      id={`assign-${seat.id}`}
                      aria-label={`Assign token for ${seat.characterName}`}
                      className="rounded border border-line bg-ink px-1 py-0.5 text-[11px]"
                      value={seat.assignedTokenId ?? ''}
                      disabled={!state.sharing || pcTokens.length === 0}
                      onChange={(event) =>
                        onAssignToken?.(seat.id, event.target.value ? event.target.value : null)
                      }
                    >
                      <option value="">Unassigned</option>
                      {pcTokens.map((token) => (
                        <option key={token.id} value={token.id}>
                          {token.label}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td className="py-1">
                    <div className="flex flex-wrap gap-1">
                      <button
                        type="button"
                        onClick={() => onResetPassword?.(seat.id)}
                        className="rounded border border-line px-2 py-0.5 text-[11px] hover:border-amber"
                      >
                        Reset password
                      </button>
                      <button
                        type="button"
                        onClick={() => onKick?.(seat.id)}
                        className="rounded border border-line px-2 py-0.5 text-[11px] hover:border-amber"
                        disabled={!state.sharing || seat.status === 'kicked'}
                      >
                        Kick
                      </button>
                      <button
                        type="button"
                        onClick={() => onRemove?.(seat.id)}
                        className="rounded border border-line px-2 py-0.5 text-[11px] hover:border-amber"
                      >
                        Remove seat
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <p className="mt-1 text-[11px] text-muted">
          Show a battle map to players, then assign each signed-in seat a PC token. Players can move
          only that token. They cannot paint fog.
        </p>
      </div>
    </section>
  )
}
