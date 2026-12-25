export const BRIDGE_PROTOCOL = 'omicx-website-chat-bridge-v1';
export const VISITOR_TOKEN_HEADER = 'X-OMICX-Visitor-Token';
export const HOST_ORIGIN_HEADER = 'X-OMICX-Host-Origin';

const VISITOR_TOKEN_PATTERN = /^[A-Za-z0-9_-]{43}$/;
const PUBLIC_ID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export interface ValidatedBridgeResponse {
  hostOrigin: string;
  token: string | null;
}

export function isValidPublicId(value: string): boolean {
  return PUBLIC_ID_PATTERN.test(value);
}

export function isValidVisitorToken(value: string): boolean {
  return VISITOR_TOKEN_PATTERN.test(value);
}

export function parseExplicitOrigin(value: string): string | null {
  const candidate = value.trim();
  if (candidate === '' || candidate.length > 255 || candidate.includes('*')) return null;
  try {
    const parsed = new URL(candidate);
    if (parsed.username !== '' || parsed.password !== '') return null;
    if (parsed.pathname !== '/' || parsed.search !== '' || parsed.hash !== '') return null;
    const origin = parsed.origin;
    if (!origin.startsWith('https://')) return null;
    return origin;
  } catch {
    return null;
  }
}

/**
 * Validates a first-party storage bridge response. The host page is the only
 * source allowed to answer, the message protocol/public connection/request must
 * match, the reported host origin must equal the actual top-level origin, and
 * the returned opaque token must have the server's exact token shape.
 */
export function validateBridgeResponse(
  data: unknown,
  expected: {
    publicId: string;
    requestId: string;
    eventOrigin: string;
    eventSource: MessageEventSource | null;
    parentSource: Window | null;
  },
): ValidatedBridgeResponse | null {
  if (expected.parentSource === null || expected.eventSource !== expected.parentSource) {
    return null;
  }
  if (!data || typeof data !== 'object') return null;
  const message = data as Record<string, unknown>;
  if (message.protocol !== BRIDGE_PROTOCOL) return null;
  if (message.type !== 'visitor-token-response') return null;
  if (message.public_id !== expected.publicId) return null;
  if (message.request_id !== expected.requestId) return null;
  if (typeof message.host_origin !== 'string') return null;
  const hostOrigin = parseExplicitOrigin(message.host_origin);
  if (hostOrigin === null || hostOrigin !== message.host_origin) return null;
  if (hostOrigin !== expected.eventOrigin) return null;
  let token: string | null = null;
  if (message.token !== null && message.token !== undefined) {
    if (typeof message.token !== 'string' || !isValidVisitorToken(message.token)) return null;
    token = message.token;
  }
  return { hostOrigin, token };
}

function newRequestId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `req-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

export class BridgeClient {
  private readonly publicId: string;
  private readonly requestId = newRequestId();

  constructor(publicId: string) {
    this.publicId = publicId;
  }

  requestToken(timeoutMs = 1800): Promise<ValidatedBridgeResponse> {
    if (window.parent === window) {
      return Promise.reject(new Error('bridge_unavailable'));
    }
    return new Promise((resolve, reject) => {
      let settled = false;
      const finish = (callback: () => void) => {
        if (settled) return;
        settled = true;
        window.removeEventListener('message', handleMessage);
        window.clearTimeout(timer);
        callback();
      };
      const handleMessage = (event: MessageEvent) => {
        if (event.origin === window.location.origin) return;
        const validated = validateBridgeResponse(event.data, {
          publicId: this.publicId,
          requestId: this.requestId,
          eventOrigin: event.origin,
          eventSource: event.source,
          parentSource: window.parent,
        });
        if (validated === null) return;
        finish(() => resolve(validated));
      };
      const timer = window.setTimeout(
        () => finish(() => reject(new Error('bridge_timeout'))),
        timeoutMs,
      );
      window.addEventListener('message', handleMessage);
      window.parent.postMessage(
        {
          protocol: BRIDGE_PROTOCOL,
          type: 'visitor-token-request',
          public_id: this.publicId,
          request_id: this.requestId,
        },
        '*',
      );
    });
  }

  setToken(hostOrigin: string, token: string) {
    if (!isValidVisitorToken(token)) return;
    window.parent.postMessage(
      {
        protocol: BRIDGE_PROTOCOL,
        type: 'visitor-token-set',
        public_id: this.publicId,
        request_id: newRequestId(),
        token,
      },
      hostOrigin,
    );
  }

  clearToken(hostOrigin: string) {
    window.parent.postMessage(
      {
        protocol: BRIDGE_PROTOCOL,
        type: 'visitor-token-clear',
        public_id: this.publicId,
        request_id: newRequestId(),
      },
      hostOrigin,
    );
  }
}
