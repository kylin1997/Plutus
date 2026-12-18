CREATE TABLE IF NOT EXISTS loan(
 account_id TEXT PRIMARY KEY REFERENCES account(id),
 kind TEXT NOT NULL, linked INTEGER NOT NULL, card TEXT, pending INTEGER NOT NULL,
 replacement TEXT, linked_from TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS loan_repayment(
 id TEXT PRIMARY KEY, account_id TEXT NOT NULL REFERENCES loan(account_id),
 seq INTEGER NOT NULL, event_json TEXT NOT NULL CHECK(json_valid(event_json)),
 UNIQUE(account_id,seq)
);
CREATE TABLE IF NOT EXISTS operation_member(
 group_id TEXT NOT NULL, operation_id TEXT PRIMARY KEY, aggregate_key TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS operation_member_group ON operation_member(group_id);
