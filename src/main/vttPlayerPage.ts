/** Laptop-browser player site served by the local VTT host. */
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
      html, body { margin: 0; height: 100%; }
      body {
        font-family: "Segoe UI", Candara, system-ui, sans-serif;
        background: #0b0d11;
        color: #e6ebf2;
      }
      main.auth { max-width: 28rem; margin: 0 auto; padding: 2.5rem 1.25rem; }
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
      .table { display: none; height: 100%; flex-direction: column; }
      body.signed-in main.auth { display: none; }
      body.signed-in .table { display: flex; }
      .bar {
        display: flex; flex-wrap: wrap; gap: 0.6rem; align-items: center;
        padding: 0.55rem 0.8rem; border-bottom: 1px solid #343c4a; background: #141820;
      }
      .bar strong { color: #e6d38a; }
      .bar input { width: 12rem; }
      .bar button { margin-top: 0; }
      .stage { position: relative; flex: 1; background: #000; overflow: hidden; touch-action: none; }
      .wait {
        position: absolute; inset: 0; display: flex; align-items: center; justify-content: center;
        color: #8b95a6; text-align: center; padding: 1rem;
      }
      .art { width: 100%; height: 100%; object-fit: contain; background: #000; }
      .map-stage { position: absolute; inset: 0; overflow: hidden; background: #000; }
      .map-fog { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; image-rendering: pixelated; }
      .token {
        position: absolute; transform: translate(-50%, -50%);
        border: 0; padding: 0; background: transparent; color: inherit;
        pointer-events: none;
      }
      .token.mine { cursor: grab; pointer-events: auto; }
      .token .ring {
        display: block; width: 100%; aspect-ratio: 1; border-radius: 999px; overflow: hidden;
        border: 2px solid #e6d38a; background: #0b0d11;
      }
      .token.monster .ring { border-color: #e05b55; }
      .token.npc .ring { border-color: #6ecb86; }
      .token img { width: 100%; height: 100%; object-fit: cover; display: block; }
      .token .ini { display: flex; width: 100%; height: 100%; align-items: center; justify-content: center; font-size: 10px; font-weight: 700; }
      .token .name {
        position: absolute; top: 100%; left: 50%; transform: translateX(-50%);
        margin-top: 2px; white-space: nowrap; font-size: 10px; font-weight: 700;
        background: rgba(11,13,17,0.9); padding: 1px 4px; border-radius: 3px;
      }
      .hint { font-size: 12px; color: #8b95a6; }
    </style>
  </head>
  <body>
    <main class="auth">
      <h1>Tableside</h1>
      <p class="muted">Laptop browser seat. Sign in with your Tableside username and password.</p>
      <div id="app" class="card">Loading…</div>
    </main>
    <div class="table" id="table">
      <div class="bar">
        <strong id="who"></strong>
        <span class="hint" id="assign-hint"></span>
        <label for="table-character" style="margin:0">Character name</label>
        <input id="table-character" type="text" />
        <button type="button" id="save-name">Save</button>
        <button type="button" class="secondary" id="sign-out">Sign out</button>
      </div>
      <div class="stage" id="stage"></div>
    </div>
    <script>
      const app = document.getElementById('app')
      const tableCode = (location.pathname.match(/^\\/t\\/([^/]+)/) || [])[1] || ''
      let pollTimer = 0
      let snapshot = null
      let camera = { zoom: 1, centerX: 0.5, centerY: 0.5 }
      let cameraMapKey = ''
      let natural = { w: 1, h: 1 }
      let drag = null
      let pan = null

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
          enterTable(me.body)
          return
        }
        renderAuth('signin')
      }

      function renderAuth(mode, notice) {
        document.body.classList.remove('signed-in')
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
        enterTable(result.body)
      }

      function enterTable(session) {
        document.body.classList.add('signed-in')
        document.getElementById('who').textContent = session.characterName
        document.getElementById('table-character').value = session.characterName
        document.getElementById('save-name').onclick = saveName
        document.getElementById('sign-out').onclick = signOut
        pollTable()
      }

      async function saveName() {
        const result = await api('/api/me', { method: 'PATCH', body: JSON.stringify({ characterName: document.getElementById('table-character').value }) })
        if (!result.res.ok) return
        document.getElementById('who').textContent = result.body.characterName
      }

      async function signOut() {
        if (pollTimer) clearTimeout(pollTimer)
        await api('/api/logout', { method: 'POST', body: '{}' })
        snapshot = null
        renderAuth('signin')
      }

      async function pollTable() {
        const me = await api('/api/me')
        if (!document.body.classList.contains('signed-in')) return
        if (!me.res.ok) {
          renderAuth('signin', (me.body && me.body.error) || 'Sign in again.')
          return
        }
        document.getElementById('who').textContent = me.body.characterName
        const table = await api('/api/table')
        if (table.res.ok && table.body) {
          snapshot = table.body
          renderStage()
        }
        pollTimer = setTimeout(pollTable, 400)
      }

      function clamp(v, a, b) { return Math.min(b, Math.max(a, v)) }
      function clampCamera(next, visW, visH) {
        const zoom = clamp(next.zoom, 1, 8)
        const halfW = visW / 2
        const halfH = visH / 2
        return {
          zoom,
          centerX: visW >= 1 ? 0.5 : clamp(next.centerX, halfW, 1 - halfW),
          centerY: visH >= 1 ? 0.5 : clamp(next.centerY, halfH, 1 - halfH)
        }
      }
      function layout(viewW, viewH) {
        const fit = Math.min(viewW / natural.w, viewH / natural.h)
        const scale = fit * camera.zoom
        const visW = viewW / (natural.w * scale)
        const visH = viewH / (natural.h * scale)
        camera = clampCamera(camera, visW, visH)
        return {
          scale,
          tx: viewW / 2 - camera.centerX * natural.w * scale,
          ty: viewH / 2 - camera.centerY * natural.h * scale
        }
      }
      function imagePoint(clientX, clientY, pane, lay) {
        return {
          x: clamp((clientX - pane.left - lay.tx) / (natural.w * lay.scale), 0, 1),
          y: clamp((clientY - pane.top - lay.ty) / (natural.h * lay.scale), 0, 1)
        }
      }
      function decodeFog(encoded, size) {
        const n = Math.max(8, Math.min(256, size || 96))
        const cells = new Uint8Array(n * n)
        if (!encoded) return cells
        const bin = atob(encoded)
        for (let i = 0; i < cells.length; i++) {
          const bit = bin.charCodeAt(i >> 3)
          if (bit & (1 << (i & 7))) cells[i] = 1
        }
        return cells
      }
      function initials(label) {
        const parts = String(label || '').trim().split(/\\s+/).filter(Boolean)
        if (parts.length >= 2) return (parts[0][0] + parts[1][0]).toUpperCase()
        return ((parts[0] || '?').replace(/[^a-zA-Z0-9]/g, '').slice(0, 2) || '?').toUpperCase()
      }
      function snapPoint(x, y, cell, space, aspect, originX, originY) {
        const stepX = Math.min(0.5, Math.max(0.008, cell || 0.05))
        const stepY = aspect > 0 ? stepX / aspect : stepX
        const squares = space === 'large' || space === 'gargantuan' ? (space === 'large' ? 2 : 4) : 1
        const even = squares % 2 === 0
        const baseX = ((originX % stepX) + stepX) % stepX
        const baseY = ((originY % stepY) + stepY) % stepY
        const offsetX = even ? baseX : baseX + stepX / 2
        const offsetY = even ? baseY : baseY + stepY / 2
        const snap = (value, step, offset) => Math.round((value - offset) / step) * step + offset
        return { x: clamp(snap(x, stepX, offsetX), 0, 1), y: clamp(snap(y, stepY, offsetY), 0, 1) }
      }

      function renderStage() {
        const stage = document.getElementById('stage')
        const hint = document.getElementById('assign-hint')
        if (!snapshot || snapshot.view === 'idle') {
          hint.textContent = snapshot && snapshot.assignedTokenId ? 'Assigned token ready when the map is shown.' : 'Waiting for the DM.'
          stage.innerHTML = '<div class="wait">The DM has not shared a map</div>'
          return
        }
        if (snapshot.view === 'art') {
          hint.textContent = 'The DM is showing art. This view stays fixed.'
          const current = stage.querySelector('img.art')
          if (!current || current.getAttribute('src') !== snapshot.imageUrl) {
            stage.innerHTML = '<img class="art" alt="" src="' + snapshot.imageUrl + '" />'
          }
          return
        }
        hint.textContent = snapshot.assignedTokenId
          ? 'Drag your token. Pan and zoom the map. Fog stays with the DM.'
          : 'Pan and zoom the map. The DM has not assigned you a token yet.'
        const key = snapshot.imageUrl + ':' + snapshot.title
        if (cameraMapKey !== key) {
          cameraMapKey = key
          camera = snapshot.camera || { zoom: 1, centerX: 0.5, centerY: 0.5 }
        }
        if (!stage.querySelector('.map-stage')) {
          stage.innerHTML = '<div class="map-stage" id="map-stage"></div>'
          bindMap(stage.querySelector('.map-stage'))
        }
        drawMap()
      }

      function bindMap(pane) {
        pane.addEventListener('wheel', (event) => {
          event.preventDefault()
          if (!snapshot || snapshot.view !== 'map') return
          const rect = pane.getBoundingClientRect()
          const lay = layout(rect.width, rect.height)
          const point = imagePoint(event.clientX, event.clientY, rect, lay)
          const nextZoom = clamp(camera.zoom * (event.deltaY < 0 ? 1.12 : 0.89), 1, 8)
          const widthAt = natural.w * (Math.min(rect.width / natural.w, rect.height / natural.h) * nextZoom)
          const heightAt = natural.h * (Math.min(rect.width / natural.w, rect.height / natural.h) * nextZoom)
          camera = clampCamera({
            zoom: nextZoom,
            centerX: point.x - (event.clientX - (rect.left + rect.width / 2)) / widthAt,
            centerY: point.y - (event.clientY - (rect.top + rect.height / 2)) / heightAt
          }, rect.width / widthAt, rect.height / heightAt)
          drawMap()
        }, { passive: false })
        pane.addEventListener('pointerdown', (event) => {
          if (!snapshot || snapshot.view !== 'map') return
          const tokenEl = event.target.closest && event.target.closest('[data-token]')
          if (tokenEl && tokenEl.getAttribute('data-mine') === '1') {
            drag = { id: tokenEl.getAttribute('data-token'), moved: false }
            pane.setPointerCapture(event.pointerId)
            return
          }
          pan = { x: event.clientX, y: event.clientY }
          pane.setPointerCapture(event.pointerId)
        })
        pane.addEventListener('pointermove', (event) => {
          const rect = pane.getBoundingClientRect()
          const lay = layout(rect.width, rect.height)
          if (drag) {
            const point = imagePoint(event.clientX, event.clientY, rect, lay)
            const token = (snapshot.tokens || []).find((item) => item.id === drag.id)
            const snapped = snapPoint(point.x, point.y, snapshot.tokenScale, token && token.space, snapshot.mapAspect || (natural.h / natural.w), snapshot.gridX, snapshot.gridY)
            drag.moved = true
            drag.x = snapped.x
            drag.y = snapped.y
            const live = pane.querySelector('[data-token="' + drag.id + '"]')
            if (live) {
              live.style.left = (snapped.x * 100) + '%'
              live.style.top = (snapped.y * 100) + '%'
            }
            return
          }
          if (!pan) return
          const contentW = natural.w * lay.scale
          const contentH = natural.h * lay.scale
          camera = clampCamera({
            zoom: camera.zoom,
            centerX: camera.centerX - (event.clientX - pan.x) / contentW,
            centerY: camera.centerY - (event.clientY - pan.y) / contentH
          }, rect.width / contentW, rect.height / contentH)
          pan = { x: event.clientX, y: event.clientY }
          drawMap()
        })
        pane.addEventListener('pointerup', async () => {
          if (drag && drag.moved) {
            const result = await api('/api/token-move', { method: 'POST', body: JSON.stringify({ tokenId: drag.id, x: drag.x, y: drag.y }) })
            if (result.res.ok && result.body) snapshot = result.body
          }
          drag = null
          pan = null
          drawMap()
        })
      }

      function drawMap() {
        const pane = document.getElementById('map-stage')
        if (!pane || !snapshot || snapshot.view !== 'map') return
        const img = new Image()
        img.onload = () => {
          natural = { w: img.naturalWidth || 1, h: img.naturalHeight || 1 }
          paintMap(pane)
        }
        img.src = snapshot.imageUrl
        if (img.complete && img.naturalWidth) {
          natural = { w: img.naturalWidth, h: img.naturalHeight }
          paintMap(pane)
        }
      }

      function paintMap(pane) {
        const rect = pane.getBoundingClientRect()
        const lay = layout(rect.width || 1, rect.height || 1)
        const cells = decodeFog(snapshot.fog, snapshot.fogSize)
        let content = pane.querySelector('.map-content')
        if (!content || content.getAttribute('data-src') !== snapshot.imageUrl) {
          const tokens = (snapshot.tokens || []).map((token) => {
            const mine = snapshot.assignedTokenId === token.id
            return '<button type="button" class="token ' + token.kind + (mine ? ' mine' : '') + '" data-token="' + token.id + '" data-mine="' + (mine ? '1' : '0') + '" style="left:' + (token.x * 100) + '%;top:' + (token.y * 100) + '%;width:' + (token.size * 100) + '%">' +
              '<span class="ring">' + (token.imageUrl ? '<img alt="" src="' + token.imageUrl + '" />' : '<span class="ini">' + initials(token.label) + '</span>') + '</span>' +
              '<span class="name">' + token.label + '</span></button>'
          }).join('')
          pane.innerHTML = '<div class="map-content" data-src="' + snapshot.imageUrl + '" style="position:absolute;left:0;top:0;width:' + natural.w + 'px;height:' + natural.h + 'px;transform-origin:top left">' +
            '<img alt="" src="' + snapshot.imageUrl + '" style="display:block;width:100%;height:100%;pointer-events:none" />' +
            tokens +
            '<canvas class="map-fog" width="' + snapshot.fogSize + '" height="' + snapshot.fogSize + '"></canvas></div>'
          content = pane.querySelector('.map-content')
        }
        content.style.width = natural.w + 'px'
        content.style.height = natural.h + 'px'
        content.style.transform = 'translate(' + lay.tx + 'px,' + lay.ty + 'px) scale(' + lay.scale + ')'
        for (const token of snapshot.tokens || []) {
          let el = content.querySelector('[data-token="' + token.id + '"]')
          const mine = snapshot.assignedTokenId === token.id
          if (!el) {
            el = document.createElement('button')
            el.type = 'button'
            el.className = 'token ' + token.kind + (mine ? ' mine' : '')
            el.setAttribute('data-token', token.id)
            el.innerHTML = '<span class="ring">' + (token.imageUrl ? '<img alt="" src="' + token.imageUrl + '" />' : '<span class="ini">' + initials(token.label) + '</span>') + '</span><span class="name"></span>'
            content.insertBefore(el, content.querySelector('canvas'))
          }
          el.setAttribute('data-mine', mine ? '1' : '0')
          el.className = 'token ' + token.kind + (mine ? ' mine' : '')
          const live = drag && drag.id === token.id && drag.moved ? drag : token
          el.style.left = (live.x * 100) + '%'
          el.style.top = (live.y * 100) + '%'
          el.style.width = (token.size * 100) + '%'
          const name = el.querySelector('.name')
          if (name) name.textContent = token.label
        }
        const canvas = pane.querySelector('canvas')
        canvas.width = snapshot.fogSize
        canvas.height = snapshot.fogSize
        const ctx = canvas.getContext('2d')
        const image = ctx.createImageData(snapshot.fogSize, snapshot.fogSize)
        for (let i = 0; i < cells.length; i++) {
          if (!cells[i]) continue
          const p = i * 4
          image.data[p + 3] = 255
        }
        ctx.putImageData(image, 0, 0)
      }

      boot()
    </script>
  </body>
</html>`
}
