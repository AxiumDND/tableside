/** Laptop-browser player site served by the local VTT host. No map sync in this slice. */
export function vttPlayerPageHtml(): string {
  return `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Tableside table</title>
    <style>
      :root { color-scheme: dark; }
      * { box-sizing: border-box; }
      body {
        margin: 0;
        min-height: 100vh;
        font-family: "Segoe UI", Candara, system-ui, sans-serif;
        background: #0b0d11;
        color: #e6ebf2;
      }
      main { max-width: 28rem; margin: 0 auto; padding: 2.5rem 1.25rem; }
      h1 { font-family: Palatino, Georgia, serif; color: #e6d38a; font-weight: 600; margin: 0 0 0.35rem; }
      p, label { color: #8b95a6; }
      .card { background: #141820; border: 1px solid #343c4a; border-radius: 0.5rem; padding: 1rem; margin-top: 1rem; }
      label { display: block; font-size: 0.75rem; letter-spacing: 0.04em; text-transform: uppercase; margin: 0.75rem 0 0.25rem; }
      input {
        width: 100%;
        padding: 0.5rem 0.6rem;
        border-radius: 0.35rem;
        border: 1px solid #343c4a;
        background: #0b0d11;
        color: #e6ebf2;
      }
      button {
        margin-top: 1rem;
        border: 0;
        border-radius: 0.35rem;
        padding: 0.5rem 0.9rem;
        background: #e6d38a;
        color: #0b0d11;
        font-weight: 600;
        cursor: pointer;
      }
      button.secondary { background: transparent; color: #e6ebf2; border: 1px solid #343c4a; margin-left: 0.4rem; }
      .tabs { display: flex; gap: 0.4rem; margin-top: 1rem; }
      .tabs button {
        margin-top: 0;
        background: transparent;
        color: #e6ebf2;
        border: 1px solid #343c4a;
      }
      .tabs button[aria-selected="true"] { background: #e6d38a; color: #0b0d11; border-color: #e6d38a; }
      .error { color: #e05b55; min-height: 1.2rem; }
      .ok { color: #6ecb86; }
      ul { padding-left: 1.1rem; }
      .muted { font-size: 0.85rem; }
    </style>
  </head>
  <body>
    <main>
      <h1>Tableside</h1>
      <p class="muted">Laptop browser seat. Sign in with your Tableside username and password.</p>
      <div id="app" class="card">Loading…</div>
    </main>
    <script>
      const app = document.getElementById('app')
      const tableCode = (location.pathname.match(/^\\/t\\/([^/]+)/) || [])[1] || ''

      async function api(path, options) {
        const res = await fetch(path, Object.assign({ credentials: 'same-origin', headers: { 'Content-Type': 'application/json' } }, options || {}))
        let body = null
        try { body = await res.json() } catch (err) { body = null }
        return { res, body }
      }

      function show(html) { app.innerHTML = html }

      function field(id, label, type) {
        return '<label for="' + id + '">' + label + '</label><input id="' + id + '" type="' + type + '" autocomplete="' + (type === 'password' ? 'current-password' : 'username') + '" />'
      }

      async function boot() {
        if (!tableCode) {
          show('<p>Open the table link from your DM.</p>')
          return
        }
        const gate = await api('/api/gate?code=' + encodeURIComponent(tableCode))
        if (!gate.body || gate.body.ok !== true) {
          show('<p class="error">' + ((gate.body && gate.body.error) || 'This table link is not valid.') + '</p>')
          return
        }
        const me = await api('/api/me')
        if (me.res.ok && me.body && me.body.username) {
          renderSeat(me.body)
          return
        }
        renderAuth('signin')
      }

      function renderAuth(mode, notice) {
        const reset = mode === 'reset'
        const create = mode === 'create'
        show(
          '<div class="tabs">' +
            '<button type="button" id="tab-signin" aria-selected="' + (!create && !reset) + '">Sign in</button>' +
            '<button type="button" id="tab-create" aria-selected="' + create + '">Create account</button>' +
          '</div>' +
          (notice ? '<p class="error">' + notice + '</p>' : '<p class="error" id="err"></p>') +
          field('username', 'Username', 'text') +
          (reset
            ? field('password', 'New password', 'password') + field('confirm', 'Confirm password', 'password')
            : field('password', 'Password', 'password') + (create ? field('confirm', 'Confirm password', 'password') + field('character', 'Character name', 'text') : '')) +
          '<button type="button" id="go">' + (reset ? 'Set new password' : create ? 'Create account' : 'Sign in') + '</button>' +
          (reset ? '' : '<p class="muted">A new player chooses a username and password. Username stays the login. Character name is what the table sees, and you can change it later.</p>')
        )
        document.getElementById('tab-signin').onclick = () => renderAuth('signin')
        document.getElementById('tab-create').onclick = () => renderAuth('create')
        document.getElementById('go').onclick = () => submitAuth(mode)
      }

      async function submitAuth(mode) {
        const err = document.getElementById('err')
        const username = document.getElementById('username').value
        const password = document.getElementById('password').value
        const confirmEl = document.getElementById('confirm')
        const characterEl = document.getElementById('character')
        let path = '/api/login'
        let payload = { code: tableCode, username, password }
        if (mode === 'create') {
          path = '/api/register'
          payload = { code: tableCode, username, password, confirmPassword: confirmEl.value, characterName: characterEl.value }
        } else if (mode === 'reset') {
          path = '/api/reset-password'
          payload = { code: tableCode, username, password, confirmPassword: confirmEl.value }
        }
        const result = await api(path, { method: 'POST', body: JSON.stringify(payload) })
        if (result.body && result.body.resetRequired) {
          renderAuth('reset', result.body.error)
          document.getElementById('username').value = username
          return
        }
        if (!result.res.ok) {
          if (err) err.textContent = (result.body && result.body.error) || 'Could not sign in.'
          return
        }
        renderSeat(result.body)
      }

      function renderSeat(session) {
        show(
          '<p class="ok">Signed in as ' + session.username + '</p>' +
          '<p>Character name: <strong id="shown-name"></strong></p>' +
          '<label for="character">Change character name</label>' +
          '<input id="character" type="text" />' +
          '<p class="error" id="err"></p>' +
          '<button type="button" id="save-name">Save character name</button>' +
          '<button type="button" class="secondary" id="sign-out">Sign out</button>' +
          '<p class="muted">The DM has not shared a map in this build. Map sync and token moves come next. You cannot move a token yet.</p>' +
          '<div id="seats"></div>'
        )
        document.getElementById('shown-name').textContent = session.characterName
        document.getElementById('character').value = session.characterName
        document.getElementById('save-name').onclick = saveName
        document.getElementById('sign-out').onclick = signOut
        pollSeat()
      }

      async function saveName() {
        const err = document.getElementById('err')
        const result = await api('/api/me', { method: 'PATCH', body: JSON.stringify({ characterName: document.getElementById('character').value }) })
        if (!result.res.ok) {
          err.textContent = (result.body && result.body.error) || 'Could not save the character name.'
          return
        }
        document.getElementById('shown-name').textContent = result.body.characterName
        err.textContent = ''
        await refreshSeats()
      }

      async function signOut() {
        await api('/api/logout', { method: 'POST', body: '{}' })
        renderAuth('signin')
      }

      async function refreshSeats() {
        const seats = await api('/api/seats')
        const box = document.getElementById('seats')
        if (box && seats.body && Array.isArray(seats.body.seats)) {
          box.innerHTML = '<p class="muted">At the table</p><ul>' + seats.body.seats.map((seat) => '<li>' + seat.characterName + '</li>').join('') + '</ul>'
        }
      }

      async function pollSeat() {
        const me = await api('/api/me')
        if (!document.getElementById('shown-name')) return
        if (!me.res.ok) {
          renderAuth('signin', (me.body && me.body.error) || 'Sign in again.')
          return
        }
        document.getElementById('shown-name').textContent = me.body.characterName
        await refreshSeats()
        setTimeout(pollSeat, 2500)
      }

      boot()
    </script>
  </body>
</html>`
}
