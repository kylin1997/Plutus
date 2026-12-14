-- Plutus fresh database draft v3. Not a migration for deployed databases.
-- Local-first working tables + confirmed projection + durable outbox.
-- App is the sole writer; CLI uses read-only WAL transactions.
PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
CREATE TABLE schema_meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);
INSERT INTO schema_meta VALUES('schema_version','3-draft');
CREATE TABLE ledger(id TEXT PRIMARY KEY,name TEXT NOT NULL CHECK(length(trim(name))>0),base_currency TEXT NOT NULL DEFAULT 'CNY' CHECK(base_currency='CNY'),time_zone TEXT NOT NULL);
CREATE TABLE investment_group(id TEXT PRIMARY KEY,ledger_id TEXT NOT NULL REFERENCES ledger(id),name TEXT NOT NULL,cloud_change_tag TEXT);
CREATE TABLE account(
 id TEXT PRIMARY KEY,ledger_id TEXT NOT NULL REFERENCES ledger(id),name TEXT NOT NULL CHECK(length(trim(name))>0),
 category TEXT NOT NULL CHECK(category IN('liquid','investment','fixed_asset','receivable','liability')),
 subtype TEXT NOT NULL,currency TEXT NOT NULL DEFAULT 'CNY' CHECK(currency='CNY'),
 balance_minor INTEGER NOT NULL CHECK(typeof(balance_minor)='integer' AND balance_minor>=0),
 institution TEXT,investment_mode TEXT NOT NULL DEFAULT 'simple' CHECK(investment_mode IN('simple','detail')),
 cash_minor INTEGER CHECK(cash_minor IS NULL OR (typeof(cash_minor)='integer' AND cash_minor>=0 AND cash_minor<=balance_minor)),
 investment_group_id TEXT REFERENCES investment_group(id),note TEXT,archived_at TEXT,
 local_revision INTEGER NOT NULL DEFAULT 0,
 cloud_change_tag TEXT,created_at TEXT NOT NULL,last_recorded_at TEXT NOT NULL,last_checked_at TEXT,last_confirmed_at TEXT,
 sync_state TEXT NOT NULL DEFAULT 'pending' CHECK(sync_state IN('synced','pending','failed','conflict')),
 CHECK((investment_mode='simple' AND cash_minor IS NULL) OR
       (category='investment' AND investment_mode='detail' AND cash_minor IS NOT NULL))
);
CREATE INDEX account_by_category ON account(ledger_id,category,archived_at);
CREATE TABLE balance_change(
 id TEXT PRIMARY KEY,operation_id TEXT NOT NULL,account_id TEXT NOT NULL REFERENCES account(id),
 kind TEXT NOT NULL CHECK(kind IN('opening','adjustment','correction','check','resolution')),
 before_minor INTEGER CHECK(before_minor IS NULL OR (typeof(before_minor)='integer' AND before_minor>=0)),
 after_minor INTEGER NOT NULL CHECK(typeof(after_minor)='integer' AND after_minor>=0),
 checked INTEGER NOT NULL DEFAULT 0 CHECK(checked IN(0,1)),
 recorded_at TEXT NOT NULL,confirmed_at TEXT,note TEXT,
 state TEXT NOT NULL CHECK(state IN('pending','confirmed','conflict','superseded')),
 UNIQUE(operation_id,account_id),CHECK((kind='opening' AND before_minor IS NULL) OR (kind<>'opening' AND before_minor IS NOT NULL))
);
CREATE INDEX balance_by_time ON balance_change(account_id,confirmed_at,recorded_at);
CREATE TABLE account_change(
 id TEXT PRIMARY KEY,operation_id TEXT NOT NULL,account_id TEXT NOT NULL REFERENCES account(id),
 name TEXT NOT NULL,category TEXT NOT NULL,subtype TEXT NOT NULL,currency TEXT NOT NULL,institution TEXT,archived_at TEXT,
 details_json TEXT CHECK(details_json IS NULL OR json_valid(details_json)),
 recorded_at TEXT NOT NULL,confirmed_at TEXT,state TEXT NOT NULL CHECK(state IN('pending','confirmed','conflict','superseded')),
 UNIQUE(operation_id,account_id)
);
CREATE TABLE term_deposit(
 id TEXT PRIMARY KEY,account_id TEXT NOT NULL REFERENCES account(id),
 name TEXT NOT NULL CHECK(length(trim(name))>0),
 principal_minor INTEGER NOT NULL CHECK(typeof(principal_minor)='integer' AND principal_minor>0),
 start_date TEXT NOT NULL,due_date TEXT NOT NULL CHECK(due_date>start_date),
 annual_rate TEXT,estimated_interest_minor INTEGER CHECK(estimated_interest_minor IS NULL OR
   (typeof(estimated_interest_minor)='integer' AND estimated_interest_minor>=0)),
 auto_renew INTEGER NOT NULL DEFAULT 0 CHECK(auto_renew IN(0,1)),
 remind INTEGER NOT NULL DEFAULT 0 CHECK(remind IN(0,1)),
 closed_at TEXT,settlement TEXT CHECK(settlement IN('withdraw','principal','compound')),
 interest_minor INTEGER, CHECK((closed_at IS NULL AND settlement IS NULL AND interest_minor IS NULL) OR
   (closed_at IS NOT NULL AND settlement IS NOT NULL AND typeof(interest_minor)='integer' AND interest_minor>=0))
);
CREATE INDEX deposit_by_account ON term_deposit(account_id,closed_at,due_date);
CREATE TABLE holding(
 id TEXT PRIMARY KEY,account_id TEXT NOT NULL REFERENCES account(id),
 name TEXT NOT NULL CHECK(length(trim(name))>0),code TEXT,subtype TEXT NOT NULL,
 quantity TEXT NOT NULL,cost_price TEXT,current_price TEXT NOT NULL,
 archived_at TEXT
);
CREATE INDEX holding_by_account ON holding(account_id,archived_at);
CREATE TABLE investment_snapshot(
 id TEXT PRIMARY KEY,account_id TEXT NOT NULL REFERENCES account(id),operation_id TEXT NOT NULL,
 series_id TEXT NOT NULL,tracking_start TEXT NOT NULL,profit_minor INTEGER CHECK(profit_minor IS NULL OR typeof(profit_minor)='integer'),
 reported_rate_basis_points INTEGER,rate_source TEXT,as_of_date TEXT NOT NULL,
 recorded_at TEXT NOT NULL,confirmed_at TEXT,state TEXT NOT NULL CHECK(state IN('pending','confirmed','conflict','superseded')),
 UNIQUE(operation_id,account_id),CHECK(reported_rate_basis_points IS NULL OR rate_source IS NOT NULL)
);
CREATE TABLE policy(
 id TEXT PRIMARY KEY,ledger_id TEXT NOT NULL REFERENCES ledger(id),name TEXT NOT NULL,
 type TEXT NOT NULL CHECK(type IN('medical','accident','critical','life','other')),company TEXT NOT NULL,insured_text TEXT NOT NULL,
 coverage_minor INTEGER CHECK(coverage_minor IS NULL OR (typeof(coverage_minor)='integer' AND coverage_minor>=0)),
 premium_minor INTEGER CHECK(premium_minor IS NULL OR (typeof(premium_minor)='integer' AND premium_minor>=0)),
 frequency TEXT NOT NULL CHECK(frequency IN('monthly','annual','once')),start_date TEXT,end_date TEXT,next_due_date TEXT,
 status TEXT NOT NULL CHECK(status IN('pending','active','expired','terminated')),linked_account_id TEXT REFERENCES account(id),
 cloud_change_tag TEXT,note TEXT
);
CREATE TABLE annual_plan(id TEXT PRIMARY KEY,ledger_id TEXT NOT NULL REFERENCES ledger(id),year INTEGER NOT NULL CHECK(year BETWEEN 1900 AND 9999),local_revision INTEGER NOT NULL DEFAULT 0,cloud_change_tag TEXT,UNIQUE(ledger_id,year));
CREATE TABLE plan_item(
 id TEXT PRIMARY KEY,plan_id TEXT NOT NULL REFERENCES annual_plan(id),name TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN('income','stable','flexible','other')),
 amount_minor INTEGER NOT NULL CHECK(typeof(amount_minor)='integer' AND amount_minor>=0),
 frequency TEXT NOT NULL CHECK(frequency IN('monthly','annual','once')),
 start_month INTEGER NOT NULL CHECK(start_month BETWEEN 1 AND 12),end_month INTEGER NOT NULL CHECK(end_month BETWEEN 1 AND 12),
 policy_id TEXT REFERENCES policy(id),note TEXT,sort_order INTEGER NOT NULL DEFAULT 0,
 CHECK(end_month>=start_month),CHECK(policy_id IS NULL OR kind='stable'),UNIQUE(plan_id,policy_id)
);
CREATE TABLE local_operation(
 operation_id TEXT PRIMARY KEY,aggregate_key TEXT NOT NULL,base_cloud_version TEXT,
 payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),depends_on TEXT REFERENCES local_operation(operation_id),
 state TEXT NOT NULL CHECK(state IN('pending','sending','acknowledged','failed','conflict','superseded')),
 recorded_at TEXT NOT NULL,confirmed_at TEXT,retry_count INTEGER NOT NULL DEFAULT 0,last_error TEXT,sequence INTEGER NOT NULL UNIQUE
);
CREATE INDEX outbox_pending ON local_operation(state,sequence);
CREATE TABLE confirmed_record(
 entity_type TEXT NOT NULL,entity_id TEXT NOT NULL,server_version TEXT NOT NULL,
 payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),confirmed_at TEXT NOT NULL,
 PRIMARY KEY(entity_type,entity_id)
);
CREATE TABLE sync_conflict(
 id TEXT PRIMARY KEY,aggregate_key TEXT NOT NULL,
 base_json TEXT NOT NULL CHECK(json_valid(base_json)),local_json TEXT NOT NULL CHECK(json_valid(local_json)),remote_json TEXT NOT NULL CHECK(json_valid(remote_json)),
 state TEXT NOT NULL CHECK(state IN('open','resolved')),resolution_operation_id TEXT REFERENCES local_operation(operation_id),created_at TEXT NOT NULL,resolved_at TEXT
);
CREATE TABLE local_sync_status(ledger_id TEXT PRIMARY KEY REFERENCES ledger(id),last_successful_fetch_at TEXT,last_successful_push_at TEXT,last_error TEXT);
CREATE VIEW current_category_total AS SELECT ledger_id,category,SUM(balance_minor) AS amount_minor FROM account WHERE archived_at IS NULL GROUP BY ledger_id,category;
CREATE VIEW current_institution_total AS
 SELECT ledger_id,NULLIF(trim(institution),'') AS institution,
   SUM(CASE WHEN category='liability' THEN 0 ELSE balance_minor END) AS assets_minor,
   SUM(CASE WHEN category='liability' THEN balance_minor ELSE 0 END) AS debt_minor,
   SUM(CASE WHEN category='liability' THEN -balance_minor ELSE balance_minor END) AS net_minor
 FROM account WHERE archived_at IS NULL GROUP BY ledger_id,NULLIF(trim(institution),'');
CREATE VIEW annual_plan_totals AS SELECT plan_id,kind,SUM(amount_minor*CASE frequency WHEN 'monthly' THEN end_month-start_month+1 ELSE 1 END) AS amount_minor FROM plan_item GROUP BY plan_id,kind;
