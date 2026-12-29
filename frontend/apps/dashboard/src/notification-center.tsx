import { type NotificationResponse, Permission } from '@omicx/api-client';
import { useEffect, useRef, useState } from 'react';
import { Link } from 'react-router';
import { useAuth } from './auth';
import { Icon } from './icons';
import { useRealtime } from './realtime/RealtimeProvider';

const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

const NOTIFICATION_TITLES: Record<string, string> = {
  conversation_queue: 'Conversation waiting in queue',
  conversation_assigned: 'Conversation assigned',
  conversation_transferred: 'Conversation transferred',
  inbound_message: 'New inbound message',
  outbound_intervention: 'Outbound message needs attention',
  channel_health_failure: 'Channel health issue',
};

function isUuid(value: string): boolean {
  return UUID_PATTERN.test(value);
}

function metadataString(notification: NotificationResponse, key: string): string | null {
  const metadata: unknown = notification.metadata;
  if (typeof metadata !== 'object' || metadata === null || Array.isArray(metadata)) return null;
  const value = (metadata as Record<string, unknown>)[key];
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function notificationTitle(notification: NotificationResponse): string {
  return (
    NOTIFICATION_TITLES[notification.notification_type] ??
    notification.notification_type.replaceAll('_', ' ').replace(/^./, (char) => char.toUpperCase())
  );
}

function conversationTarget(notification: NotificationResponse): string | null {
  const metadataConversation = metadataString(notification, 'conversation_id');
  const candidate =
    metadataConversation ??
    (notification.entity_type === 'conversation' ? notification.entity_id : null);
  return candidate !== null && isUuid(candidate) ? `/inbox/${candidate}` : null;
}

function notificationTarget(
  notification: NotificationResponse,
  permissions: Permission[],
): string | null {
  if (notification.entity_type === 'conversation' || notification.entity_type === 'message') {
    return conversationTarget(notification);
  }
  if (notification.entity_type === 'channel_connection') {
    return permissions.includes(Permission.ViewChannels) ? '/channels' : null;
  }
  if (notification.entity_type === 'membership') {
    return permissions.includes(Permission.ViewMemberships) ? '/workspace/members' : null;
  }
  return null;
}

function formatTimestamp(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString();
}

function connectionLabel(status: ReturnType<typeof useRealtime>['status']): string {
  switch (status) {
    case 'live':
      return 'Live updates connected';
    case 'connecting':
      return 'Connecting to live updates…';
    case 'reconnecting':
      return 'Reconnecting to live updates…';
    case 'resyncing':
      return 'Synchronizing notifications…';
    case 'unavailable':
      return 'Live updates unavailable. Refresh to check for changes.';
    case 'unauthorized':
      return 'Your session changed. Sign in again to continue.';
    case 'authorization_changed':
      return 'Your access changed. Refreshing your workspace…';
    case 'disabled':
      return 'Live updates are inactive.';
  }
}

export function NotificationCenter() {
  const { state } = useAuth();
  const {
    status,
    notifications,
    unreadCount,
    notificationsLoading,
    notificationsError,
    actionError,
    pendingReadIds,
    markingAllRead,
    refreshNotifications,
    markNotificationRead,
    markAllNotificationsRead,
    clearNotificationActionError,
  } = useRealtime();
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const permissions = state.permissions;
  const badgeText = unreadCount > 99 ? '99+' : String(unreadCount);
  const hasUnread = unreadCount > 0;

  useEffect(() => {
    if (!open) return;
    function handlePointerDown(event: PointerEvent) {
      const target = event.target;
      if (target instanceof Node && containerRef.current?.contains(target)) return;
      setOpen(false);
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setOpen(false);
        triggerRef.current?.focus();
      }
    }
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open]);

  async function refresh() {
    clearNotificationActionError();
    await refreshNotifications().catch(() => undefined);
  }

  return (
    <div className="notification-center" ref={containerRef}>
      <button
        ref={triggerRef}
        className="notification-trigger"
        type="button"
        aria-label={hasUnread ? `Notifications, ${unreadCount} unread` : 'Notifications'}
        aria-expanded={open}
        aria-controls="notification-panel"
        aria-haspopup="dialog"
        onClick={() => setOpen((value) => !value)}
      >
        <Icon name="bell" size={20} />
        {hasUnread ? (
          <span className="notification-badge" aria-hidden="true">
            {badgeText}
          </span>
        ) : null}
      </button>

      {open ? (
        <section
          id="notification-panel"
          className="notification-panel"
          role="dialog"
          aria-labelledby="notification-panel-title"
        >
          <header className="notification-panel-head">
            <div>
              <p className="eyebrow">Your inbox updates</p>
              <h2 id="notification-panel-title">Notifications</h2>
            </div>
            <button
              className="button button-quiet notification-close"
              type="button"
              aria-label="Close notifications"
              onClick={() => {
                setOpen(false);
                triggerRef.current?.focus();
              }}
            >
              <Icon name="close" size={17} />
            </button>
          </header>

          <div className="notification-panel-tools">
            <span className="notification-connection" data-status={status} role="status">
              {connectionLabel(status)}
            </span>
            <div className="button-row">
              <button
                className="button button-secondary button-compact"
                type="button"
                onClick={() => void refresh()}
              >
                Refresh
              </button>
              <button
                className="button button-secondary button-compact"
                type="button"
                onClick={() => void markAllNotificationsRead()}
                disabled={!hasUnread || markingAllRead}
              >
                {markingAllRead ? 'Marking…' : 'Mark all read'}
              </button>
            </div>
          </div>

          {actionError !== null ? (
            <p className="notification-action-error" role="alert">
              {actionError}
            </p>
          ) : null}

          {notificationsLoading ? (
            <p className="empty-state notification-state" role="status">
              Loading notifications…
            </p>
          ) : notificationsError !== null ? (
            <div className="notification-error" role="alert">
              <p>{notificationsError}</p>
              <button
                className="button button-secondary"
                type="button"
                onClick={() => void refresh()}
              >
                Retry
              </button>
            </div>
          ) : notifications.length === 0 ? (
            <p className="empty-state notification-state">You&apos;re all caught up.</p>
          ) : (
            <ul className="notification-list">
              {notifications.map((notification) => {
                const title = notificationTitle(notification);
                const target = notificationTarget(notification, permissions);
                const pending = pendingReadIds.has(notification.id);
                const content = (
                  <>
                    <span className="notification-item-title">
                      {!notification.is_read ? (
                        <span className="notification-unread-dot" aria-hidden="true" />
                      ) : null}
                      <span>{title}</span>
                    </span>
                    <span className="notification-meta">
                      <time dateTime={notification.created_at}>
                        {formatTimestamp(notification.created_at)}
                      </time>
                      <span aria-hidden="true"> · </span>
                      <span>{notification.is_read ? 'Read' : 'Unread'}</span>
                    </span>
                  </>
                );
                return (
                  <li
                    key={notification.id}
                    className="notification-item"
                    data-unread={!notification.is_read}
                  >
                    <div className="notification-item-main">
                      {target !== null ? (
                        <Link
                          className="notification-link"
                          to={target}
                          onClick={() => {
                            if (!notification.is_read) void markNotificationRead(notification.id);
                            setOpen(false);
                          }}
                        >
                          {content}
                        </Link>
                      ) : (
                        <div className="notification-link notification-link-static">{content}</div>
                      )}
                    </div>
                    {!notification.is_read ? (
                      <button
                        className="button button-quiet button-compact"
                        type="button"
                        onClick={() => void markNotificationRead(notification.id)}
                        disabled={pending}
                        aria-label={`Mark ${title} as read`}
                      >
                        {pending ? 'Marking…' : 'Mark read'}
                      </button>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      ) : null}
    </div>
  );
}
