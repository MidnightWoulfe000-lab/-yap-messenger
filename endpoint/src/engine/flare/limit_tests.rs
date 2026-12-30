//! The limits of friends flares (flare engine specification 6.3.5 and 6.3.7). Real envelopes
//! between two paired engines, with the thousands of records, the receipt rows and the 64 friends
//! made up directly in the state.
use super::*;

const T: u64 = 1_800_000_000_000;

fn call(s: &mut State, op: &str, args: Value, now: u64) -> Result<Value> {
    let (next, data) = futures::executor::block_on(transact(Some(s.clone()), op, &args, now))?;
    *s = next;
    Ok(data)
}

fn new_state() -> State {
    futures::executor::block_on(transact(None, "init", &json!({}), T))
        .unwrap()
        .0
}

struct Duo {
    a: State,
    b: State,
    /// B's ID on A, and A's ID on B.
    to: String,
    from: String,
    next_id: u8,
    /// B's clock.
    now: u64,
}

/// Two paired engines with Flare on, unless `b_allowed` is false (B's host has never spoken).
fn duo_with(b_allowed: bool) -> Duo {
    let (mut a, mut b) = (new_state(), new_state());
    let qr = |s: &State| s.view().unwrap()["offer"]["qr"].clone();
    let (qr_a, qr_b) = (qr(&a), qr(&b));
    call(&mut a, "scan", json!({"qr":qr_b,"name":"Bob"}), T).unwrap();
    call(&mut b, "scan", json!({"qr":qr_a,"name":"Alice"}), T).unwrap();
    let tick = |s: &mut State| {
        call(s, "pair_tick", json!({"links":[1],"my_name":"N"}), T).unwrap()["frames"]
            .as_array()
            .unwrap()
            .clone()
    };
    let mut to_b = tick(&mut a);
    let mut to_a = tick(&mut b);
    for _ in 0..100 {
        for (queue, side, back) in [(&mut to_b, &mut b, &mut to_a)] {
            for f in std::mem::take(queue) {
                let args = json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"N"});
                if let Ok(d) = call(side, "link_frame", args, T) {
                    back.extend(d["frames"].as_array().unwrap().clone());
                }
            }
        }
        for f in std::mem::take(&mut to_a) {
            let args = json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"N"});
            if let Ok(d) = call(&mut a, "link_frame", args, T) {
                to_b.extend(d["frames"].as_array().unwrap().clone());
            }
        }
        if to_a.is_empty() && to_b.is_empty() {
            break;
        }
    }
    let to = a.contacts.keys().next().unwrap().clone();
    let from = b.contacts.keys().next().unwrap().clone();
    a.flares.allowed = true;
    b.flares.allowed = b_allowed;
    a.outbox.clear();
    b.outbox.clear();
    let mut duo = Duo {
        a,
        b,
        to,
        from,
        next_id: 0,
        now: T,
    };
    // The first message each way finishes the session set-up.
    let hello = duo.message();
    duo.receive(&hello).unwrap();
    duo.clear_records();
    duo
}

fn duo() -> Duo {
    duo_with(true)
}

struct Envelopes {
    id: [u8; 16],
    manifest: Vec<u8>,
    pieces: Vec<Vec<u8>>,
}

impl Duo {
    fn clear_records(&mut self) {
        self.b.texts.clear();
        self.b.outbox.clear();
        self.a.outbox.clear();
        self.b.retry_windows.clear();
    }

    /// The bytes of everything A has queued, by kind, taken out of its outbox.
    fn take(&mut self) -> Vec<(u8, Vec<u8>)> {
        std::mem::take(&mut self.a.outbox)
            .into_values()
            .map(|p| (p.kind, p.bytes.0))
            .collect()
    }

    fn message(&mut self) -> Vec<u8> {
        let args = json!({"contact":self.to,"text":"hi"});
        call(&mut self.a, "send", args, T).unwrap();
        self.a.messages.clear();
        self.take().remove(0).1
    }

    /// A clip (5 pieces) with a new ID, as a flare (`kind` 9) or an ordinary attachment (5).
    fn attachment(&mut self, kind: u8) -> Envelopes {
        self.next_id += 1;
        let (id, key, nonce) = ([self.next_id; 16], [3u8; 32], [4u8; 19]);
        let plain = vec![7u8; 256_000];
        let encrypted = yap_core::attachment::encrypt(&key, &nonce, &plain);
        let m = yap_core::attachment::Manifest::new(plain.len(), &encrypted);
        let manifest = Yam1 {
            id,
            key,
            nonce,
            kind: 3,
            class: CLASS_SMALL,
            plaintext_size: plain.len() as u64,
            encrypted_size: encrypted.len() as u64,
            segments: m.segment_count as u32,
            sha256: m.encrypted_sha256,
            voice_ms: 0,
            thumb: vec![],
            name: String::new(),
            mime: "video/mp4".into(),
        }
        .encode()
        .unwrap();
        let pieces: Vec<String> = encrypted
            .chunks(PIECE_MAX_BYTES)
            .enumerate()
            .map(|(n, c)| {
                bytes::encode(
                    &Piece {
                        id,
                        offset: (n * PIECE_MAX_BYTES) as u32,
                        total: encrypted.len() as u32,
                        bytes: c.to_vec(),
                    }
                    .encode(),
                )
            })
            .collect();
        let manifest = bytes::encode(&manifest);
        if kind == 9 {
            self.a.flares.jobs.clear();
            self.a.flares.last_post = 0;
            let args = json!({"flare":bytes::hex(&id),"manifest":manifest});
            call(&mut self.a, "flare_job_new", args, T).unwrap();
            let args = json!({"flare":bytes::hex(&id),"contact":self.to,
                "manifest":manifest,"pieces":pieces});
            assert_eq!(
                call(&mut self.a, "flare_send", args, T).unwrap()["result"],
                "queued"
            );
        } else {
            let args = json!({"contact":self.to,"manifest":manifest,"pieces":pieces});
            call(&mut self.a, "send_attachment", args, T).unwrap();
            self.a.messages.clear();
        }
        let mut out = Envelopes {
            id,
            manifest: Vec::new(),
            pieces: Vec::new(),
        };
        for (k, raw) in self.take() {
            if k == 6 {
                out.pieces.push(raw);
            } else {
                out.manifest = raw;
            }
        }
        assert_eq!(out.pieces.len(), 5);
        out
    }

    fn receive(&mut self, raw: &[u8]) -> Result<Value> {
        let args = json!({"bytes":bytes::encode(raw)});
        call(&mut self.b, "receive", args, self.now)
    }

    /// Acknowledged: an acceptance record and a receipt.
    fn accepted(&mut self, raw: &[u8]) {
        let before = self.b.texts.len();
        let data = self.receive(raw).unwrap();
        assert!(data["custody"].is_string(), "{data}");
        assert_eq!(self.b.texts.len(), before + 1);
    }

    /// Refused without acknowledgement and without any record.
    fn refused(&mut self, raw: &[u8]) {
        let (texts, rows, records) = (
            self.b.texts.len(),
            self.b.outbox.len(),
            self.b.flares.records.len(),
        );
        let data = self.receive(raw).unwrap();
        assert!(
            data["dropped"].is_string() && data["custody"].is_null(),
            "{data}"
        );
        assert_eq!(
            (
                self.b.texts.len(),
                self.b.outbox.len(),
                self.b.flares.records.len()
            ),
            (texts, rows, records)
        );
    }

    /// `n` made-up acceptance records of `class` under `contact`.
    fn pad(&mut self, contact: &str, n: usize, class: u8) {
        let start = self.b.texts.len();
        for i in start..start + n {
            self.b.texts.insert(
                format!("{contact}:pad:{i}"),
                Accepted {
                    digest: Bytes::default(),
                    response: Bytes::default(),
                    expires: T + LIFE_MS,
                    last_scheduled: 0,
                    route: 0,
                    class,
                    attachment: Bytes::default(),
                },
            );
        }
    }

    fn classed(&self) -> usize {
        self.b.texts.values().filter(|a| a.class != 0).count()
    }

    fn classes(&self) -> Vec<(u8, u8)> {
        let mut out: Vec<(u8, u8)> = self
            .b
            .texts
            .values()
            .filter(|a| !a.attachment.0.is_empty())
            .map(|a| (a.class, a.route))
            .collect();
        out.sort();
        out
    }

    /// Makes B's receipt rows number exactly `n`.
    fn receipts(&mut self, n: usize) {
        self.b.outbox.clear();
        for i in 0..n {
            self.b.outbox.insert(format!("receipt-{i}"), row(i, 2, 0));
        }
    }
}

fn row(n: usize, kind: u8, flare: u8) -> Pending {
    Pending {
        contact: "x".into(),
        bytes: Bytes::default(),
        key: Bytes((n as u64).to_be_bytes().to_vec()),
        kind,
        expires: T + LIFE_MS,
        created: T,
        last_sent: 0,
        attempts: 0,
        route: 0,
        flare: Bytes(if flare == 0 { vec![] } else { vec![flare; 16] }),
    }
}

// ------------------------------------------------------------------- the shared budget of 2,048

#[test]
fn the_2049th_flare_or_unknown_record_is_refused_and_ordinary_messages_are_not() {
    for padding in [1u8, 2] {
        let mut d = duo();
        let flare = d.attachment(9);
        let unknown = d.attachment(9);
        let another = d.attachment(9);
        // All flare records, or half of them unknown pieces (which stop at 1,024).
        d.pad("other", 1_023, 1);
        d.pad("another", 1_023, padding);
        d.accepted(&flare.manifest); // 2,047
        d.accepted(&unknown.pieces[0]); // 2,048
        assert_eq!(d.classed(), 2_048);
        d.refused(&flare.pieces[0]);
        d.refused(&unknown.pieces[1]);
        d.refused(&another.manifest);
        let text = d.message();
        d.accepted(&text);
    }
}

#[test]
fn ordinary_messages_keep_their_2048_records() {
    let mut d = duo();
    d.pad("other", 2_048, 1);
    d.pad("other", 2_047, 0);
    let first = d.message();
    let second = d.message();
    d.accepted(&first);
    assert_eq!(d.b.texts.len(), 4_096);
    d.refused(&second);
}

#[test]
fn unknown_pieces_stop_at_128_for_one_contact() {
    let mut d = duo();
    let flare = d.attachment(9);
    let from = d.from.clone();
    d.pad("other", 500, 2);
    d.pad(&from, 127, 2);
    d.accepted(&flare.pieces[0]);
    d.refused(&flare.pieces[1]);
    // Room again, and the same envelope is accepted.
    d.b.texts.remove(&format!("{from}:pad:500"));
    d.accepted(&flare.pieces[1]);
}

#[test]
fn unknown_pieces_stop_at_1024_on_the_phone() {
    let mut d = duo();
    let flare = d.attachment(9);
    for contact in 0..8 {
        d.pad(
            &format!("other-{contact}"),
            if contact == 7 { 127 } else { 128 },
            2,
        );
    }
    d.accepted(&flare.pieces[0]);
    d.refused(&flare.pieces[1]);
    // The manifest is class 1, and takes the first piece with it.
    d.accepted(&flare.manifest);
    d.accepted(&flare.pieces[1]);
}

#[test]
fn an_ordinary_manifest_takes_its_pieces_out_of_the_budget() {
    let mut d = duo();
    let ordinary = d.attachment(5);
    let other = d.attachment(9);
    let from = d.from.clone();
    d.pad(&from, 127, 2);
    d.accepted(&ordinary.pieces[0]);
    d.refused(&other.pieces[0]);
    d.accepted(&ordinary.manifest);
    assert_eq!(d.classed(), 127);
    d.accepted(&other.pieces[0]);
}

#[test]
fn a_flare_manifest_needs_room_for_itself_and_its_early_pieces() {
    let mut d = duo();
    let flare = d.attachment(9);
    d.pad("other", 2_046, 1);
    d.accepted(&flare.pieces[0]);
    d.accepted(&flare.pieces[1]);
    assert_eq!(d.classed(), 2_048);
    d.refused(&flare.manifest);
    assert_eq!(d.classes(), [(2, 0), (2, 0)]);
    let key =
        d.b.texts
            .keys()
            .find(|k| k.starts_with("other"))
            .unwrap()
            .clone();
    d.b.texts.remove(&key);
    d.accepted(&flare.manifest);
    assert_eq!(d.classes(), [(1, 0), (1, 0), (1, 1)]);
    assert_eq!(d.classed(), 2_048);
}

// ------------------------------------------------------------------- the control share of 32

#[test]
fn flare_and_unknown_receipts_stop_at_32_control_rows_and_ordinary_ones_do_not() {
    let mut d = duo();
    let flare = d.attachment(9);
    let unknown = d.attachment(9);
    d.receipts(31);
    d.accepted(&unknown.pieces[0]);
    assert_eq!(d.b.control_count(), 32);
    d.refused(&unknown.pieces[1]);
    d.refused(&flare.manifest);
    let text = d.message();
    d.accepted(&text);
    assert_eq!(d.b.control_count(), 33);
}

#[test]
fn a_regenerated_receipt_is_held_to_the_share_of_its_class_at_that_moment() {
    let mut d = duo();
    let flare = d.attachment(9);
    let ordinary = d.attachment(5);
    d.accepted(&flare.pieces[0]);
    d.accepted(&ordinary.pieces[0]);
    // Replays both pieces 20 seconds on and says which made a receipt row, with `rows` held.
    let replay = |d: &mut Duo, rows: usize| {
        d.now += 20_000;
        [&flare.pieces[0], &ordinary.pieces[0]].map(|p| {
            d.receipts(rows);
            assert_eq!(d.receive(p).unwrap()["duplicate"], true);
            d.b.control_count() == rows + 1
        })
    };
    // Both unknown.
    assert_eq!(replay(&mut d, 32), [false, false]);
    assert_eq!(replay(&mut d, 31), [true, true]);
    // One becomes a flare piece, the other ordinary; then a restart.
    d.receipts(0);
    d.accepted(&flare.manifest);
    d.accepted(&ordinary.manifest);
    d.b = serde_json::from_slice(&serde_json::to_vec(&d.b).unwrap()).unwrap();
    assert_eq!(replay(&mut d, 32), [false, true]);
    assert_eq!(replay(&mut d, 31), [true, true]);
}

// ------------------------------------------------------------------- the caps of 8 and 64

fn held(d: &mut Duo, contact: &str, n: usize, posted: u64) {
    for i in 0..n {
        let attachment = format!("{:032x}", d.b.flares.records.len() + i + 1_000);
        d.b.flares.records.insert(
            key(contact, &attachment),
            Record {
                contact: contact.to_owned(),
                attachment,
                state: RecordState::Live,
                hidden: false,
                off_hidden: false,
                posted: posted + i as u64,
                local: T + LIFE_MS,
                wire: T + LIFE_MS,
            },
        );
    }
}

fn record_of(d: &Duo, e: &Envelopes) -> RecordState {
    d.b.flares.records[&key(&d.from, &bytes::hex(&e.id))].state
}

#[test]
fn the_64th_held_flare_is_taken_and_the_65th_refused() {
    let mut d = duo();
    let (last, over) = (d.attachment(9), d.attachment(9));
    held(&mut d, "other", 63, T);
    d.accepted(&last.manifest);
    assert_eq!(record_of(&d, &last), RecordState::Live);
    d.accepted(&over.manifest);
    assert_eq!(record_of(&d, &over), RecordState::Refused);
}

#[test]
fn a_ninth_flare_evicts_the_oldest_unless_it_is_older_than_all_eight() {
    for (posted, expected, evicted) in [
        (T + 1_000, RecordState::Refused, 0),
        (T - 1_000, RecordState::Live, 1),
    ] {
        let mut d = duo();
        let ninth = d.attachment(9);
        let from = d.from.clone();
        held(&mut d, &from, 8, posted);
        let data = d.receive(&ninth.manifest).unwrap();
        assert_eq!(record_of(&d, &ninth), expected);
        // Nothing goes before the vault has found room.
        assert!(data["flare_delete"].is_null());
        let oldest = format!("{:032x}", 1_000);
        let mut gone = None;
        if evicted == 1 {
            gone =
                d.b.flare_outcome(&from, &bytes::hex(&ninth.id), FlareOutcome::Admitted);
            assert_eq!(gone.as_deref(), Some(oldest.as_str()));
        }
        assert_eq!(usize::from(gone.is_some()), evicted);
        assert_eq!(
            d.b.flares.records[&key(&from, &oldest)].state == RecordState::Deleted,
            evicted == 1
        );
    }
}

/// Spec 4.4 lists "no room" among the refusals, and deletes the oldest of eight only "otherwise".
#[test]
fn a_newcomer_the_vault_refuses_does_not_cost_a_held_flare() {
    let mut d = duo();
    let ninth = d.attachment(9);
    let from = d.from.clone();
    held(&mut d, &from, 8, T - 1_000);
    d.receive(&ninth.manifest).unwrap();
    d.b.flare_outcome(&from, &bytes::hex(&ninth.id), FlareOutcome::Refused);
    assert!(
        d.b.flares
            .records
            .values()
            .filter(|r| r.state == RecordState::Deleted)
            .count()
            == 0
    );
}

#[test]
fn before_the_host_has_spoken_a_flare_is_refused_and_recorded() {
    let mut d = duo_with(false);
    let flare = d.attachment(9);
    let data = d.receive(&flare.manifest).unwrap();
    assert!(data["attachment"].is_null());
    assert_eq!(record_of(&d, &flare), RecordState::Refused);
    assert_eq!(d.b.texts.len(), 1);
}

#[test]
fn a_kind_9_body_is_the_posting_time_and_exactly_one_manifest() {
    let mut d = duo();
    let e = d.attachment(9);
    let yam = Yam1 {
        id: e.id,
        key: [3; 32],
        nonce: [4; 19],
        kind: 1,
        class: CLASS_SMALL,
        plaintext_size: 10,
        encrypted_size: 26,
        segments: 1,
        sha256: [0; 32],
        voice_ms: 0,
        thumb: vec![],
        name: String::new(),
        mime: "image/webp".into(),
    }
    .encode()
    .unwrap();
    let mut body = flare_body(1_800_000_000, &yam);
    assert_eq!(body[..4], 1_800_000_000u32.to_be_bytes());
    let parsed = Manifest::parse(&body).unwrap();
    assert_eq!((parsed.posted_s, parsed.bytes), (1_800_000_000, yam));
    body.push(0);
    assert!(Manifest::parse(&body).is_err());
}

// ------------------------------------------------------------------- fan-out on synthetic lists

fn jobs(jobs: usize, friends: usize) -> State {
    let mut s = new_state();
    s.flares.allowed = true;
    for n in 0..jobs {
        s.flares.jobs.push(Job {
            flare: format!("{:032x}", n + 1),
            posted: T,
            expires: T + LIFE_MS,
            rows: 6,
            friends: (0..friends)
                .map(|i| FriendJob {
                    contact: format!("friend-{i:03}"),
                    fan: Fan::Waiting,
                    attempted: false,
                    tried: 0,
                })
                .collect(),
            last_tick: T,
        });
    }
    s
}

/// One turn every half minute: the scheduler chooses, the chosen friends' six rows are queued and
/// offered, and the rows of `online` friends are receipted before the next turn. Returns when
/// each friend of each job was started (in minutes after the post).
fn run(s: &mut State, minutes: u64, online: impl Fn(usize) -> bool) -> Vec<(usize, String, u64)> {
    let mut started = Vec::new();
    let mut serial = 0usize;
    for turn in 0..=minutes * 2 {
        let now = T + turn * 30_000;
        let next = s.flare_tick(&json!({"internet":true}), now).unwrap();
        for n in next["next"].as_array().unwrap() {
            let flare = n["flare"].as_str().unwrap().to_owned();
            let contact = n["contact"].as_str().unwrap().to_owned();
            let job = s.flares.jobs.iter().position(|j| j.flare == flare).unwrap();
            for _ in 0..6 {
                serial += 1;
                let mut p = row(serial, 6, job as u8 + 1);
                p.flare = Bytes(bytes::unhex(&flare).unwrap());
                p.contact = contact.clone();
                s.outbox.insert(format!("row-{serial}"), p);
            }
            s.flare_set_fan(&flare, &contact, Fan::InFlight);
            s.flare_attempted(&flare, &contact);
            started.push((job, contact, turn / 2));
        }
        assert!(s.flare_rows() <= ROW_ALLOWANCE);
        // Ordinary messages always keep the other half of the data rows.
        assert!(448 - s.flare_rows() >= 224);
        s.outbox
            .retain(|_, p| !online(p.contact[7..].parse().unwrap()));
    }
    started
}

fn count_of(s: &State, fan: Fan) -> usize {
    s.flares
        .jobs
        .iter()
        .flat_map(|j| &j.friends)
        .filter(|f| f.fan == fan)
        .count()
}

#[test]
fn friends_behind_37_offline_ones_are_sent_as_soon_as_the_ten_minutes_end() {
    let mut s = jobs(1, 64);
    let started = run(&mut s, 12, |i| i >= 37);
    assert_eq!(started.len(), 64);
    // The 37 offline friends fill 222 of the 224 rows, so the rest wait out the hold.
    assert!(
        started[37..]
            .iter()
            .all(|(_, _, at)| (10..=11).contains(at))
    );
    assert_eq!(count_of(&s, Fan::Done), 27);
    assert_eq!(count_of(&s, Fan::Unconfirmed), 37);
}

#[test]
fn four_jobs_of_64_offline_friends_are_all_started_in_seven_waves() {
    let mut s = jobs(4, 64);
    let started = run(&mut s, 80, |_| false);
    assert_eq!(started.len(), 256);
    // One from each job in turn.
    for (n, (job, _, _)) in started.iter().take(36).enumerate() {
        assert_eq!(*job, n % 4);
    }
    let last = started.iter().map(|(_, _, at)| *at).max().unwrap();
    assert!(
        (60..=66).contains(&last),
        "the last friend started at {last}"
    );
    assert_eq!(count_of(&s, Fan::Unconfirmed), 256);
    assert_eq!(s.flare_rows(), 0);
}

/// The round robin alone: no endpoint has this many contacts.
#[test]
fn a_hundred_offline_friends_all_get_a_turn() {
    let mut s = jobs(1, 100);
    let started = run(&mut s, 35, |_| false);
    // 37 fit in the 224 rows at a time, so three waves ten minutes apart.
    assert_eq!(started.len(), 100);
    assert_eq!(started.iter().filter(|(_, _, at)| *at < 10).count(), 37);
    assert!(started.iter().all(|(_, _, at)| *at <= 22));
    assert_eq!(count_of(&s, Fan::Unconfirmed), 100);
}

#[test]
fn a_friend_still_waiting_is_given_up_at_two_hours_and_not_before() {
    let mut s = jobs(1, 1);
    for i in 0..ROW_ALLOWANCE {
        s.outbox.insert(format!("pad-{i}"), row(i, 6, 9));
    }
    s.flare_tick(&json!({"internet":true}), T + NOT_STARTED_MS - 1)
        .unwrap();
    assert_eq!(count_of(&s, Fan::Waiting), 1);
    s.flare_tick(&json!({"internet":true}), T + NOT_STARTED_MS)
        .unwrap();
    assert_eq!(count_of(&s, Fan::Unconfirmed), 1);
}
