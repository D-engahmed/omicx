import { useEffect, useMemo, useRef, useState } from 'react';
import { Link } from 'react-router';
import { DOC_SECTIONS, type DocBlock, type DocSection, filterDocSections } from '../docs-content';
import { Icon } from '../icons';
import { PublicFooter, PublicHeader } from '../public-chrome';
import { WaveBackdrop } from '../waves';

function renderDocBlock(block: DocBlock, index: number) {
  switch (block.type) {
    case 'p':
      return <p key={index}>{block.text}</p>;
    case 'h3':
      return <h3 key={index}>{block.text}</h3>;
    case 'list':
      return (
        <ul key={index} className="docs-list">
          {block.items.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      );
    case 'table':
      return (
        <div className="docs-table-wrap" key={index}>
          <table className="docs-table">
            <thead>
              <tr>
                {block.columns.map((column) => (
                  <th key={column} scope="col">
                    {column}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row) => (
                <tr key={row.join('|')}>
                  {row.map((cell) => (
                    <td key={cell}>{cell}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case 'code':
      return (
        <pre key={index} className="docs-code">
          <code>{block.text}</code>
        </pre>
      );
    case 'callout':
      return (
        <div
          key={index}
          className={`notice ${block.tone === 'warning' ? 'notice-warning' : 'notice-info'}`}
        >
          {block.text}
        </div>
      );
    case 'actions':
      return (
        <div key={index} className="docs-actions">
          {block.actions.map((action) =>
            action.external ? (
              <a
                key={action.label}
                href={action.to}
                className="button button-secondary"
                target="_blank"
                rel="noreferrer"
              >
                {action.label}
                <Icon name="arrow-right" size={16} />
              </a>
            ) : (
              <Link key={action.label} to={action.to} className="button button-primary">
                {action.label}
                <Icon name="arrow-right" size={16} />
              </Link>
            ),
          )}
        </div>
      );
  }
}

function DocsArticle({ section }: { section: DocSection }) {
  return (
    <article className="docs-article" key={section.id} aria-labelledby="docs-article-title">
      <header className="docs-article-header">
        <p className="public-eyebrow">Documentation</p>
        <h1 id="docs-article-title">{section.title}</h1>
        <p className="docs-article-summary">{section.summary}</p>
      </header>
      <div className="docs-article-body">
        {section.blocks.map((block, index) => renderDocBlock(block, index))}
      </div>
    </article>
  );
}

export function DocsPage() {
  const [query, setQuery] = useState('');
  const [activeId, setActiveId] = useState(DOC_SECTIONS[0]?.id ?? 'overview');
  const [navOpen, setNavOpen] = useState(false);
  const articleRef = useRef<HTMLDivElement | null>(null);

  const filteredSections = useMemo(() => filterDocSections(query), [query]);
  const displayedSection =
    filteredSections.find((section) => section.id === activeId) ?? filteredSections[0] ?? null;
  const trimmedQuery = query.trim();

  useEffect(() => {
    if (!navOpen) {
      return;
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setNavOpen(false);
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [navOpen]);

  function selectSection(sectionId: string) {
    setActiveId(sectionId);
    setNavOpen(false);
    window.requestAnimationFrame(() => {
      const article = articleRef.current;
      if (article && typeof article.scrollIntoView === 'function') {
        const reduceMotion =
          window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
        article.scrollIntoView({
          behavior: reduceMotion ? 'auto' : 'smooth',
          block: 'start',
        });
      }
    });
  }

  function clearSearch() {
    setQuery('');
  }

  return (
    <div className="public-page docs-page">
      <a className="skip-link" href="#docs-content">
        Skip to documentation
      </a>
      <PublicHeader current="docs" />

      <main id="docs-content" className="docs-layout">
        <section className="docs-banner" aria-label="Documentation overview">
          <WaveBackdrop variant="light" className="docs-banner-waves" />
          <div className="docs-container docs-banner-inner">
            <p className="public-eyebrow">OMICX documentation</p>
            <p className="docs-banner-title">Workspace, access, and API guides</p>
            <p className="docs-banner-copy">
              Everything implemented in the OMICX organization workspace — from verified accounts to
              Client Businesses, Teams, roles, Invitations, and Supervisor assignments.
            </p>
          </div>
        </section>

        <div className="docs-container docs-body">
          <div className="docs-mobile-bar">
            <button
              className="button button-secondary docs-mobile-toggle"
              type="button"
              aria-expanded={navOpen}
              aria-controls="docs-navigation"
              onClick={() => setNavOpen((open) => !open)}
            >
              <Icon name={navOpen ? 'close' : 'menu'} size={18} />
              Documentation navigation
            </button>
          </div>

          <div className="docs-grid">
            <aside className="docs-sidebar">
              <div className="docs-search">
                <label className="sr-only" htmlFor="docs-search">
                  Search documentation
                </label>
                <span className="docs-search-icon" aria-hidden="true">
                  <Icon name="search" size={18} />
                </span>
                <input
                  id="docs-search"
                  type="search"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Search documentation"
                  autoComplete="off"
                />
                {query.length > 0 ? (
                  <button
                    className="docs-search-clear"
                    type="button"
                    aria-label="Clear search"
                    onClick={clearSearch}
                  >
                    <Icon name="close" size={16} />
                  </button>
                ) : null}
              </div>

              <p className="docs-search-status" role="status" aria-live="polite">
                {trimmedQuery.length === 0
                  ? `${DOC_SECTIONS.length} sections`
                  : filteredSections.length === 0
                    ? `No sections match "${trimmedQuery}"`
                    : `${filteredSections.length} ${
                        filteredSections.length === 1 ? 'section matches' : 'sections match'
                      } "${trimmedQuery}"`}
              </p>

              <nav
                id="docs-navigation"
                className="docs-nav"
                aria-label="Documentation navigation"
                data-open={navOpen}
              >
                <ol>
                  {filteredSections.map((section, index) => (
                    <li key={section.id}>
                      <button
                        type="button"
                        className="docs-nav-link"
                        aria-current={displayedSection?.id === section.id ? 'page' : undefined}
                        onClick={() => selectSection(section.id)}
                      >
                        <span className="docs-nav-index" aria-hidden="true">
                          {String(index + 1).padStart(2, '0')}
                        </span>
                        <span>{section.title}</span>
                      </button>
                    </li>
                  ))}
                </ol>
                {filteredSections.length === 0 ? (
                  <p className="docs-nav-empty">No sections in this search.</p>
                ) : null}
              </nav>

              <div className="docs-sidebar-help">
                <p>Looking for integration details?</p>
                <a
                  href="/api/v1/openapi.json"
                  target="_blank"
                  rel="noreferrer"
                  className="text-link"
                >
                  API contract
                  <Icon name="arrow-right" size={14} />
                </a>
              </div>
            </aside>

            <div className="docs-pane" ref={articleRef}>
              {displayedSection !== null ? (
                <DocsArticle section={displayedSection} />
              ) : (
                <section className="docs-empty" aria-labelledby="docs-empty-title">
                  <span className="docs-empty-icon" aria-hidden="true">
                    <Icon name="search" size={26} />
                  </span>
                  <h1 id="docs-empty-title">No documentation matches your search</h1>
                  <p>
                    Try a broader term such as roles, invitations, timezone, sessions, or scope.
                  </p>
                  <button className="button button-primary" type="button" onClick={clearSearch}>
                    Clear search
                  </button>
                </section>
              )}
            </div>
          </div>
        </div>
      </main>

      <PublicFooter />
    </div>
  );
}
