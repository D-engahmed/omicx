import { API_ROUTES } from '@omicx/api-client';
import { FOUNDATION_STAGE, PRODUCT_NAME } from '@omicx/shared';

export function App() {
  return (
    <div className="dashboard-shell">
      <header className="topbar">
        <div className="brand">{PRODUCT_NAME}</div>
        <span className="stage-badge">{FOUNDATION_STAGE}</span>
      </header>

      <main className="dashboard-main">
        <section className="intro" aria-labelledby="dashboard-title">
          <p className="eyebrow">Staff operations</p>
          <h1 id="dashboard-title">{PRODUCT_NAME}</h1>
          <p className="lede">
            A clean starting point for the English staff dashboard. The shell, build pipeline, and
            strict TypeScript foundation are ready for later milestones.
          </p>
        </section>

        <section className="card-grid" aria-label="Foundation overview">
          <article className="card">
            <span className="card-index">01</span>
            <h2>Staff dashboard shell</h2>
            <p>
              The application shell, routing foundation, and shared workspace packages are
              configured and tested.
            </p>
          </article>
          <article className="card">
            <span className="card-index">02</span>
            <h2>No product data loaded</h2>
            <p>
              This build intentionally contains no authentication, Organizations, inboxes, or sample
              conversations.
            </p>
          </article>
          <article className="card">
            <span className="card-index">03</span>
            <h2>Typed API contract</h2>
            <p>
              Generated OpenAPI types are available in the shared API client package for later
              feature work.
            </p>
          </article>
        </section>
      </main>

      <footer className="footer">
        <span>{FOUNDATION_STAGE}</span>
        <a href={API_ROUTES.openapi}>API contract (OpenAPI)</a>
      </footer>
    </div>
  );
}
