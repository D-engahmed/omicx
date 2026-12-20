# API Contracts

`openapi/openapi.json` is the committed OpenAPI 3.1 foundation contract for OMICX.

- Source of truth: Rust DTOs and `utoipa` route annotations in `backend/apps/api/src/lib.rs`.
- Generator: `omicx-api`'s `generate-openapi` binary.
- Contract test: `backend/apps/api/tests/openapi_contract.rs` asserts that the served `/api/v1/openapi.json` equals this file.
- Frontend API types: `frontend/packages/api-client/src/generated/api.ts`, generated from this file by `swagger-typescript-api` (not hand-edited).

Implemented paths in Step 01:

- `GET /health/live`
- `GET /health/ready`

`GET /api/v1/openapi.json` serves this contract at runtime and intentionally does not list itself as a contract path.

## Regenerate

From the repository root:

```powershell
Set-Location backend
cargo run -p omicx-api --bin generate-openapi -- ../contracts/openapi/openapi.json
Set-Location ../frontend
pnpm generate:api
```

Run the backend contract test and frontend checks after regenerating. Do not edit `openapi.json` or `frontend/packages/api-client/src/generated/api.ts` by hand.
