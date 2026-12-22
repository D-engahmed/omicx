import { useEffect, useState } from 'react';
import { Link } from 'react-router';
import { BrandLogo, BrandSymbol } from './brand';
import { Icon } from './icons';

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
          <Link
            to="/docs"
            className="public-nav-link"
            aria-current={current === 'docs' ? 'page' : undefined}
            onClick={closeMenu}
          >
            Documentation
          </Link>
          <span className="public-nav-divider" aria-hidden="true" />
          <Link to="/login" className="public-nav-link" onClick={closeMenu}>
            Sign in
          </Link>
          <Link to="/register" className="button button-primary public-nav-cta" onClick={closeMenu}>
            Get started
            <Icon name="arrow-right" size={16} />
          </Link>
        </nav>
      </div>
    </header>
  );
}

export function PublicFooter() {
  return (
    <footer className="public-footer">
      <div className="public-footer-inner">
        <div className="public-footer-brand">
          <Link to="/" className="public-footer-logo" aria-label="OMICX home">
            <BrandSymbol decorative />
            <span>OMICX</span>
          </Link>
          <p>Identity and workspace access for BPO teams.</p>
        </div>
        <nav className="public-footer-nav" aria-label="Footer navigation">
          <Link to="/docs">Documentation</Link>
          <Link to="/login">Sign in</Link>
          <Link to="/register">Create an account</Link>
        </nav>
        <p className="public-footer-note">Organization Workspace · Current implementation</p>
      </div>
    </footer>
  );
}
