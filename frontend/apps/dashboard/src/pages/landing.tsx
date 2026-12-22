import { Link } from 'react-router';
import { Icon, type IconName } from '../icons';
import { PublicFooter, PublicHeader } from '../public-chrome';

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
    icon: 'mail',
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
];

export function LandingPage() {
  return (
    <div className="public-page landing-page">
      <a className="skip-link" href="#main-content">
        Skip to main content
      </a>
      <PublicHeader current="home" />

      <main id="main-content">
        <section className="landing-hero" aria-labelledby="landing-title">
          <div className="landing-container landing-hero-grid">
            <div className="landing-hero-copy reveal">
              <p className="public-eyebrow">Organization workspace</p>
              <h1 id="landing-title">Clear access and structure for your BPO.</h1>
              <p className="landing-lede">
                OMICX brings verified accounts, server-managed sessions, Client Businesses, Teams,
                roles, invitations, and Supervisor assignments into one focused workspace.
              </p>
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
              <div className="structure-card">
                <div className="structure-card-top">
                  <span className="structure-pill">
                    <Icon name="building" size={15} />
                    Organization
                  </span>
                  <span className="structure-tag">Access model</span>
                </div>
                <div className="structure-row structure-row-primary">
                  <span className="structure-icon">
                    <Icon name="building" size={18} />
                  </span>
                  <div>
                    <strong>BPO Organization</strong>
                    <span>One workspace boundary for Members and client work.</span>
                  </div>
                </div>
                <div className="structure-connector" aria-hidden="true" />
                <div className="structure-row">
                  <span className="structure-icon">
                    <Icon name="layers" size={18} />
                  </span>
                  <div>
                    <strong>Client Businesses</strong>
                    <span>Client records with validated IANA timezones.</span>
                  </div>
                </div>
                <div className="structure-row structure-row-nested">
                  <span className="structure-icon">
                    <Icon name="teams" size={18} />
                  </span>
                  <div>
                    <strong>Teams</strong>
                    <span>Each Team belongs to exactly one Client Business.</span>
                  </div>
                </div>
                <div className="structure-footer">
                  <span className="structure-status">
                    <span className="status-dot" aria-hidden="true" />
                    Server-authoritative permissions
                  </span>
                  <span className="structure-status">
                    <span className="status-dot" aria-hidden="true" />
                    Append-only audit history
                  </span>
                </div>
              </div>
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

        <section className="landing-section" aria-labelledby="roles-title">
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
                OMICX is focused on identity and workspace access in this build. Inbox, messaging
                channels, WhatsApp, production Website Chat connectivity, analytics, billing,
                campaigns, automation, and AI tools are not implemented.
              </p>
              <Link to="/docs" className="text-link">
                See full scope and limitations
                <Icon name="arrow-right" size={16} />
              </Link>
            </aside>
          </div>
        </section>

        <section className="landing-section" aria-labelledby="closing-title">
          <div className="landing-container">
            <div className="closing-panel">
              <div>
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
