-- Endpoint database, schema version 1. Written from docs/proposals/storage-schema-v1.md.
-- Gate 1 test harness only: not linked into the app, not reviewed.
PRAGMA user_version = 1;

CREATE TABLE meta(key TEXT PRIMARY KEY, ival INTEGER, bval BLOB) STRICT, WITHOUT ROWID;

CREATE TABLE identity(id INTEGER PRIMARY KEY CHECK (id = 1), identity_public BLOB NOT NULL, identity_private BLOB NOT NULL,
  registration_id INTEGER NOT NULL, next_prekey_id INTEGER NOT NULL, next_signed_prekey_id INTEGER NOT NULL,
  next_kyber_prekey_id INTEGER NOT NULL, created_ms INTEGER NOT NULL) STRICT;

CREATE TABLE prekeys(kind INTEGER NOT NULL, key_id INTEGER NOT NULL, record BLOB NOT NULL, created_ms INTEGER NOT NULL,
  replaced_ms INTEGER, PRIMARY KEY (kind, key_id)) STRICT, WITHOUT ROWID;
CREATE INDEX prekeys_replaced ON prekeys(replaced_ms) WHERE replaced_ms IS NOT NULL;

CREATE TABLE contacts(identity BLOB PRIMARY KEY, name TEXT NOT NULL, state INTEGER NOT NULL, verified INTEGER NOT NULL,
  recognition INTEGER NOT NULL, pair_week INTEGER NOT NULL, pair_secret BLOB NOT NULL, prev_secret BLOB,
  added_ms INTEGER NOT NULL, last_auth_ms INTEGER, finishing_since_ms INTEGER, route_group_id BLOB) STRICT, WITHOUT ROWID;
CREATE INDEX contacts_state ON contacts(state);

CREATE TABLE sessions(contact BLOB PRIMARY KEY, record BLOB NOT NULL, updated_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE pairing(attempt_id BLOB PRIMARY KEY, peer_identity BLOB NOT NULL, role INTEGER NOT NULL, state INTEGER NOT NULL,
  psk BLOB NOT NULL, handshake_hash BLOB NOT NULL, local_commitment BLOB NOT NULL, remote_commitment BLOB NOT NULL,
  signed_prekey_id INTEGER NOT NULL, kyber_prekey_id INTEGER NOT NULL, cached_kind03 BLOB, cached_kind04 BLOB,
  cached_ver INTEGER NOT NULL, deadline_ms INTEGER NOT NULL, ready_ms INTEGER) STRICT, WITHOUT ROWID;
CREATE INDEX pairing_deadline ON pairing(deadline_ms);

CREATE TABLE pairing_queue(attempt_id BLOB NOT NULL, seq INTEGER NOT NULL, link_id BLOB, packet BLOB NOT NULL,
  packet_ver INTEGER NOT NULL, handed INTEGER NOT NULL, PRIMARY KEY (attempt_id, seq)) STRICT, WITHOUT ROWID;

CREATE TABLE friend_requests(request_id BLOB PRIMARY KEY, direction INTEGER NOT NULL, peer_identity BLOB NOT NULL,
  state INTEGER NOT NULL, display_name TEXT NOT NULL, starting_week INTEGER NOT NULL, created_ms INTEGER NOT NULL,
  expires_ms INTEGER NOT NULL, retain_until_ms INTEGER NOT NULL, pair_secret BLOB NOT NULL, request_bytes BLOB NOT NULL,
  request_ver INTEGER NOT NULL, accept_bytes BLOB, accept_ver INTEGER, cached_kind03 BLOB, cached_kind04 BLOB,
  cached_ver INTEGER, first_group_id BLOB NOT NULL, last_sent_ms INTEGER, pin_bundle_id INTEGER,
  pin_retain_until_ms INTEGER) STRICT, WITHOUT ROWID;
CREATE INDEX friend_requests_peer ON friend_requests(peer_identity);
CREATE INDEX friend_requests_retain ON friend_requests(retain_until_ms);

CREATE TABLE history(chat_id BLOB NOT NULL, seq INTEGER NOT NULL, message_id BLOB NOT NULL, direction INTEGER NOT NULL,
  sender BLOB, body BLOB NOT NULL, status INTEGER NOT NULL, hops_left INTEGER, route_receipt BLOB,
  created_ms INTEGER NOT NULL, received_ms INTEGER, attachment_id BLOB, PRIMARY KEY (chat_id, seq)) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX history_msg ON history(chat_id, message_id);
CREATE INDEX history_attachment ON history(attachment_id) WHERE attachment_id IS NOT NULL;

CREATE TABLE outbox(relay_key BLOB PRIMARY KEY, chat_id BLOB, message_id BLOB, class INTEGER NOT NULL,
  starting_copies INTEGER NOT NULL, created_ms INTEGER NOT NULL, expires_ms INTEGER NOT NULL, envelope BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX outbox_expiry ON outbox(expires_ms);
CREATE INDEX outbox_page ON outbox(created_ms, relay_key);
CREATE INDEX outbox_msg ON outbox(chat_id, message_id);
-- The fields that change after the envelope is written live here, so changing them never rewrites the 64 KiB row.
CREATE TABLE outbox_state(relay_key BLOB PRIMARY KEY, copies_available INTEGER NOT NULL, copies_spent INTEGER NOT NULL,
  retired INTEGER NOT NULL, updated_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE outbox_reservations(offer_id BLOB NOT NULL, entry INTEGER NOT NULL, relay_key BLOB NOT NULL,
  given INTEGER NOT NULL, PRIMARY KEY (offer_id, entry)) STRICT, WITHOUT ROWID;
CREATE INDEX outbox_res_key ON outbox_reservations(relay_key);

CREATE TABLE received(sender BLOB NOT NULL, message_id BLOB NOT NULL, expires_ms INTEGER NOT NULL, receipt BLOB,
  receipt_ver INTEGER, receipt_sent_ms INTEGER, PRIMARY KEY (sender, message_id)) STRICT, WITHOUT ROWID;
CREATE INDEX received_expiry ON received(expires_ms);

CREATE TABLE seen_last_copies(relay_key BLOB PRIMARY KEY, seen_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX seen_by_time ON seen_last_copies(seen_ms);

CREATE TABLE group_log(group_id BLOB NOT NULL, event_hash BLOB NOT NULL, event BLOB NOT NULL, valid INTEGER NOT NULL,
  depth INTEGER NOT NULL, active_count_before INTEGER NOT NULL, by_super_admin INTEGER NOT NULL, applied INTEGER NOT NULL,
  received_ms INTEGER NOT NULL, waiting_since_ms INTEGER, PRIMARY KEY (group_id, event_hash)) STRICT, WITHOUT ROWID;
CREATE INDEX group_log_waiting ON group_log(group_id, applied, waiting_since_ms);
CREATE INDEX group_log_depth ON group_log(group_id, depth);

CREATE TABLE group_log_waiting_parents(group_id BLOB NOT NULL, missing_parent BLOB NOT NULL, event_hash BLOB NOT NULL,
  PRIMARY KEY (group_id, missing_parent, event_hash)) STRICT, WITHOUT ROWID;

CREATE TABLE group_state(group_id BLOB NOT NULL, kind INTEGER NOT NULL, key BLOB NOT NULL, a BLOB, b BLOB, c BLOB, d BLOB,
  n1 INTEGER, n2 INTEGER, flags INTEGER NOT NULL, PRIMARY KEY (group_id, kind, key)) STRICT, WITHOUT ROWID;
CREATE TABLE group_state_entries(group_id BLOB NOT NULL, struct_key BLOB NOT NULL, scope BLOB NOT NULL, role INTEGER NOT NULL,
  member BLOB NOT NULL, other BLOB, n1 INTEGER, PRIMARY KEY (group_id, struct_key, scope, role, member)) STRICT, WITHOUT ROWID;
CREATE TABLE group_state_text(group_id BLOB NOT NULL, struct_key BLOB NOT NULL, scope BLOB NOT NULL, reason TEXT NOT NULL,
  PRIMARY KEY (group_id, struct_key, scope)) STRICT, WITHOUT ROWID;
CREATE TABLE group_members(group_id BLOB NOT NULL, member BLOB NOT NULL, sponsor BLOB, joined_at BLOB NOT NULL,
  status INTEGER NOT NULL, revoked_by BLOB, is_admin INTEGER NOT NULL, depth INTEGER NOT NULL,
  PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID;
CREATE INDEX group_members_status ON group_members(group_id, status);
CREATE TABLE group_member_terms(group_id BLOB NOT NULL, member BLOB NOT NULL, term_no INTEGER NOT NULL, sponsor BLOB,
  joined_at BLOB NOT NULL, revocation BLOB NOT NULL, PRIMARY KEY (group_id, member, term_no)) STRICT, WITHOUT ROWID;
CREATE TABLE group_heads(group_id BLOB NOT NULL, head BLOB NOT NULL, PRIMARY KEY (group_id, head)) STRICT, WITHOUT ROWID;

CREATE TABLE group_sessions(group_id BLOB NOT NULL, member BLOB NOT NULL, record BLOB NOT NULL, updated_ms INTEGER NOT NULL,
  provisional INTEGER NOT NULL, chosen_base_key BLOB, retiring INTEGER NOT NULL, PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID;
CREATE INDEX group_sessions_member ON group_sessions(member);

CREATE TABLE group_prekeys(group_id BLOB NOT NULL, bundle_id INTEGER NOT NULL, purpose INTEGER NOT NULL,
  signed_prekey_id INTEGER NOT NULL, kyber_prekey_id INTEGER NOT NULL, signed_record BLOB NOT NULL, kyber_record BLOB NOT NULL,
  bundle_bytes BLOB NOT NULL, bundle_ver INTEGER NOT NULL, created_ms INTEGER NOT NULL, replaced_ms INTEGER,
  pinned_until_ms INTEGER, PRIMARY KEY (group_id, bundle_id)) STRICT, WITHOUT ROWID;
CREATE INDEX group_prekeys_sweep ON group_prekeys(replaced_ms, pinned_until_ms);
CREATE TABLE group_used_base_keys(group_id BLOB NOT NULL, bundle_id INTEGER NOT NULL, member BLOB NOT NULL, base_key BLOB NOT NULL,
  used_ms INTEGER NOT NULL, PRIMARY KEY (group_id, bundle_id, member, base_key)) STRICT, WITHOUT ROWID;

CREATE TABLE group_keys(group_id BLOB NOT NULL, member BLOB NOT NULL, generation INTEGER NOT NULL, own INTEGER NOT NULL,
  distribution_id BLOB NOT NULL, signing_public BLOB NOT NULL, sender_key_state BLOB NOT NULL, label_key BLOB NOT NULL,
  installed_ms INTEGER NOT NULL, superseded_ms INTEGER, PRIMARY KEY (group_id, member, generation)) STRICT, WITHOUT ROWID;
CREATE INDEX group_keys_sweep ON group_keys(superseded_ms) WHERE superseded_ms IS NOT NULL;

CREATE TABLE group_inboxes(group_id BLOB NOT NULL, member BLOB NOT NULL, kind INTEGER NOT NULL, generation INTEGER NOT NULL,
  key BLOB NOT NULL, added_ms INTEGER NOT NULL, replaced_ms INTEGER, PRIMARY KEY (group_id, member, kind, generation)) STRICT, WITHOUT ROWID;
CREATE INDEX group_inboxes_sweep ON group_inboxes(replaced_ms) WHERE replaced_ms IS NOT NULL;

CREATE TABLE group_pending(group_id BLOB NOT NULL, recipient BLOB NOT NULL, tag INTEGER NOT NULL, kind INTEGER NOT NULL,
  message BLOB NOT NULL, message_ver INTEGER NOT NULL, created_ms INTEGER NOT NULL, last_sent_ms INTEGER,
  resend_count INTEGER NOT NULL, PRIMARY KEY (group_id, recipient, tag, kind)) STRICT, WITHOUT ROWID;
CREATE INDEX group_pending_age ON group_pending(created_ms);
CREATE TABLE group_pending_counts(sender BLOB NOT NULL, hour INTEGER NOT NULL, processed INTEGER NOT NULL,
  PRIMARY KEY (sender, hour)) STRICT, WITHOUT ROWID;

CREATE TABLE group_accepted(sender BLOB NOT NULL, group_id BLOB NOT NULL, generation INTEGER NOT NULL, digest_count INTEGER NOT NULL,
  digests BLOB NOT NULL, ack BLOB NOT NULL, ack_ver INTEGER NOT NULL, distribution_id BLOB NOT NULL, signing_public BLOB NOT NULL,
  latest_creation_ms INTEGER NOT NULL, ack_sent_ms INTEGER, PRIMARY KEY (sender, group_id, generation)) STRICT, WITHOUT ROWID;
CREATE INDEX group_accepted_expiry ON group_accepted(latest_creation_ms);
CREATE TABLE group_accepted_highest(group_id BLOB NOT NULL, sender BLOB NOT NULL, highest_generation INTEGER NOT NULL,
  PRIMARY KEY (group_id, sender)) STRICT, WITHOUT ROWID;

CREATE TABLE attachments(attachment_id BLOB PRIMARY KEY, chat_id BLOB NOT NULL, state INTEGER NOT NULL, kind INTEGER NOT NULL,
  plaintext_size INTEGER NOT NULL, encrypted_size INTEGER NOT NULL, segment_count INTEGER NOT NULL, manifest BLOB NOT NULL,
  manifest_ver INTEGER NOT NULL, charged_bytes INTEGER NOT NULL, file_name BLOB NOT NULL, final_name BLOB, ranges BLOB NOT NULL,
  failure_count INTEGER NOT NULL, created_ms INTEGER NOT NULL, accepted_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX attachments_chat ON attachments(chat_id);
CREATE INDEX attachments_state ON attachments(state);

CREATE TABLE profile(id INTEGER PRIMARY KEY CHECK (id = 1), display_name TEXT NOT NULL, colour INTEGER NOT NULL,
  onboarded INTEGER NOT NULL, recognition_enabled INTEGER NOT NULL, refuse_when_full INTEGER NOT NULL, updated_ms INTEGER NOT NULL) STRICT;

CREATE TABLE work_records(relay_key BLOB PRIMARY KEY, state INTEGER NOT NULL, created_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX work_created ON work_records(created_ms);

CREATE TABLE group_received(group_id BLOB NOT NULL, sender BLOB NOT NULL, generation INTEGER NOT NULL, iteration INTEGER NOT NULL,
  creation_ms INTEGER NOT NULL, PRIMARY KEY (group_id, sender, generation, iteration)) STRICT, WITHOUT ROWID;
CREATE INDEX group_received_expiry ON group_received(creation_ms);

CREATE TABLE rate_counters(scope INTEGER NOT NULL, subject BLOB NOT NULL, window INTEGER NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY (scope, subject, window)) STRICT, WITHOUT ROWID;

CREATE TABLE epoch_state(id INTEGER PRIMARY KEY CHECK (id = 1), epoch INTEGER NOT NULL, eligible_count INTEGER NOT NULL,
  share INTEGER NOT NULL, cursor_identity BLOB, shared_inner_used INTEGER NOT NULL, shared_outer_used INTEGER NOT NULL,
  outer_saved_ms INTEGER NOT NULL, rollover_cursor BLOB, rollover_done INTEGER NOT NULL) STRICT;
CREATE TABLE epoch_shares(identity BLOB PRIMARY KEY, share INTEGER NOT NULL, inner_used INTEGER NOT NULL,
  reserved_outer INTEGER NOT NULL, reserved_outer_used INTEGER NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE pins(bundle_id INTEGER NOT NULL, group_id BLOB NOT NULL, request_id BLOB NOT NULL, retain_until_ms INTEGER NOT NULL,
  PRIMARY KEY (group_id, bundle_id)) STRICT, WITHOUT ROWID;

CREATE TABLE pending_inputs(input_id BLOB PRIMARY KEY, group_id BLOB NOT NULL, sender BLOB NOT NULL, kind INTEGER NOT NULL,
  bytes BLOB NOT NULL, bytes_ver INTEGER NOT NULL, created_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX pending_inputs_age ON pending_inputs(created_ms);

CREATE TABLE catchup_served(group_id BLOB NOT NULL, member BLOB NOT NULL, setup_digest BLOB NOT NULL, reply BLOB NOT NULL,
  reply_ver INTEGER NOT NULL, created_ms INTEGER NOT NULL, deadline_ms INTEGER NOT NULL, reply_sent_ms INTEGER,
  PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID;
CREATE INDEX catchup_served_deadline ON catchup_served(deadline_ms);
CREATE TABLE catchup_requested(group_id BLOB NOT NULL, member BLOB NOT NULL, setup BLOB NOT NULL, setup_ver INTEGER NOT NULL,
  base_key BLOB NOT NULL, retry_count INTEGER NOT NULL, last_sent_ms INTEGER NOT NULL, deadline_ms INTEGER NOT NULL,
  PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID;

CREATE TABLE retirements(subject_kind INTEGER NOT NULL, subject_id BLOB NOT NULL, phase INTEGER NOT NULL, generation INTEGER NOT NULL,
  started_ms INTEGER NOT NULL, cursor_table INTEGER, cursor_key BLOB, PRIMARY KEY (subject_kind, subject_id)) STRICT, WITHOUT ROWID;

CREATE TABLE file_delete_intents(file_name BLOB PRIMARY KEY, marked_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE scramble_handled(group_id BLOB NOT NULL, command_id BLOB NOT NULL, handled_ms INTEGER NOT NULL, expires_ms INTEGER NOT NULL,
  PRIMARY KEY (group_id, command_id)) STRICT, WITHOUT ROWID;
CREATE INDEX scramble_expiry ON scramble_handled(expires_ms);

CREATE TABLE temp_group_offers(offer_id BLOB PRIMARY KEY, original_group BLOB NOT NULL, new_group BLOB NOT NULL, kind INTEGER NOT NULL,
  state INTEGER NOT NULL, from_member BLOB NOT NULL, created_ms INTEGER NOT NULL, deadline_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX temp_offers_deadline ON temp_group_offers(deadline_ms);

CREATE TABLE join_requests(group_id BLOB NOT NULL, candidate BLOB NOT NULL, attempt_id BLOB NOT NULL, request BLOB NOT NULL, request_ver INTEGER NOT NULL,
  state INTEGER NOT NULL, created_ms INTEGER NOT NULL, deadline_ms INTEGER NOT NULL, evidence_until_ms INTEGER NOT NULL,
  PRIMARY KEY (group_id, candidate, attempt_id)) STRICT, WITHOUT ROWID;
CREATE INDEX join_requests_evidence ON join_requests(evidence_until_ms);

-- DRAFT for owner review: the settings a new group's Genesis uses (storage-schema-v1.md, next to join_requests).
CREATE TABLE group_create(group_id BLOB PRIMARY KEY, settings BLOB NOT NULL, settings_ver INTEGER NOT NULL, created_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID;
