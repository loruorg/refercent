(() => {
  const script = document.currentScript;
  const api = new URL(script.dataset.api || script.src).origin;
  const query = new URLSearchParams(location.search);
  const code = query.get('ref') || query.get('via');
  const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
  const valid = (visit) =>
    visit &&
    uuid.test(visit.click_id) &&
    uuid.test(visit.visitor_id) &&
    /^[a-z0-9_-]{1,80}$/i.test(visit.code) &&
    Number.isInteger(visit.cookie_days) &&
    visit.cookie_days >= 1 &&
    visit.cookie_days <= 365;
  function prior() {
    try {
      const raw = document.cookie.split('; ').find((item) => item.startsWith('rc_ref='));
      if (!raw) return null;
      const saved = JSON.parse(decodeURIComponent(raw.slice(7)));
      return valid(saved) ? saved : null;
    } catch {
      return null;
    }
  }
  const saved = prior();
  function publish(visit) {
    window.Refercent = Object.freeze({
      clickId: visit?.click_id || null,
      code: visit?.code || null,
    });
    window.dispatchEvent(new CustomEvent('refercent:ready', { detail: window.Refercent }));
  }
  function store(visit) {
    if (!valid(visit)) return publish(saved);
    const encoded = encodeURIComponent(JSON.stringify(visit));
    try {
      document.cookie =
        'rc_ref=' +
        encoded +
        '; Path=/; Max-Age=' +
        visit.cookie_days * 86400 +
        '; SameSite=Lax' +
        (location.protocol === 'https:' ? '; Secure' : '');
    } catch {
      // The checkout can still read this page's click when storage is disabled.
    }
    publish(visit);
  }
  if (!code) return publish(saved);
  const handoff = {
    code,
    click_id: query.get('rc_click'),
    visitor_id: query.get('rc_visitor'),
    cookie_days: Number(query.get('rc_days')),
  };
  if (valid(handoff)) return store(handoff);
  fetch(api + '/api/track', {
    method: 'POST',
    credentials: 'omit',
    referrerPolicy: 'no-referrer',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ code, visitor_id: saved?.visitor_id, sub_id: query.get('sub_id') }),
  })
    .then((res) => (res.ok ? res.json() : null))
    .then(store)
    .catch(() => publish(saved));
})();
