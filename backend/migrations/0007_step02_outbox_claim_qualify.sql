-- Forward hardening for Step 02 outbox claim:
-- qualify columns in the abandoned-lease recovery UPDATE so PL/pgSQL
-- RETURNS TABLE output variables (attempt_count, max_attempts) cannot be
-- confused with table columns.

CREATE OR REPLACE FUNCTION email_outbox_claim(
    p_worker_id TEXT,
    p_batch_size INTEGER,
    p_lease_seconds INTEGER
)
RETURNS TABLE (
    id UUID,
    kind TEXT,
    user_account_id UUID,
    organization_id UUID,
    context_id UUID,
    payload_ciphertext BYTEA,
    nonce BYTEA,
    key_id TEXT,
    attempt_count INTEGER,
    max_attempts INTEGER
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_worker_id TEXT := btrim(COALESCE(p_worker_id, ''));
    v_batch INTEGER := GREATEST(1, LEAST(COALESCE(p_batch_size, 1), 50));
    v_lease INTEGER := GREATEST(1, LEAST(COALESCE(p_lease_seconds, 60), 3600));
BEGIN
    IF v_worker_id = '' OR char_length(v_worker_id) > 128 THEN
        RAISE EXCEPTION 'invalid_worker_id' USING ERRCODE = '22023';
    END IF;

    -- Pending work past its retention/expiry deadline is never sent.
    UPDATE email_outbox AS outbox
       SET status = 'expired',
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE outbox.status IN ('pending', 'processing')
       AND outbox.expires_at <= NOW();

    -- An abandoned lease whose delivery attempts are exhausted becomes a
    -- terminal failure instead of being reclaimed forever.
    UPDATE email_outbox AS outbox
       SET status = 'terminal_failed',
           terminal_failed_at = NOW(),
           lease_owner = NULL,
           lease_expires_at = NULL,
           last_error_code = 'lease_expired_attempts_exhausted',
           updated_at = NOW()
     WHERE outbox.status = 'processing'
       AND outbox.lease_expires_at <= NOW()
       AND outbox.attempt_count >= outbox.max_attempts;

    RETURN QUERY
    WITH candidates AS (
        SELECT outbox.id
        FROM email_outbox outbox
        WHERE outbox.expires_at > NOW()
          AND outbox.attempt_count < outbox.max_attempts
          AND (
              (outbox.status = 'pending' AND outbox.available_at <= NOW())
              OR (outbox.status = 'processing' AND outbox.lease_expires_at <= NOW())
          )
        ORDER BY outbox.created_at, outbox.id
        FOR UPDATE SKIP LOCKED
        LIMIT v_batch
    )
    UPDATE email_outbox target
       SET status = 'processing',
           attempt_count = target.attempt_count + 1,
           lease_owner = v_worker_id,
           lease_expires_at = NOW() + make_interval(secs => v_lease),
           updated_at = NOW()
      FROM candidates
     WHERE target.id = candidates.id
    RETURNING
        target.id AS id,
        target.kind AS kind,
        target.user_account_id AS user_account_id,
        target.organization_id AS organization_id,
        target.context_id AS context_id,
        target.payload_ciphertext AS payload_ciphertext,
        target.nonce AS nonce,
        target.key_id AS key_id,
        target.attempt_count AS attempt_count,
        target.max_attempts AS max_attempts;
END;
$$;

REVOKE ALL ON FUNCTION email_outbox_claim(TEXT, INTEGER, INTEGER) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION email_outbox_claim(TEXT, INTEGER, INTEGER) TO omicx_app;
