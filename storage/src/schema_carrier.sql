-- Carrier database, schema version 1. Written from docs/proposals/storage-schema-v1.md section 3.
-- Gate 1 test harness only: not linked into the app, not reviewed.
PRAGMA user_version = 1;

-- Written once; never updated except by deletion.
CREATE TABLE carrier_rows(relay_key BLOB PRIMARY KEY, class INTEGER NOT NULL, starting_copies INTEGER NOT NULL,
  expires_ms INTEGER NOT NULL, ciphertext BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX carrier_expiry ON carrier_rows(expires_ms);
-- Everything that changes after acceptance (copies, last-copy flag, kind, acceptance time, own mark) is here.
CREATE TABLE carrier_state(relay_key BLOB PRIMARY KEY, kind INTEGER NOT NULL, copies_available INTEGER NOT NULL,
  copies_spent INTEGER NOT NULL, last_copy INTEGER NOT NULL, accepted_ms INTEGER NOT NULL, own_mark INTEGER NOT NULL,
  own_owner_kind INTEGER, own_owner_id BLOB, bytes INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX carrier_accept ON carrier_state(accepted_ms, relay_key);
CREATE INDEX carrier_own ON carrier_state(kind, accepted_ms) WHERE kind = 2;
CREATE INDEX carrier_owner ON carrier_state(own_owner_kind, own_owner_id) WHERE own_owner_id IS NOT NULL;

CREATE TABLE carrier_reservations(offer_id BLOB NOT NULL, entry INTEGER NOT NULL, relay_key BLOB NOT NULL, given INTEGER NOT NULL,
  PRIMARY KEY (offer_id, entry)) STRICT, WITHOUT ROWID;

CREATE TABLE carrier_counters(id INTEGER PRIMARY KEY CHECK (id = 1), carrier_rows INTEGER NOT NULL, carrier_bytes INTEGER NOT NULL,
  own_rows INTEGER NOT NULL, own_bytes INTEGER NOT NULL) STRICT;

CREATE TABLE carrier_meta(key TEXT PRIMARY KEY, ival INTEGER, bval BLOB) STRICT, WITHOUT ROWID;

-- The sender's effort stamp, carried unchanged (mesh v3.1 section 1.8). Stage 5b addition: the
-- proposal's schema has no place for it. Removed with the row.
CREATE TABLE carrier_stamps(relay_key BLOB PRIMARY KEY, stamp BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE TRIGGER carrier_stamps_cleanup AFTER DELETE ON carrier_rows
BEGIN DELETE FROM carrier_stamps WHERE relay_key = old.relay_key; END;
