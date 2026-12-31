const origin = 'https://api.refercent.com';

function marked(request) {
  const accept = request.headers.get('Accept') || '';
  return accept.split(',').some((part) => part.trim().split(';')[0] === 'text/markdown');
}

function secure(response) {
  const output = new Response(response.body, response);
  const headers = output.headers;
  headers.set('X-Content-Type-Options', 'nosniff');
  headers.set('Referrer-Policy', 'strict-origin-when-cross-origin');
  headers.set('Permissions-Policy', 'camera=(), microphone=(), geolocation=()');
  headers.set('Strict-Transport-Security', 'max-age=31536000');
  if (headers.get('content-type')?.includes('text/html')) {
    headers.set(
      'Content-Security-Policy',
      "default-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; script-src 'self' https://api.micaforge.com; style-src 'self' 'unsafe-inline'; connect-src 'self' https://api.refercent.com https://api.micaforge.com; img-src 'self' data: blob:; font-src 'self' data:; form-action 'self'",
    );
  }
  if (output.status === 404) headers.set('Cache-Control', 'no-store');
  return output;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const path = url.pathname;
    if (url.hostname === 'www.refercent.com') {
      url.hostname = 'refercent.com';
      return Response.redirect(url, 301);
    }
    if (!['GET', 'HEAD'].includes(request.method)) {
      return new Response(null, { status: 405, headers: { Allow: 'GET, HEAD' } });
    }
    if (path !== '/' && (path.endsWith('/') || path.endsWith('.html'))) {
      url.pathname = path.replace(/(\/index)?\.html$|\/+$/, '') || '/';
      return Response.redirect(url, 308);
    }
    if (/^\/programs\/([a-z0-9_-]+|sitemap\.xml)$/.test(path)) {
      return secure(
        await fetch(origin + path + (path.endsWith('/sitemap.xml') ? url.search : ''), {
          method: request.method,
          redirect: 'manual',
        }),
      );
    }
    const negotiation = !path.includes('.') && !['/app', '/partners'].includes(path);
    if (negotiation && marked(request)) url.pathname = (path === '/' ? '/index' : path) + '.md';
    const asset = (url) => env.ASSETS.fetch(new Request(url, { method: request.method }));
    const response = await asset(url);
    if (response.status === 404) {
      const missing = await asset(new URL('/404', url));
      return secure(
        new Response(missing.body, {
          status: 404,
          headers: { 'Content-Type': 'text/html; charset=utf-8' },
        }),
      );
    }
    const result = secure(response);
    if (negotiation) result.headers.append('Vary', 'Accept');
    if (url.pathname.endsWith('.md'))
      result.headers.set('Content-Type', 'text/markdown; charset=utf-8');
    if (path.startsWith('/_astro/'))
      result.headers.set('Cache-Control', 'public, max-age=31536000, immutable');
    return result;
  },
};
