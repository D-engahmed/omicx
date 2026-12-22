import { useEffect, useState } from 'react';
import { Link } from 'react-router';
import { BrandLogo } from './brand';
import { Icon } from './icons';
import { WaveBackdrop } from './waves';

const publicLinks = [
  { to: '/#product', label: 'Product', section: 'home' },
  { to: '/#capabilities', label: 'Capabilities', section: 'capabilities' },
  { to: '/#roles', label: 'Roles', section: 'roles' },
] as const;

export function PublicHeader({ current }: { current: 'home' | 'docs' }) {
  const [menuOpen, setMenuOpen] = useState(false);

  useEffect(() => {
    if (!menuOpen) {
      return;
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setMenuOpen(false);
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [menuOpen]);

  function closeMenu() {
    setMenuOpen(false);
  }

  return (
    <header className="public-header">
      <div className="public-header-inner">
        <Link to="/" className="public-brand" aria-label="OMICX home" onClick={closeMenu}>
          <BrandLogo decorative />
        </Link>

        <button
          className="public-menu-toggle"
          type="button"
          aria-expanded={menuOpen}
          aria-controls="public-primary-navigation"
          aria-label={menuOpen ? 'Close navigation menu' : 'Open navigation menu'}
          onClick={() => setMenuOpen((open) => !open)}
        >
          <Icon name={menuOpen ? 'close' : 'menu'} size={22} />
        </button>

        <nav
          id="public-primary-navigation"
          className="public-nav"
          aria-label="Primary navigation"
          data-open={menuOpen}
        >
          <div className="public-nav-links">
            {publicLinks.map((link) => (
              <Link
                key={link.to}
                to={link.to}
                className="public-nav-link"
                aria-current={current === 'home' && link.section === 'home' ? 'page' : undefined}
                onClick={closeMenu}
              >
                {link.label}
              </Link>
            ))}
            <Link
              to="/docs"
              className="public-nav-link"
              aria-current={current === 'docs' ? 'page' : undefined}
              onClick={closeMenu}
            >
              Documentation
            </Link>
          </div>

          <span className="public-nav-divider" aria-hidden="true" />

          <div className="public-nav-actions">
            <Link to="/login" className="public-nav-link public-nav-signin" onClick={closeMenu}>
              Sign in
            </Link>
            <Link
              to="/register"
              className="button button-primary public-nav-cta"
              onClick={closeMenu}
            >
              Get started
              <Icon name="arrow-right" size={16} />
            </Link>
          </div>
        </nav>
      </div>
    </header>
  );
}

export function PublicFooter() {
  return (
    <footer className="public-footer">
      <WaveBackdrop variant="dark" className="public-footer-waves" />
      <div className="public-footer-inner">
        <div className="public-footer-brand">
          <Link to="/" className="brand brand-on-dark public-footer-logo" aria-label="OMICX home">
            <BrandLogo tone="reversed" decorative />
          </Link>
          <p>Verified identity and structured access for BPO organizations.</p>
        </div>

        <nav className="public-footer-nav" aria-label="Footer navigation">
          <div className="public-footer-col">
            <span className="public-footer-heading">Platform</span>
            <Link to="/#product">Overview</Link>
            <Link to="/#capabilities">Capabilities</Link>
            <Link to="/#roles">Roles and scope</Link>
          </div>
          <div className="public-footer-col">
            <span className="public-footer-heading">Resources</span>
            <Link to="/docs">Documentation</Link>
            <a href="/api/v1/openapi.json" target="_blank" rel="noreferrer">
              API contract
            </a>
          </div>
          <div className="public-footer-col">
            <span className="public-footer-heading">Account</span>
            <Link to="/login">Sign in</Link>
            <Link to="/register">Create an account</Link>
          </div>
        </nav>

        <div className="public-footer-bottom">
          <p>© 2026 OMICX. Organization workspace.</p>
          <p className="public-footer-note">
            Current implementation · Identity and workspace access
          </p>
        </div>
      </div>
    </footer>
  );
}
