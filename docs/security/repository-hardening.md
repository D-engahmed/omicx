# Repository Security Hardening

This document records the repository-level security controls added for the Step 02/03 remediation, the local audit results, the advisory-exception process, and the exact GitHub settings that an authorized repository owner must apply manually. **GitHub branch protection was not inspected or changed by this work and is not claimed to be enabled.** The local environment had no `gh` CLI or authenticated GitHub API session during this remediation, and no remote workflow was executed as part of it.

## Implemented workflows

### Existing CI (`.github/workflows/ci.yml`)

The existing required checks are preserved without weakening or removing tests:

- `Backend (Rust)`: provisioning `omicx_app`, Rust formatting (`cargo fmt --all -- --check`), Clippy (`cargo clippy --workspace --all-targets -- -D warnings`), `cargo test --workspace`, OpenAPI regeneration, and OpenAPI drift check.
- `Frontend (React/TypeScript)`: frozen pnpm install, `pnpm generate:api`, generated client drift check, lint, typecheck, tests, and build.
- `Compose validation`: `docker compose -f infrastructure/docker/compose.yaml config --quiet`.

Third-party actions in this workflow are pinned to verified full commit SHAs, and every checkout sets `persist-credentials: false`:

| Action | Verified SHA | Version |
| --- | --- | --- |
| `actions/checkout` | `11d5960a326750d5838078e36cf38b85af677262` | v4.4.0 |
| `pnpm/action-setup` | `b906affcce14559ad1aafd4ab0e942779e9f58b1` | v4 |
| `actions/setup-node` | `49933ea5288caeca8642d1e84afbd3f7d6820020` | v4.4.0 |
| `dtolnay/rust-toolchain` | `be52e43a62bf64eb2a436df752ae83cd2f34e88b` | Rust 1.100.1 |

### Security workflow (`.github/workflows/security.yml`)

Runs on `pull_request`, pushes to `main`, a weekly schedule, and manual dispatch. Top-level permissions are read-only (`contents: read`); each job grants only the permissions it needs. The workflow uses `pull_request` (not `pull_request_target`), checks out with `persist-credentials: false`, contains no secrets, and does not execute untrusted PR scripts in a privileged context.

| Job | What it checks | Notes |
| --- | --- | --- |
| `Dependency review` (`dependency-review`) | Reviews dependency changes on pull requests, failing on high severity in runtime and development scopes and showing patched versions. | `pull-requests: read`, `contents: read`. |
| `Dependency audits` (`dependency-audit`) | Installs `cargo-audit` `0.23.0` and runs `cargo audit --deny warnings`; runs `pnpm audit --prod --audit-level high` and `pnpm audit --audit-level high`. | Separates production and all-scope frontend audits in output; no `continue-on-error`. |
| `Secret scan` (`secret-scan`) | Downloads gitleaks `8.30.1` Linux x64 from the official release, verifies SHA-256 `551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb`, extracts to `$RUNNER_TEMP`, and runs `gitleaks git --no-banner --redact --exit-code 1 .` with full history. | CLI direct install avoids gitleaks-action license/token requirements. |
| `CodeQL (JavaScript/TypeScript)` (`codeql`) | Initializes CodeQL for `javascript-typescript` with `build-mode: none` and analyzes. | `security-events: write` only in this job; actions pinned to `github/codeql-action` `107d1bed955603d0450c957e04541fd3660ec063` (v3.39.7). |

`actions/dependency-review-action` is pinned to `2031cfc080254a8a887f58cffee85186f0e49e48` (v4.9.0). Remote Actions execution is pending an authorized push/PR; local results are recorded below.

### Rust static-analysis coverage

The configured CodeQL job analyzes only `javascript-typescript`. No Rust CodeQL database/analysis is configured in this repository, and the project does **not** claim GitHub CodeQL coverage for Rust. Rust coverage consists of `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (including SQL/RLS/security-definer integration tests), and `cargo audit --deny warnings`. If Rust CodeQL or another SAST tool is added later, pin its action/tool version and record exact coverage instead of inferring it from the JavaScript/TypeScript job.

## Local dependency and secret audit results

- **Rust**: `cargo audit` and `cargo audit --deny warnings` (cargo-audit 0.23.0) exited 0 with no advisory findings; re-verified with a fresh advisory database fetch on 2026-12-22.
- **Production frontend**: `pnpm audit --prod --audit-level high` is clean; fresh verified on 2026-12-22 with no known vulnerabilities (also recorded 2026-12-21 after the override below).
- **All frontend dependencies**: `pnpm audit --audit-level high` is clean; fresh verified on 2026-12-22 with no known vulnerabilities after the patch override for the dev-only toolchain transitive dependency below. (An earlier 2026-12-22 attempt hit a host TLS-inspection/registry block; the later fresh re-run succeeded.) The `Dependency audits` workflow job remains the authoritative ongoing check.
- **Dev-only advisory remediation**: `swagger-typescript-api` (used only during `pnpm generate:api`) pulled `js-yaml@4.2.0`, which had three high-severity advisories. `frontend/package.json` now contains a `pnpm.overrides` entry mapping `js-yaml@>=4.0.0 <4.3.2` to `4.3.2`, and `frontend/pnpm-lock.yaml` was updated. No advisory exception is currently required.
- **Secret scan**: gitleaks `8.30.1` local `gitleaks git --no-banner --redact --exit-code 1 .` initially reported two `generic-api-key` findings, both at exact fingerprint `730e27aff74d9a4bb98c0fb1ab6153cbfab01c06:.env.example:generic-api-key:54`. Inspection classified both as the documented non-secret development-only outbox placeholder in `.env.example` line 54 (no live credential or production secret). Remediation is the narrowest possible: `.gitleaksignore` contains only that exact fingerprint with an explanatory comment. There is no broad path/rule allowlist and scanning is not disabled. Re-running gitleaks `8.30.1` after that entry reported no leaks found (exit `0`). Redacted reports used for diagnosis are kept outside the repository; raw secret-like values are not printed into tickets or logs. If `.env.example` changes line/content so the fingerprint changes, re-classify the new finding rather than broadening the ignore entry.
- **Local verification on 2026-12-22**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo audit --deny warnings` passed; fresh PostgreSQL 17 migration verification applied migrations `1`–`8`; `pnpm install --frozen-lockfile`, `pnpm generate:api` (no generated diff), `pnpm lint` (exit `0` with style warnings), `pnpm typecheck`, `pnpm test`, `pnpm build`, `pnpm audit --prod --audit-level high`, and `pnpm audit --audit-level high` passed. Remote Security workflow execution is not claimed.

### Advisory exceptions

No advisory exceptions are currently active. If a future advisory must be accepted temporarily, record it in this document (or a linked security ledger) with all of the following before suppressing or tolerating it:

1. Advisory ID/URL, ecosystem, package, installed version, and fixed version.
2. Production vs development scope and whether the vulnerable code path is actually reachable in OMICX.
3. Severity and rationale for acceptance or temporary mitigation.
4. Named owner responsible for remediation and a review-by date (maximum 30 days for high/critical, 90 days for lower severity).
5. Compensating control and linked tracking issue/PR.

Do not add blanket ignore rules. Production high/critical findings must block merging unless an explicit time-bounded exception is approved. Re-run `cargo audit` and both `pnpm audit` scopes when exceptions change; remove stale exceptions immediately after upgrading.

## Manual GitHub hardening required

Apply these settings in the repository settings UI or GitHub Rulesets. The exact status check names below are the job `name:` values in the workflows. Do not claim any item is active until an owner verifies it in GitHub. No `gh` CLI or authenticated GitHub API session was available during this work, so the remote repository's Dependency Graph, Dependency Review, Actions, and branch protection settings could not be inspected or changed.

### Enable GitHub Dependency Graph and Dependency Review (exact manual steps)

`Dependency review` in `.github/workflows/security.yml` remains enabled and must not be disabled. GitHub Dependency Review requires the repository Dependency Graph to be enabled. If an authenticated GitHub session is unavailable:

1. Sign in to GitHub in a browser as a repository owner/administrator and open the OMICX repository.
2. Go to **Settings → Security & analysis** (newer GitHub layouts may show this as **Settings → Security → Code security and analysis** or under **Insights → Dependency graph**).
3. Confirm **Dependency graph** is enabled. If it is disabled, enable it; if the control is locked by an Organization policy, ask an Organization owner to enable Dependency Graph for this repository.
4. On the same page, enable **Dependabot alerts** and **Dependabot security updates** (or Dependabot version updates if desired, with no auto-merge across major versions).
5. Confirm Actions access to dependency review is allowed under **Settings → Actions → General** (the workflow uses `pull-requests: read` and `contents: read` only).
6. Open or push a pull request and verify the **Dependency review** check runs. The action is enabled in the workflow and fails on high severity for `runtime, development` scopes with patched versions shown.
7. Optionally verify via authenticated API: `GET /repos/{owner}/{repo}` should show `security_and_analysis.dependency_graph.status = "enabled"` (and Dependabot status enabled where applicable). Record the verification date in this document. If access is unavailable, leave this item explicitly **NOT VERIFIED** rather than claiming it is active.

### Protect `main` (classic branch protection or equivalent Ruleset)

- Require a pull request before merging: enabled.
- Require approvals: at least `1`; dismiss stale approvals when new commits are pushed.
- Require review from Code Owners when a `CODEOWNERS` file exists.
- Require status checks to pass before merging and require branches to be up to date before merging:
  - `Backend (Rust)`
  - `Frontend (React/TypeScript)`
  - `Compose validation`
  - `Dependency review` (PR events)
  - `Dependency audits`
  - `Secret scan`
  - `CodeQL (JavaScript/TypeScript)`
- Require conversation resolution before merging.
- Block force pushes and restrict who can push; disallow branch deletion.
- Recommended: include administrators in the rule, require linear history or signed commits where compatible with team workflow, and add a ruleset for release tags/version tags.
- Keep `main` as the only deployment source; do not allow direct pushes from local work.

### Actions and supply-chain settings

- Workflow permissions: default to read-only for `GITHUB_TOKEN` (`contents: read`); allow write only for jobs that explicitly request it (the CodeQL analysis job needs `security-events: write`).
- Disable "Allow GitHub Actions to create and approve pull requests".
- Restrict Actions to selected actions if policy permits: at minimum `actions/*`, `pnpm/action-setup`, `dtolnay/rust-toolchain`, `actions/dependency-review-action`, and `github/codeql-action`. Require full-SHA pinning; Dependabot/renovate updates for pinned actions must be reviewed.
- Enable Dependabot alerts and Dependabot security updates; optionally enable grouped Dependabot version updates, but do not auto-merge across major versions.
- Enable GitHub secret scanning and push protection where available for the repository.
- If deployment environments are added later, require environment protection rules and manual approval; no deployment workflow exists in this repository at present.
- If a private runner or external service is introduced, require least-privilege tokens and do not expose repository secrets to `pull_request` jobs from forks.

### Verification after applying

After an authorized owner enables the settings, capture a screenshot or GitHub API response showing the active protection rule and required checks, confirm a test PR cannot merge while any required check is pending/failing, and record the verification date in this document. Until then, the repository is **not verified as protected**.
