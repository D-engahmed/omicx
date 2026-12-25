import { useEffect } from 'react';
import { Link, useLocation } from 'react-router';
import { BrandSymbol } from '../brand';
import { Icon, type IconName } from '../icons';
import { PublicFooter, PublicHeader } from '../public-chrome';
import { WaveBackdrop } from '../waves';

const heroBullets = [
  'Multi-tenant Organization workspaces',
  'Client Businesses with validated IANA timezones',
  'Teams, Members, and role-scoped access',
  'Controlled Invitations and Supervisor assignments',
];

const heroEvidence: { icon: IconName; label: string }[] = [
  { icon: 'shield', label: 'Server-authoritative permissions' },
  { icon: 'lock', label: 'Revocable server sessions' },
  { icon: 'layers', label: 'Append-only audit history' },
  { icon: 'clock', label: 'Idle and absolute session expiry' },
];

const capabilities: { icon: IconName; title: string; body: string }[] = [
  {
    icon: 'shield',
    title: 'Verified identity',
    body: 'Email-confirmed accounts, secure password recovery, and server-managed sessions that can be revoked when access changes.',
  },
  {
    icon: 'building',
    title: 'Client structure',
    body: 'Create Client Businesses with valid IANA timezones and organize every Team under exactly one Client Business.',
  },
  {
    icon: 'users',
    title: 'Roles with boundaries',
    body: 'Owner, Administrator, Supervisor, and Support Agent access is derived on the server and enforced by the API and database.',
  },
  {
    icon: 'invitations',
    title: 'Controlled invitations',
    body: 'Invite members with role-specific scope, seven-day single-use links, resend and revoke controls, and clear acceptance states.',
  },
];

const workflow = [
  {
    step: '01',
    title: 'Create a verified account',
    body: 'Register with an email address and password, then confirm your address through a single-use verification link.',
  },
  {
    step: '02',
    title: 'Set up your BPO Organization',
    body: 'Name your organization once. OMICX creates it together with your active Owner Membership in a single transaction.',
  },
  {
    step: '03',
    title: 'Structure clients, Teams, and access',
    body: 'Add Client Businesses, build Teams, invite members with the right role and scope, and assign Supervisors where needed.',
  },
];

const roleRows = [
  {
    role: 'Owner',
    scope: 'Full organization access',
    detail:
      'Manages Client Businesses, Teams, Members, Invitations, and Supervisor assignments while preserving at least one active Owner.',
  },
  {
    role: 'Administrator',
    scope: 'Workspace management',
    detail:
      'Manages Client Businesses, Teams, Members, and Supervisor or Support Agent Invitations. Cannot edit Owners or Administrators.',
  },
  {
    role: 'Supervisor',
    scope: 'Assigned Client Businesses',
    detail:
      'Sees assigned Client Businesses and their Teams. Assignments stay separate from Team Membership.',
  },
  {
    role: 'Support agent',
    scope: 'Assigned Teams',
    detail:
      'Belongs to one or more Teams and sees the Teams and Team Memberships within that scope.',
  },
];

const availableToday = [
  'Email verification and password recovery',
  'Server-managed sessions with idle and absolute expiry',
  'BPO Organization creation with an initial Owner',
  'Client Businesses with timezone validation',
  'Teams and Team Membership history',
  'Member roles, suspension, and removal controls',
  'Scoped Invitations with resend and revoke',
  'Supervisor-to-Client-Business assignments',
  'Website Chat and direct Meta WhatsApp Cloud API connections',
  'Team-scoped inbox, replies, and WhatsApp delivery recovery',
];

const previewNavigation: { label: string; icon: IconName; active?: boolean }[] = [
  { label: 'Overview', icon: 'overview', active: true },
  { label: 'Client Businesses', icon: 'building' },
  { label: 'Teams', icon: 'teams' },
  { label: 'Members', icon: 'users' },
  { label: 'Invitations', icon: 'invitations' },
  { label: 'Supervisor assignments', icon: 'shield' },
];

const previewHighlights: { icon: IconName; label: string; value: string }[] = [
  { icon: 'shield', label: 'Account', value: 'Verified account' },
  { icon: 'users', label: 'Access', value: 'Role-aware access' },
  { icon: 'building', label: 'Workspace', value: 'Organization ready' },
  { icon: 'lock', label: 'Session', value: 'Protected' },
];

function WorkspacePreview() {
  return (
    <figure
      className="landing-preview"
      role="img"
      aria-label="Preview of the OMICX organization workspace showing Overview, Client Businesses, Teams, Members, Invitations, and Supervisor assignments"
    >
      <div className="landing-preview-window" aria-hidden="true">
        <div className="landing-preview-chrome">
          <span className="preview-dot" />
          <span className="preview-dot" />
          <span className="preview-dot" />
          <span className="preview-address">Organization workspace</span>
        </div>

        <div className="landing-preview-app">
          <div className="preview-sidebar">
            <div className="preview-brand">
              <BrandSymbol tone="reversed" decorative />
              <span>OMICX</span>
            </div>
            <div className="preview-nav">
              {previewNavigation.map((item) => (
                <span
                  className={item.active ? 'preview-nav-item is-active' : 'preview-nav-item'}
                  key={item.label}
                >
                  <Icon name={item.icon} size={14} />
                  {item.label}
                </span>
              ))}
            </div>
            <span className="preview-sidebar-foot">Organization workspace</span>
          </div>

          <div className="preview-main">
            <div className="preview-topbar">
              <div>
                <span className="preview-kicker">Workspace overview</span>
                <strong>Your BPO Organization</strong>
              </div>
              <span className="preview-avatar">O</span>
            </div>

            <div className="preview-content">
              <div className="preview-intro">
                <span className="preview-eyebrow">Organization workspace</span>
                <p className="preview-title">Structure and access, in one place.</p>
              </div>

              <div className="preview-highlights">
                {previewHighlights.map((item) => (
                  <div className="preview-highlight" key={item.label}>
                    <span className="preview-highlight-icon">
                      <Icon name={item.icon} size={15} />
                    </span>
                    <span className="preview-highlight-label">{item.label}</span>
                    <strong>{item.value}</strong>
                  </div>
                ))}
              </div>

              <div className="preview-structure">
                <div className="preview-structure-head">
                  <span>Workspace structure</span>
                  <span className="preview-chip">Implemented today</span>
                </div>
                <div className="preview-tree-row">
                  <span className="preview-tree-icon">
                    <Icon name="building" size={15} />
                  </span>
                  <div>
                    <strong>Client Businesses</strong>
                    <span>Validated IANA timezones</span>
                  </div>
                </div>
                <div className="preview-tree-branch" />
                <div className="preview-tree-row preview-tree-nested">
                  <span className="preview-tree-icon">
                    <Icon name="teams" size={15} />
                  </span>
                  <div>
                    <strong>Teams</strong>
                    <span>Each Team belongs to one Client Business</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div className="preview-callout preview-callout-top" aria-hidden="true">
        <span className="preview-callout-icon">
          <Icon name="shield" size={17} />
        </span>
        <div>
          <strong>Role-aware access</strong>
          <span>Checked by the server</span>
        </div>
      </div>
      <div className="preview-callout preview-callout-bottom" aria-hidden="true">
        <span className="preview-callout-icon">
          <Icon name="lock" size={17} />
        </span>
        <div>
          <strong>Session protected</strong>
          <span>Revocable server session</span>
        </div>
      </div>
    </figure>
  );
}

export function LandingPage() {
  const location = useLocation();

  useEffect(() => {
    if (!location.hash) {
      return;
    }
    const id = decodeURIComponent(location.hash.slice(1));
    window.requestAnimationFrame(() => {
      const target = document.getElementById(id);
      if (!target || typeof target.scrollIntoView !== 'function') {
        return;
      }
      const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
      target.scrollIntoView({ behavior: reduceMotion ? 'auto' : 'smooth', block: 'start' });
    });
  }, [location.hash]);

  return (
    <div className="public-page landing-page">
      <a className="skip-link" href="#main-content">
        Skip to main content
      </a>
      <PublicHeader current="home" />

      <main id="main-content">
        <section id="product" className="landing-hero" aria-labelledby="landing-title">
          <WaveBackdrop variant="light" className="landing-hero-waves" />

          <div className="landing-container landing-hero-grid">
            <div className="landing-hero-copy reveal">
              <p className="public-eyebrow">
                <span className="eyebrow-dot" aria-hidden="true" />
                Organization workspace for BPO teams
              </p>
              <h1 id="landing-title">
                Build. Manage. Grow. <span>with OMICX</span>
              </h1>
              <p className="landing-lede">
                The structured workspace for BPO organizations — bring verified accounts, Client
                Businesses, Teams, Members, Invitations, and Supervisor assignments into one
                access-controlled place.
              </p>

              <ul className="landing-check-list" aria-label="Core workspace foundations">
                {heroBullets.map((item) => (
                  <li key={item}>
                    <span className="landing-check-icon" aria-hidden="true">
                      <Icon name="check" size={14} />
                    </span>
                    <span>{item}</span>
                  </li>
                ))}
              </ul>

              <div className="landing-cta-row">
                <Link to="/register" className="button button-primary button-large">
                  Get started
                  <Icon name="arrow-right" size={18} />
                </Link>
                <Link to="/docs" className="button button-secondary button-large">
                  <Icon name="book" size={18} />
                  Documentation
                </Link>
              </div>
              <p className="landing-hero-note">
                Already have an account? <Link to="/login">Sign in</Link>
              </p>
            </div>

            <div className="landing-hero-panel reveal reveal-delay">
              <WorkspacePreview />
            </div>
          </div>

          <div className="landing-container landing-evidence-wrap">
            <div className="landing-evidence reveal">
              <p className="landing-evidence-label">Built on verifiable workspace foundations</p>
              <ul className="landing-evidence-list">
                {heroEvidence.map((item) => (
                  <li key={item.label}>
                    <Icon name={item.icon} size={17} />
                    <span>{item.label}</span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </section>

        <section id="capabilities" className="landing-section" aria-labelledby="capabilities-title">
          <div className="landing-container">
            <div className="section-heading">
              <p className="public-eyebrow">Workspace foundation</p>
              <h2 id="capabilities-title">Built for the access decisions you make every day.</h2>
              <p>
                Every part of the workspace is backed by server-side checks, explicit role rules,
                and transactional audit records.
              </p>
            </div>
            <div className="capability-grid">
              {capabilities.map((capability) => (
                <article className="capability-card" key={capability.title}>
                  <span className="capability-icon">
                    <Icon name={capability.icon} size={22} />
                  </span>
                  <h3>{capability.title}</h3>
                  <p>{capability.body}</p>
                </article>
              ))}
            </div>
          </div>
        </section>

        <section
          id="workflow"
          className="landing-section landing-section-tinted"
          aria-labelledby="workflow-title"
        >
          <div className="landing-container workflow-grid">
            <div className="section-heading section-heading-left">
              <p className="public-eyebrow">How it works</p>
              <h2 id="workflow-title">From verified account to organized workspace.</h2>
              <p>
                Start with identity, establish your Organization, then shape client structure and
                access in clear steps.
              </p>
            </div>
            <ol className="workflow-list">
              {workflow.map((item) => (
                <li key={item.step}>
                  <span className="workflow-step" aria-hidden="true">
                    {item.step}
                  </span>
                  <div>
                    <h3>{item.title}</h3>
                    <p>{item.body}</p>
                  </div>
                </li>
              ))}
            </ol>
          </div>
        </section>

        <section id="roles" className="landing-section" aria-labelledby="roles-title">
          <div className="landing-container roles-grid">
            <div className="section-heading section-heading-left">
              <p className="public-eyebrow">Roles and scope</p>
              <h2 id="roles-title">Access that is easy to explain and verify.</h2>
              <p>
                Roles define what Members can manage, while relational scope narrows what they can
                see. The server derives every permission; the dashboard simply reflects it.
              </p>
              <Link to="/docs" className="text-link">
                Read the access documentation
                <Icon name="arrow-right" size={16} />
              </Link>
            </div>
            <div className="role-list">
              {roleRows.map((item) => (
                <article className="role-row" key={item.role}>
                  <div className="role-row-header">
                    <h3>{item.role}</h3>
                    <span className="value-pill">{item.scope}</span>
                  </div>
                  <p>{item.detail}</p>
                </article>
              ))}
            </div>
          </div>
        </section>

        <section
          id="scope"
          className="landing-section landing-section-tinted"
          aria-labelledby="scope-title"
        >
          <div className="landing-container scope-grid">
            <div className="scope-card">
              <p className="public-eyebrow">Available today</p>
              <h2 id="scope-title">Real workspace capabilities, no placeholder features.</h2>
              <ul className="check-list">
                {availableToday.map((item) => (
                  <li key={item}>
                    <span className="check-icon" aria-hidden="true">
                      <Icon name="check" size={15} />
                    </span>
                    <span>{item}</span>
                  </li>
                ))}
              </ul>
            </div>
            <aside className="scope-boundary" aria-labelledby="boundary-title">
              <span className="scope-boundary-icon">
                <Icon name="lock" size={22} />
              </span>
              <h3 id="boundary-title">A clear current boundary</h3>
              <p>
                This build covers Website Chat, direct Meta WhatsApp Cloud API, and the operational
                inbox. Instagram, Messenger, email, SMS, voice, BSPs, templates, campaigns,
                analytics, billing, automation, and AI tools are not implemented.
              </p>
              <Link to="/docs" className="text-link">
                See full scope and limitations
                <Icon name="arrow-right" size={16} />
              </Link>
            </aside>
          </div>
        </section>

        <section className="landing-section landing-closing" aria-labelledby="closing-title">
          <div className="landing-container">
            <div className="closing-panel">
              <WaveBackdrop variant="light" className="closing-panel-waves" />
              <div className="closing-panel-copy">
                <p className="public-eyebrow">Start with structure</p>
                <h2 id="closing-title">Set up your BPO workspace on a secure foundation.</h2>
                <p>
                  Create a verified account, name your Organization, and start organizing Client
                  Businesses, Teams, and access.
                </p>
              </div>
              <div className="closing-actions">
                <Link to="/register" className="button button-primary button-large">
                  Get started
                  <Icon name="arrow-right" size={18} />
                </Link>
                <Link to="/login" className="button button-secondary button-large">
                  Sign in
                </Link>
              </div>
            </div>
          </div>
        </section>
      </main>

      <PublicFooter />
    </div>
  );
}
