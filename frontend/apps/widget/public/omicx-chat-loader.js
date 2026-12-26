(() => {
  var PROTOCOL = 'omicx-website-chat-bridge-v1';
  var PUBLIC_ID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
  var TOKEN_PATTERN = /^[A-Za-z0-9_-]{43}$/;

  var currentScript = document.currentScript;
  if (!currentScript) return;

  var publicId = (currentScript.getAttribute('data-public-id') || '').trim();
  var widgetOriginRaw = (currentScript.getAttribute('data-widget-origin') || '').trim();
  if (!PUBLIC_ID_PATTERN.test(publicId)) {
    console.warn('OMICX Website Chat loader: data-public-id must be a UUID.');
    return;
  }

  var widgetUrl;
  try {
    widgetUrl = new URL(widgetOriginRaw);
  } catch (_error) {
    console.warn('OMICX Website Chat loader: data-widget-origin must be an absolute origin.');
    return;
  }
  var localHttp =
    widgetUrl.protocol === 'http:' &&
    (widgetUrl.hostname === 'localhost' || widgetUrl.hostname === '127.0.0.1');
  if (
    (widgetUrl.protocol !== 'https:' && !localHttp) ||
    widgetUrl.origin !== widgetOriginRaw.replace(/\/$/, '') ||
    widgetUrl.username !== '' ||
    widgetUrl.password !== ''
  ) {
    console.warn('OMICX Website Chat loader: data-widget-origin must be an HTTPS origin.');
    return;
  }
  var widgetOrigin = widgetUrl.origin;
  var storageKey = `omicx:visitor:${publicId}`;
  var memoryToken = null;

  function readToken() {
    try {
      const stored = window.localStorage.getItem(storageKey);
      if (stored && TOKEN_PATTERN.test(stored)) {
        memoryToken = stored;
        return stored;
      }
    } catch (_error) {
      // Storage can be unavailable in privacy-restricted browsers; the in-memory
      // fallback keeps continuity for this tab while the server remains authoritative.
    }
    return memoryToken;
  }

  function writeToken(token) {
    memoryToken = token;
    try {
      if (token === null) window.localStorage.removeItem(storageKey);
      else window.localStorage.setItem(storageKey, token);
    } catch (_error) {
      // See readToken.
    }
  }

  function ensureFrame() {
    if (document.getElementById('omicx-website-chat-frame')) return;
    if (!document.getElementById('omicx-website-chat-style')) {
      const style = document.createElement('style');
      style.id = 'omicx-website-chat-style';
      style.textContent =
        '#omicx-website-chat-frame{position:fixed;inset-block-end:1rem;inset-inline-end:1rem;' +
        'width:min(400px,calc(100vw - 2rem));height:min(640px,calc(100vh - 2rem));border:0;' +
        'border-radius:1.15rem;box-shadow:0 24px 56px -28px rgba(23,43,77,.45);' +
        'background:#fff;z-index:2147483000;color-scheme:light;}' +
        '@media (max-width:420px){#omicx-website-chat-frame{inset:0;width:100vw;height:100vh;' +
        'border-radius:0;}}';
      document.head.appendChild(style);
    }
    var frame = document.createElement('iframe');
    frame.id = 'omicx-website-chat-frame';
    frame.title = 'Website Chat';
    frame.src = `${widgetOrigin}/?public_id=${encodeURIComponent(publicId)}`;
    frame.setAttribute('allow', 'clipboard-write');
    frame.setAttribute('referrerpolicy', 'strict-origin-when-cross-origin');
    document.body.appendChild(frame);
    return frame;
  }

  var frame = ensureFrame();
  if (!frame) return;

  function isValidToken(value) {
    return typeof value === 'string' && TOKEN_PATTERN.test(value);
  }

  function respond(payload) {
    if (!frame.contentWindow) return;
    frame.contentWindow.postMessage(payload, widgetOrigin);
  }

  window.addEventListener('message', (event) => {
    if (event.origin !== widgetOrigin) return;
    if (event.source !== frame.contentWindow) return;
    var data = event.data;
    if (!data || typeof data !== 'object') return;
    if (data.protocol !== PROTOCOL) return;
    if (data.public_id !== publicId) return;
    if (typeof data.request_id !== 'string' || data.request_id.length === 0) return;
    if (data.request_id.length > 128) return;

    if (data.type === 'visitor-token-request') {
      respond({
        protocol: PROTOCOL,
        type: 'visitor-token-response',
        public_id: publicId,
        request_id: data.request_id,
        host_origin: window.location.origin,
        token: readToken(),
      });
      return;
    }
    if (data.type === 'visitor-token-set') {
      if (!isValidToken(data.token)) return;
      writeToken(data.token);
      respond({
        protocol: PROTOCOL,
        type: 'visitor-token-ack',
        public_id: publicId,
        request_id: data.request_id,
        stored: true,
      });
      return;
    }
    if (data.type === 'visitor-token-clear') {
      writeToken(null);
      respond({
        protocol: PROTOCOL,
        type: 'visitor-token-ack',
        public_id: publicId,
        request_id: data.request_id,
        stored: true,
      });
    }
  });
})();
