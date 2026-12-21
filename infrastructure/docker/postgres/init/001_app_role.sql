-- Development-only runtime role for local PostgreSQL and CI.
--
-- The migration role (omicx) owns the schema and security-definer functions.
-- Application processes connect as omicx_app, which is NOBYPASSRLS and receives
-- only the narrow grants added by backend/migrations/0002_identity_organizations.sql.
--
-- Never use this password outside local development or CI.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'omicx_app') THEN
        CREATE ROLE omicx_app LOGIN PASSWORD 'omicx_app_dev_password'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    ELSE
        ALTER ROLE omicx_app LOGIN PASSWORD 'omicx_app_dev_password'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;
END
$$;
