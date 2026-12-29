import { cleanup, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { installFetch, OWNER_ME, renderRoute, unauthorized } from './test/workspace';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('Public landing page', () => {
  it('renders an anonymous product landing page with real CTA destinations', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/');

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Build. Manage. Grow. with OMICX',
      }),
    ).toBeInTheDocument();

    const getStartedLinks = screen.getAllByRole('link', { name: /Get started/ });
    expect(getStartedLinks.length).toBeGreaterThan(0);
    for (const link of getStartedLinks) {
      expect(link).toHaveAttribute('href', '/register');
    }

    const signInLinks = screen.getAllByRole('link', { name: 'Sign in' });
    expect(signInLinks.length).toBeGreaterThan(0);
    for (const link of signInLinks) {
      expect(link).toHaveAttribute('href', '/login');
    }

    const docsLinks = screen.getAllByRole('link', { name: 'Documentation' });
    expect(docsLinks.length).toBeGreaterThan(0);
    for (const link of docsLinks) {
      expect(link).toHaveAttribute('href', '/docs');
    }

    expect(document.querySelector('main h1')).toHaveTextContent('Build. Manage. Grow. with OMICX');
    const heroWaves = document.querySelector('.landing-hero .wave-backdrop');
    expect(heroWaves).toHaveAttribute('aria-hidden', 'true');
    expect(heroWaves?.querySelectorAll('.wave-layer').length).toBe(4);
    expect(screen.getByText(/not implemented/)).toBeInTheDocument();
    expect(screen.queryByText(/\b\d{1,3}%\b/)).not.toBeInTheDocument();
  });

  it('keeps authenticated redirects from the public root', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return OWNER_ME;
      }
      if (request.path === '/api/v1/notifications?limit=50') {
        return { status: 200, body: { notifications: [], unread_count: 0 } };
      }
      return undefined;
    });

    renderRoute('/');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign out' })).toBeInTheDocument();
  });

  it('opens and closes the responsive public navigation', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/');
    const menuButton = await screen.findByRole('button', { name: 'Open navigation menu' });
    expect(menuButton).toHaveAttribute('aria-expanded', 'false');
    expect(document.getElementById('public-primary-navigation')).toHaveAttribute(
      'data-open',
      'false',
    );

    fireEvent.click(menuButton);
    expect(screen.getByRole('button', { name: 'Close navigation menu' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(document.getElementById('public-primary-navigation')).toHaveAttribute(
      'data-open',
      'true',
    );
  });
});

describe('Public documentation', () => {
  it('filters sections through search and shows an explicit empty state', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/docs');

    expect(await screen.findByRole('heading', { level: 1, name: 'Overview' })).toBeInTheDocument();
    const search = screen.getByLabelText('Search documentation');
    expect(search).toHaveAttribute('type', 'search');

    fireEvent.change(search, { target: { value: 'pg_timezone_names' } });
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Client Businesses' }),
    ).toBeInTheDocument();
    const nav = screen.getByRole('navigation', { name: 'Documentation navigation' });
    expect(within(nav).getByRole('button', { name: /Client Businesses/ })).toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'definitely-not-a-doc-topic' } });
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'No documentation matches your search',
      }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole('button', { name: 'Clear search' })[0]);
    expect(await screen.findByRole('heading', { level: 1, name: 'Overview' })).toBeInTheDocument();
  });

  it('navigates between sections and toggles the mobile section navigation', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/docs');
    await screen.findByRole('heading', { level: 1, name: 'Overview' });

    const navToggle = screen.getByRole('button', { name: 'Documentation navigation' });
    expect(navToggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(navToggle);
    expect(navToggle).toHaveAttribute('aria-expanded', 'true');
    expect(document.getElementById('docs-navigation')).toHaveAttribute('data-open', 'true');

    fireEvent.click(screen.getByRole('button', { name: /Invitations/ }));
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Invitations' }),
    ).toBeInTheDocument();
    expect(navToggle).toHaveAttribute('aria-expanded', 'false');
  });
});

describe('Workspace responsive navigation', () => {
  it('toggles the sidebar navigation with accessible state', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return OWNER_ME;
      }
      return undefined;
    });

    renderRoute('/dashboard');
    await screen.findByRole('heading', { level: 1, name: 'Northwind Support' });

    const shell = document.querySelector('.workspace-shell');
    expect(shell).toHaveAttribute('data-nav-open', 'false');
    const openButton = screen.getByRole('button', { name: 'Open navigation menu' });
    expect(openButton).toHaveAttribute('aria-controls', 'workspace-sidebar');
    fireEvent.click(openButton);
    expect(screen.getByRole('button', { name: 'Close navigation menu' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(shell).toHaveAttribute('data-nav-open', 'true');

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(shell).toHaveAttribute('data-nav-open', 'false');
  });
});
