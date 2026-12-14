-- Workers pick the first ready job in chain order. Keep completed jobs
-- out of both the work queue and the coverage frontier index.
CREATE INDEX index_jobs_claim_idx ON index_jobs (instance_id, kind, block_number, id)
    INCLUDE (available_at) WHERE status = 'pending';
CREATE INDEX index_jobs_incomplete_idx ON index_jobs (instance_id, kind, block_number)
    INCLUDE (status) WHERE status <> 'done';
