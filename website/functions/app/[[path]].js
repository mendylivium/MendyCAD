// /app/: Mendy CAD in the browser (Beta).
// Its files are not part of this site. GitHub Actions builds them with each
// release (.github/workflows/web.yml) and puts them on the branch web-app;
// they are fetched from there and kept in Cloudflare's cache. So a release
// shows up here without building the site again.

const SOURCE = 'https://raw.githubusercontent.com/mendylivium/MendyCAD/web-app/'

const TYPES = {
  html: 'text/html; charset=utf-8',
  js: 'text/javascript; charset=utf-8',
  png: 'image/png',
  // Stored compressed; the page unpacks it (see web/index.html).
  gz: 'application/octet-stream',
}

export async function onRequestGet({ request, params }) {
  const url = new URL(request.url)
  // Relative addresses in the page need the slash.
  if (url.pathname === '/app') return Response.redirect(`${url.origin}/app/${url.search}`, 301)

  const parts = Array.isArray(params.path) ? params.path : []
  const path = parts.join('/') || 'index.html'
  const ext = path.split('.').pop()
  if (parts.some((p) => p === '' || p === '.' || p === '..') || !TYPES[ext]) return new Response('Not found', { status: 404 })

  // A build folder is named after its contents (web/pack.py), so it never
  // goes stale; index.html says which one is the newest.
  const forever = /^build-[0-9a-f]{12}\//.test(path)
  const ttl = forever ? 31536000 : 60
  const upstream = await fetch(SOURCE + path, { cf: { cacheEverything: true, cacheTtlByStatus: { '200-299': ttl, '404': 30, '500-599': 0 } } })
  if (!upstream.ok) {
    const text = upstream.status === 404 ? 'Not found' : 'The browser version cannot be reached right now. Please try again in a minute.'
    return new Response(text, { status: upstream.status === 404 ? 404 : 502, headers: { 'Content-Type': 'text/plain; charset=utf-8' } })
  }

  const headers = new Headers({
    'Content-Type': TYPES[ext],
    'Cache-Control': forever ? 'public, max-age=31536000, immutable' : 'no-cache',
    'X-Content-Type-Options': 'nosniff',
    'Referrer-Policy': 'strict-origin-when-cross-origin',
  })
  // For the progress of the download. Not when the body was unpacked on the way.
  const length = upstream.headers.get('Content-Length')
  if (length && !upstream.headers.get('Content-Encoding')) headers.set('Content-Length', length)
  return new Response(upstream.body, { headers })
}
