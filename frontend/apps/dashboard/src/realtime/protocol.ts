export interface StaffRealtimeEvent {
  event_id: string;
  organization_id: string;
  sequence: number;
  event_type: string;
  entity_type: string;
  entity_id: string;
  entity_version: number | null;
  payload: Record<string, unknown>;
  created_at: string;
}

export interface StaffSyncFrame {
  type: 'sync';
  events: StaffRealtimeEvent[];
  high_watermark: number;
  has_more: boolean;
  resync_required: boolean;
}

export interface StaffErrorFrame {
  type: 'error';
  code: string;
  message: string;
}

export type StaffServerFrame = StaffSyncFrame | StaffErrorFrame;

export interface RealtimeInvalidation {
  notifications: boolean;
  inbox: boolean;
  conversationIds: string[];
}

const NOTIFICATION_EVENT_TYPES = new Set([
  'conversation_queue',
  'conversation_assigned',
  'conversation_transferred',
  'inbound_message',
  'outbound_intervention',
  'channel_health_failure',
  'notifications_updated',
  'notifications_read_all',
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isNonNegativeSafeInteger(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function parseEvent(value: unknown): StaffRealtimeEvent | null {
  if (!isRecord(value)) return null;
  if (
    typeof value.event_id !== 'string' ||
    typeof value.organization_id !== 'string' ||
    !isNonNegativeSafeInteger(value.sequence) ||
    typeof value.event_type !== 'string' ||
    typeof value.entity_type !== 'string' ||
    typeof value.entity_id !== 'string' ||
    typeof value.created_at !== 'string' ||
    !isRecord(value.payload)
  ) {
    return null;
  }
  const entityVersion = value.entity_version;
  if (
    entityVersion !== undefined &&
    entityVersion !== null &&
    !Number.isSafeInteger(entityVersion)
  ) {
    return null;
  }
  return {
    event_id: value.event_id,
    organization_id: value.organization_id,
    sequence: value.sequence,
    event_type: value.event_type,
    entity_type: value.entity_type,
    entity_id: value.entity_id,
    entity_version: typeof entityVersion === 'number' ? entityVersion : null,
    payload: value.payload,
    created_at: value.created_at,
  };
}

export function parseStaffServerFrameText(text: string): StaffServerFrame | null {
  let decoded: unknown;
  try {
    decoded = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isRecord(decoded) || typeof decoded.type !== 'string') return null;

  if (decoded.type === 'error') {
    if (typeof decoded.code !== 'string' || typeof decoded.message !== 'string') return null;
    return { type: 'error', code: decoded.code, message: decoded.message };
  }

  if (decoded.type !== 'sync') return null;
  if (
    !Array.isArray(decoded.events) ||
    !isNonNegativeSafeInteger(decoded.high_watermark) ||
    typeof decoded.has_more !== 'boolean' ||
    typeof decoded.resync_required !== 'boolean'
  ) {
    return null;
  }

  const events: StaffRealtimeEvent[] = [];
  for (const rawEvent of decoded.events) {
    const event = parseEvent(rawEvent);
    if (event === null) return null;
    events.push(event);
  }

  return {
    type: 'sync',
    events,
    high_watermark: decoded.high_watermark,
    has_more: decoded.has_more,
    resync_required: decoded.resync_required,
  };
}

export function validateContiguousEvents(
  events: StaffRealtimeEvent[],
  cursor: number,
): { ok: true; cursor: number } | { ok: false; reason: 'gap' | 'out_of_order' } {
  let expected = cursor;
  for (const event of events) {
    if (event.sequence <= expected) {
      return { ok: false, reason: 'out_of_order' };
    }
    if (event.sequence !== expected + 1) {
      return { ok: false, reason: 'gap' };
    }
    expected = event.sequence;
  }
  return { ok: true, cursor: expected };
}

function readString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null;
}

export function invalidationForEvents(events: StaffRealtimeEvent[]): RealtimeInvalidation {
  let notifications = false;
  let inbox = false;
  const conversationIds = new Set<string>();

  for (const event of events) {
    const payload = event.payload;
    if (
      event.entity_type === 'notification' ||
      event.event_type.startsWith('notification') ||
      NOTIFICATION_EVENT_TYPES.has(event.event_type) ||
      readString(payload.notification_id) !== null
    ) {
      notifications = true;
    }

    const conversationFromPayload = readString(payload.conversation_id);
    const conversationFromEntity = event.entity_type === 'conversation' ? event.entity_id : null;
    const conversationId = conversationFromPayload ?? conversationFromEntity;
    if (conversationId !== null) {
      conversationIds.add(conversationId);
    }

    if (
      event.entity_type === 'conversation' ||
      event.entity_type === 'message' ||
      event.event_type.startsWith('conversation_') ||
      event.event_type.startsWith('message_')
    ) {
      inbox = true;
    }
  }

  return {
    notifications,
    inbox,
    conversationIds: [...conversationIds],
  };
}

export function mergeInvalidations(
  current: RealtimeInvalidation | null,
  next: RealtimeInvalidation,
): RealtimeInvalidation {
  if (current === null) {
    return {
      notifications: next.notifications,
      inbox: next.inbox,
      conversationIds: [...new Set(next.conversationIds)],
    };
  }
  return {
    notifications: current.notifications || next.notifications,
    inbox: current.inbox || next.inbox,
    conversationIds: [...new Set([...current.conversationIds, ...next.conversationIds])],
  };
}
