# OMICX Brand and Frontend Guidelines

This document defines the official OMICX visual system, frontend composition rules, motion and accessibility expectations, content boundaries, and verification checklist used by the dashboard and Website Chat widget foundation shell.

## Official brand assets

- Source of truth: the official OMICX SVG package supplied at `D:\omicx logo\svg`. Reference archives and downloads are not committed to this repository.
- Assets are copied unchanged into application public folders. Do not redraw, recolor, trace, crop, or otherwise modify the official SVG paths, viewBox, aspect ratio, or embedded colors.
- `frontend/apps/dashboard/public/brand/` contains only the required dashboard assets:
  - `omicx-horizontal-primary-color.svg` and `omicx-horizontal-reversed-white.svg`
  - `omicx-symbol-primary-color.svg` and `omicx-symbol-reversed-white.svg`
  - `omicx-favicon-small.svg`, `omicx-favicon-16.svg`, and `omicx-app-icon.svg`
- `frontend/apps/widget/public/brand/` contains `omicx-symbol-primary-color.svg` and `omicx-horizontal-primary-color.svg`.
- `BrandLogo` and `BrandSymbol` in `frontend/apps/dashboard/src/brand.tsx` render these files as `<img>` elements. They do not inline or reconstruct the mark. Dark navy surfaces (auth aside, workspace sidebar) use the official reversed-white logo; light surfaces use the primary-color logo.
- Dashboard `index.html` references the official favicons and app icon, sets `theme-color` to Navy `#172B4D`, and serves `public/manifest.webmanifest`. The widget `index.html` uses the official symbol favicon and Navy `theme-color`.
- `frontend/biome.json` excludes `**/public/brand` so immutable official SVG assets are not reformatted or linted as editable source.

## Color and typography tokens

Tokens live in `frontend/apps/dashboard/src/styles/tokens.css` (and the widget's self-contained `src/styles.css`). Use tokens instead of repeated literal colors.

| Role | Value |
| --- | --- |
| Official Navy | `#172B4D` (`--color-navy-800`) |
| Official Blue | `#2457C5` (`--color-blue-600`) |
| Page background (pale cool blue) | `#F4F7FC` (`--color-bg`) |
| White surfaces | `#FFFFFF` (`--color-surface`) |
| Soft surface | `#F8FAFD` (`--color-surface-soft`) |
| Primary ink | `#16233B` (`--color-ink`) |
| Secondary ink | `#2C3D59` (`--color-ink-soft`) |
| Muted ink | `#53657F` (`--color-muted`) |
| Restrained borders | `#DCE4F0` (`--color-line`), `#BFCCE0` (`--color-line-strong`) |

- Blue is reserved for primary actions, active navigation, links, focus rings, and informative accents. Navy is used for the workspace sidebar, auth brand panel, headings, and high-emphasis surfaces.
- Semantic statuses are restrained and accessible: success green, warning amber, and danger red are used only for statuses and validation feedback, never as brand decoration.
- Do not introduce green/teal branding, gradients, glassmorphism, neon/glow effects, or generic AI-styled purple/aurora surfaces.
- Typography uses the system UI stack (`Segoe UI Variable`, `Segoe UI`, system fallbacks) and a monospace stack for IDs and code. Headings are tightly tracked and balanced with a clear hierarchy (`h1` page title, `h2` sections/cards, `h3` sub-sections). Do not skip heading levels for visual styling.

## Stylesheet architecture

Dashboard CSS is split by purpose and imported through `src/styles.css`:

- `src/styles/tokens.css` — design tokens (including easing/duration tokens), resets, focus treatment, buttons, form fields, notices, status pills, spinner, and reduced-motion rules.
- `src/styles/waves.css` — decorative layered wave backdrop fills, transform-only drift keyframes, and the static reduced-motion fallback.
- `src/styles/public.css` — public header/footer, responsive public navigation, mockup-aligned landing page sections, and documentation banner/layout/search/navigation.
- `src/styles/auth.css` — split navy/white authentication and onboarding layout, boot/recovery surfaces, and auth forms.
- `src/styles/workspace.css` — workspace shell, navy sidebar, topbar, mobile drawer/backdrop, dashboard overview summary cards, and shared workspace list/form/detail patterns.

Reusable React surfaces include `BrandLogo`/`BrandSymbol`, the typed `Icon` component, `WaveBackdrop` (`src/waves.tsx`), `PublicHeader`/`PublicFooter`, `AuthLayout`, `WorkspaceLayout`, `AuthCard`, form fields, notices, pills, loading/empty/error states, and page headers. There is no external design-system dependency and no single-file UI bundle.

## Page composition rules

- **Public landing (`/`)**: anonymous visitors see a real product landing page aligned with the supplied mockups: a split hero headline (`Build. Manage. Grow. with OMICX`), truthful scope bullets, primary/secondary CTAs (`Get started` → `/register`, `Sign in` → `/login`, `Documentation` → `/docs`), and a decorative workspace-overview preview that reflects the real sidebar, summary cards, and structure cards rather than invented metrics. Below the hero are capability, workflow, role/scope, current-boundary, and closing CTA sections, plus a dark navy footer with wave accents. Public navigation links point to real landing sections (`/#product`, `/#capabilities`, `/#roles`) and `/docs`, with hash scrolling that respects reduced motion. Authenticated visitors still redirect to `/onboarding` (no membership) or `/workspace` (active membership). The landing page does not show the authenticated shell.
- **Public documentation (`/docs`)**: documents only implemented functionality and explicitly lists deferred/out-of-scope capabilities. It uses a light wave-accent banner above the existing search, left section navigation, article pane, empty/no-results handling with clear search, and responsive mobile section navigation.
- **Authentication and onboarding**: use the split navy/white layout with the official reversed logo, animated dark-navy wave aside, light wave page background, white form card, blue primary CTA, and responsive compact header on small screens. Preserve existing validation, loading/error/success states, `__Host-omicx_session` cookie behavior, URL token cleanup, StrictMode single-use guards, and session-recovery semantics. Onboarding remains authenticated and does not use the workspace shell.
- **Workspace shell**: vertical navy sidebar with only implemented, server-permission-gated routes (Overview, Client Businesses, Teams, Members, Invitations, Supervisor assignments) and a bottom wave accent. Topbar contains Organization context, breadcrumb/page title, account identity, sign-out, and responsive navigation. Do not add decorative search or notification controls. Session availability/unavailable banners stay outside the sidebar so recovery remains visible.
- **Workspace pages**: restyle existing Client Businesses, Teams/Team Memberships, Members, Invitations, Supervisor assignments, and overview surfaces without replacing API behavior, permissions, role rules, empty/loading/error/retry states, conflict explanations, or invitation lifecycle controls. The overview follows the mockup summary-card pattern (Identity, Membership role, Organization, Session) with organization, workspace-structure, status, and roadmap cards, using only real workspace values. Keep destructive actions clearly labeled and confirmable through existing flows.
- **Widget**: preserve the bilingual English/Arabic behavior, `lang`/`dir` metadata, translated document title, in-memory language selection, and existing test strings. Use the official primary-color symbol and the same Navy/Blue palette with an inline animated light-wave page backdrop matching the dashboard; keep focus styles, logical properties for RTL, and reduced-motion support.

## Copy and content boundaries

- Product and landing copy may describe only implemented identity, Organization, Client Business, Team, Membership, Invitation, Supervisor assignment, audit, and session behavior.
- Do not claim or imply unimplemented inbox, WhatsApp/Meta integration, production Website Chat business integration, customer conversations, analytics, billing, automations, AI/chatbots, campaigns, or platform-admin features.
- Do not use fake customer logos, testimonials, metrics, or placeholder performance claims. The landing page's current-boundary panel and documentation limitations section state what is not implemented.
- `FOUNDATION_STAGE` in the shared package remains the existing `Step 02 · Identity` label; new public/auth/workspace surfaces use accurate product labels such as `Organization workspace`.

## Motion and accessibility

- Motion is purposeful and subtle: short entrance reveals on the landing page, drawer transitions for responsive navigation, and small hover/press feedback on interactive controls.
- The background waves are the single approved ambient/decorative motion: `WaveBackdrop` renders four `aria-hidden` SVG layers (three fills plus contour lines) behind public, auth, and workspace surfaces, and the widget mirrors the three fill layers inline. Layers drift horizontally with transform-only `translate3d` keyframes (no layout-affecting properties), alternate with `--ease-in-out`, and run slowly (`32s`/`44s`/`56s` in dashboard tokens; `38s`/`48s`/`60s` in the widget) with negative delays so layers move out of phase. The SVG layers are wider than their container and clipped so drifting never reveals an edge.
- Every animation and transition respects `@media (prefers-reduced-motion: reduce)`; wave layers freeze at `transform: translate3d(0, 0, 0)` with `animation: none` (remaining visible as static decoration), smooth hash scrolling falls back to instant scrolling, and reduced-motion users receive near-instant state transitions.
- Visible `:focus-visible` outlines use Blue `#2457C5` on light surfaces and a high-contrast light blue on navy surfaces. Do not remove focus outlines without a visible replacement.
- Navigation toggles expose `aria-expanded` and `aria-controls`; active navigation uses `aria-current="page"`; mobile drawers close on Escape and when the route changes; menus are keyboard reachable in logical order.
- Maintain semantic landmarks (`header`, `nav`, `main`, `aside`, `footer`), one page `h1`, descriptive link/button names, labeled form controls, live status/error feedback, and WCAG 2.2 AA color contrast and target-size expectations.
- Responsive layouts are verified at `1440px`, `1280px`, `768px`, and `390px` widths without horizontal page overflow. Long identifiers and emails wrap or truncate safely.

## Verification checklist

Run from `frontend/` after frontend changes:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

Manual visual review on 2026-12-22 used local Chrome headless captures at `1440x1000`, `1280x900`, `768x1024`, and `390x844` against the live local API and seeded workspace data. Reviewed pages: public landing (`/`), public documentation (`/docs`), sign in (`/login`), registration (`/register`), onboarding (`/onboarding`), workspace overview (`/dashboard`), Client Businesses (`/workspace/client-businesses`), Teams (`/workspace/teams`), Members (`/workspace/members`), Invitations (`/workspace/invitations`), open mobile navigation drawers for landing, documentation, and workspace, and the widget in English (desktop/mobile) and Arabic RTL (mobile).

Review findings addressed before completion:

- Official logo assets render cleanly on light, navy, and mobile surfaces without distortion.
- Public landing/docs navigation, article navigation, and workspace sidebar drawers open/close with accessible button labels and do not overlap content illegibly.
- Workspace member role selects were restyled to match the shared form/select treatment after the desktop/mobile review (they previously rendered as unstyled native controls).
- Widget English/Arabic switching retained translated heading, `lang`/`dir` metadata, translated document title, official symbol, and Navy/Blue styling.
- Mockup-aligned redesign added the split landing hero with a truthful workspace preview, section anchors, wave-accented documentation banner, dark wave auth aside, workspace summary/structure/status cards, dark wave footer, and widget wave backdrop. All wave SVGs are decorative (`aria-hidden`, `focusable="false"`) and freeze under reduced motion.
- Re-captured authenticated overview/onboarding/workspace screens with fresh sessions after the redesign; `public.test.tsx` asserts the four decorative wave layers and the updated headline.
- No green/teal branding, gradients, glassmorphism, glow, fake metrics, fake logos/testimonials, or unimplemented-feature claims were found in the reviewed public surfaces.
