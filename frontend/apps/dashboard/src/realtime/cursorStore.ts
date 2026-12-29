const DATABASE_NAME = 'omicx-dashboard-realtime';
const DATABASE_VERSION = 1;
const STORE_NAME = 'cursors';
const FALLBACK_PREFIX = 'omicx:realtime-cursor:';
const TAB_ID_KEY = 'omicx:realtime-tab-id';
const OPEN_TIMEOUT_MS = 1500;

const memoryCursors = new Map<string, number>();
let memoryTabId: string | null = null;

function isValidCursor(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function fallbackStorageKey(key: string): string {
  return `${FALLBACK_PREFIX}${key}`;
}

function readFallbackCursor(key: string): number | null {
  try {
    const raw = window.localStorage.getItem(fallbackStorageKey(key));
    if (raw === null) return memoryCursors.get(key) ?? null;
    const parsed = Number(raw);
    if (isValidCursor(parsed)) return parsed;
  } catch {
    // Storage can be unavailable in privacy modes; keep a bounded in-memory fallback.
  }
  return memoryCursors.get(key) ?? null;
}

function writeFallbackCursor(key: string, cursor: number): boolean {
  memoryCursors.set(key, cursor);
  try {
    window.localStorage.setItem(fallbackStorageKey(key), String(cursor));
    return true;
  } catch {
    return false;
  }
}

function openCursorDatabase(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') return Promise.resolve(null);
  return new Promise((resolve) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    function finish(value: IDBDatabase | null) {
      if (settled) return;
      settled = true;
      if (timer !== undefined) clearTimeout(timer);
      resolve(value);
    }

    let request: IDBOpenDBRequest;
    try {
      request = indexedDB.open(DATABASE_NAME, DATABASE_VERSION);
    } catch {
      resolve(null);
      return;
    }

    timer = setTimeout(() => finish(null), OPEN_TIMEOUT_MS);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(STORE_NAME)) {
        database.createObjectStore(STORE_NAME);
      }
    };
    request.onsuccess = () => finish(request.result);
    request.onerror = () => finish(null);
    request.onblocked = () => finish(null);
  });
}

export async function loadRealtimeCursor(key: string): Promise<number | null> {
  const database = await openCursorDatabase();
  if (database === null) return readFallbackCursor(key);

  try {
    const value = await new Promise<unknown>((resolve, reject) => {
      const transaction = database.transaction(STORE_NAME, 'readonly');
      const request = transaction.objectStore(STORE_NAME).get(key);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
      transaction.onabort = () => reject(transaction.error);
    });
    database.close();
    if (isValidCursor(value)) return value;
    return readFallbackCursor(key);
  } catch {
    database.close();
    return readFallbackCursor(key);
  }
}

export async function saveRealtimeCursor(key: string, cursor: number): Promise<boolean> {
  if (!isValidCursor(cursor)) return false;
  memoryCursors.set(key, cursor);
  const database = await openCursorDatabase();
  if (database === null) return writeFallbackCursor(key, cursor);

  try {
    const saved = await new Promise<boolean>((resolve) => {
      const transaction = database.transaction(STORE_NAME, 'readwrite');
      transaction.objectStore(STORE_NAME).put(cursor, key);
      transaction.oncomplete = () => resolve(true);
      transaction.onerror = () => resolve(false);
      transaction.onabort = () => resolve(false);
    });
    database.close();
    if (saved) return true;
  } catch {
    database.close();
  }
  return writeFallbackCursor(key, cursor);
}

export function getOrCreateTabId(): string {
  try {
    const existing = window.sessionStorage.getItem(TAB_ID_KEY);
    if (existing !== null && existing.length > 0) return existing;
    const generated =
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
    window.sessionStorage.setItem(TAB_ID_KEY, generated);
    return generated;
  } catch {
    memoryTabId ??= `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
    return memoryTabId;
  }
}
