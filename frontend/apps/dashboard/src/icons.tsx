import type { ReactNode } from 'react';

export type IconName =
  | 'arrow-right'
  | 'bell'
  | 'book'
  | 'building'
  | 'check'
  | 'clock'
  | 'close'
  | 'invitations'
  | 'layers'
  | 'lock'
  | 'mail'
  | 'menu'
  | 'operations'
  | 'overview'
  | 'search'
  | 'shield'
  | 'teams'
  | 'users';

const paths: Record<IconName, ReactNode> = {
  'arrow-right': <path d="M5 12h14m-5-5 5 5-5 5" />,
  bell: (
    <>
      <path d="M18 8.5a6 6 0 0 0-12 0c0 6-2.5 7.5-2.5 7.5h17S18 14.5 18 8.5Z" />
      <path d="M13.8 19.5a2 2 0 0 1-3.6 0" />
    </>
  ),
  book: (
    <>
      <path d="M4.5 5.5A2.5 2.5 0 0 1 7 3h12.5v15.5H7a2.5 2.5 0 0 0-2.5 2.5Z" />
      <path d="M4.5 21V5.5M8.5 7.5h7M8.5 11h7" />
    </>
  ),
  building: (
    <>
      <path d="M4.5 20V6.8c0-.7.6-1.3 1.3-1.3h8.4c.7 0 1.3.6 1.3 1.3V20M15.5 10.5h2.7c.7 0 1.3.6 1.3 1.3V20M3 20h18" />
      <path d="M8 9h1.2M11.5 9H13M8 12.5h1.2M11.5 12.5H13M8 16h1.2M11.5 16H13" />
    </>
  ),
  check: <path d="m5 12.5 4.2 4.2L19 7" />,
  clock: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 1.8" />
    </>
  ),
  close: <path d="m6 6 12 12M18 6 6 18" />,
  invitations: (
    <>
      <rect x="3.5" y="5.5" width="17" height="13" rx="2" />
      <path d="m4.5 7 7.5 5.5L19.5 7" />
    </>
  ),
  layers: (
    <>
      <path d="m12 3.5 8.5 4.5-8.5 4.5L3.5 8Z" />
      <path d="m4 12 8 4.3 8-4.3M4 16l8 4.3 8-4.3" />
    </>
  ),
  lock: (
    <>
      <rect x="5" y="10.5" width="14" height="10" rx="2" />
      <path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5M12 14.5v2.5" />
    </>
  ),
  mail: (
    <>
      <rect x="3.5" y="5.5" width="17" height="13" rx="2" />
      <path d="m4.5 7 7.5 5.5L19.5 7" />
    </>
  ),
  menu: <path d="M4 7h16M4 12h16M4 17h16" />,
  operations: (
    <>
      <path d="M4 19V5M4 19h16" />
      <path d="M8 16v-4M12 16V8M16 16v-7" />
    </>
  ),
  overview: (
    <>
      <rect x="3.5" y="3.5" width="7" height="7" rx="1.5" />
      <rect x="13.5" y="3.5" width="7" height="7" rx="1.5" />
      <rect x="3.5" y="13.5" width="7" height="7" rx="1.5" />
      <rect x="13.5" y="13.5" width="7" height="7" rx="1.5" />
    </>
  ),
  search: (
    <>
      <circle cx="10.8" cy="10.8" r="6.3" />
      <path d="m15.5 15.5 4.2 4.2" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3.5 19 6v5.2c0 4.4-2.9 7.7-7 9.3-4.1-1.6-7-4.9-7-9.3V6l7-2.5Z" />
      <path d="m8.8 12.2 2.2 2.2 4.2-4.4" />
    </>
  ),
  teams: (
    <>
      <circle cx="9" cy="8.5" r="3" />
      <path d="M3.5 19c.5-3 2.6-4.8 5.5-4.8s5 1.8 5.5 4.8" />
      <circle cx="16.5" cy="9.5" r="2.3" />
      <path d="M16 14.4c2.3.1 3.9 1.5 4.5 4.1" />
    </>
  ),
  users: (
    <>
      <circle cx="9" cy="8.5" r="3" />
      <path d="M3.5 19c.5-3 2.6-4.8 5.5-4.8s5 1.8 5.5 4.8" />
      <path d="M15.5 5.8a2.8 2.8 0 0 1 0 5.4M17.2 14.8c1.8.5 2.9 1.8 3.3 4.2" />
    </>
  ),
};

export function Icon({
  name,
  size = 20,
  className,
}: {
  name: IconName;
  size?: number;
  className?: string;
}) {
  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {paths[name]}
    </svg>
  );
}
