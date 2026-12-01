-- Plutus local read cache, draft schema v1.
-- The app is the sole writer. A Mac CLI opens read-only transactions.
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS schema_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

INSERT OR IGNORE INTO schema_meta (key, value) VALUES ('schema_version', '1');

CREATE TABLE IF NOT EXISTS ledger (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    base_currency TEXT NOT NULL CHECK (length(base_currency) = 3),
    time_zone TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS account (
    id TEXT PRIMARY KEY,
    ledger_id TEXT NOT NULL REFERENCES ledger(id),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    category TEXT NOT NULL CHECK (category IN ('liquid', 'investment', 'fixed_asset', 'receivable', 'liability')),
    subtype TEXT NOT NULL,
    currency TEXT NOT NULL CHECK (length(currency) = 3),
    balance_minor INTEGER NOT NULL,
    archived_at TEXT,
    cloud_change_tag TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_confirmed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS account_by_ledger_category ON account (ledger_id, category, archived_at);

CREATE TABLE IF NOT EXISTS balance_change (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    account_id TEXT NOT NULL REFERENCES account(id),
    kind TEXT NOT NULL CHECK (kind IN ('opening', 'adjustment')),
    before_minor INTEGER,
    after_minor INTEGER NOT NULL,
    confirmed_at TEXT NOT NULL,
    note TEXT,
    CHECK ((kind = 'opening' AND before_minor IS NULL) OR (kind = 'adjustment' AND before_minor IS NOT NULL))
);

CREATE INDEX IF NOT EXISTS balance_change_by_account_time ON balance_change (account_id, confirmed_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS account_change (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    account_id TEXT NOT NULL REFERENCES account(id),
    kind TEXT NOT NULL CHECK (kind IN ('opening', 'metadata')),
    name TEXT NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('liquid', 'investment', 'fixed_asset', 'receivable', 'liability')),
    subtype TEXT NOT NULL,
    currency TEXT NOT NULL CHECK (length(currency) = 3),
    archived_at TEXT,
    confirmed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS account_change_by_account_time ON account_change (account_id, confirmed_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS local_sync_status (
    ledger_id TEXT PRIMARY KEY REFERENCES ledger(id),
    last_successful_fetch_at TEXT,
    last_error TEXT
);

CREATE VIEW IF NOT EXISTS current_category_total AS
SELECT ledger_id, category, SUM(balance_minor) AS amount_minor
FROM account
WHERE archived_at IS NULL
GROUP BY ledger_id, category;
