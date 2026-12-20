-- Minimal foundation schema migration.
-- Product domain tables (Organizations, Customers, Conversations, etc.) belong
-- to later implementation milestones and must not be added here.

CREATE TABLE app_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
