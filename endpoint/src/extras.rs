//! Message extras, phase 1: text with a reply and/or "forwarded" flag, and reactions.
//!
//! The byte layouts are written in `docs/proposals/message-extras-v1.md` ("Phase 1 formats").
//! They sit inside the existing `YEP1` (kinds 07 and 08) and `YGM1` (kinds 4 and 5) encryption and
//! add no cryptography. Parsing is strict: bad lengths, unknown flags, bad UTF-8, control
//! characters and trailing bytes are all refused.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const FLAG_FORWARDED: u8 = 1;
pub const FLAG_REPLY: u8 = 2;
pub const MAX_TEXT: usize = 4096;
pub const MAX_QUOTE_BYTES: usize = 400;
pub const MAX_QUOTE_CHARS: usize = 100;
pub const MAX_EMOJI_BYTES: usize = 64;
pub const MAX_EMOJI_CHARS: usize = 16;

/// A reply's target and the sender's copy of what it said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// The ID of the message answered (hex in the stored form).
    pub target: [u8; 16],
    pub quote: String,
}

/// Decoded text with extras.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extras {
    pub forwarded: bool,
    pub reply: Option<Reply>,
    pub text: String,
}

/// Decoded reaction. An empty `emoji` takes the sender's reaction away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub target: [u8; 16],
    pub emoji: String,
}

fn clean(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
}

pub fn check_quote(quote: &str) -> Result<()> {
    ensure!(
        quote.len() <= MAX_QUOTE_BYTES && quote.chars().count() <= MAX_QUOTE_CHARS && clean(quote),
        "invalid quote"
    );
    Ok(())
}

/// One emoji: a single base (a symbol or pictograph, a flag made of two regional indicators, or a keycap
/// such as `1` + `FE0F` + `20E3`), then any variation selectors, skin tones and tag characters, optionally
/// joined to more of the same by zero-width joiners (families, professions). Two emoji side by side, text
/// and anything longer are refused. No dependency is needed: the rule is on code points.
pub fn check_emoji(emoji: &str) -> Result<()> {
    ensure!(
        emoji.len() <= MAX_EMOJI_BYTES
            && emoji.chars().count() <= MAX_EMOJI_CHARS
            && one_emoji(emoji),
        "invalid emoji"
    );
    Ok(())
}

fn is_modifier(c: char) -> bool {
    matches!(c as u32, 0xFE0E | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}
fn is_regional(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}
fn is_base(c: char) -> bool {
    let n = c as u32;
    !c.is_control()
        && !c.is_whitespace()
        && !is_modifier(c)
        && n != 0x200D
        && matches!(
            n,
            0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x24C2 | 0x2190..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF
        )
}

fn one_emoji(s: &str) -> bool {
    let mut it = s.chars().peekable();
    let mut parts = 0;
    loop {
        let Some(first) = it.next() else { return false };
        if first.is_ascii_digit() || first == '#' || first == '*' {
            // A keycap: the key, an optional FE0F, then 20E3.
            if it.peek() == Some(&'\u{FE0F}') {
                it.next();
            }
            if it.next() != Some('\u{20E3}') {
                return false;
            }
        } else if is_regional(first) {
            match it.next() {
                Some(second) if is_regional(second) => {}
                _ => return false,
            }
        } else if !is_base(first) {
            return false;
        }
        while it.peek().is_some_and(|c| is_modifier(*c)) {
            it.next();
        }
        parts += 1;
        match it.next() {
            None => return true,
            Some('\u{200D}') if parts < 8 => continue,
            _ => return false,
        }
    }
}

pub fn encode_extras(e: &Extras) -> Result<Vec<u8>> {
    ensure!(
        e.forwarded || e.reply.is_some(),
        "plain text uses the plain kind"
    );
    ensure!(
        !e.text.is_empty() && e.text.len() <= MAX_TEXT,
        "messages must be 1–4096 UTF-8 bytes"
    );
    let mut v = vec![
        (if e.forwarded { FLAG_FORWARDED } else { 0 })
            | (if e.reply.is_some() { FLAG_REPLY } else { 0 }),
    ];
    if let Some(r) = &e.reply {
        check_quote(&r.quote)?;
        v.extend_from_slice(&r.target);
        v.extend_from_slice(&(r.quote.len() as u16).to_be_bytes());
        v.extend_from_slice(r.quote.as_bytes());
    }
    v.extend_from_slice(&(e.text.len() as u32).to_be_bytes());
    v.extend_from_slice(e.text.as_bytes());
    Ok(v)
}

struct Rd<'a>(&'a [u8]);
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.0.len() >= n, "truncated");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
}

pub fn decode_extras(payload: &[u8]) -> Result<Extras> {
    let mut r = Rd(payload);
    let flags = r.take(1)?[0];
    ensure!(
        flags & !(FLAG_FORWARDED | FLAG_REPLY) == 0 && flags != 0,
        "unknown or empty flags"
    );
    let reply = if flags & FLAG_REPLY != 0 {
        let target: [u8; 16] = r.take(16)?.try_into()?;
        let n = u16::from_be_bytes(r.take(2)?.try_into()?) as usize;
        ensure!(n <= MAX_QUOTE_BYTES, "quote too long");
        let quote = std::str::from_utf8(r.take(n)?)?.to_owned();
        check_quote(&quote)?;
        Some(Reply { target, quote })
    } else {
        None
    };
    let n = u32::from_be_bytes(r.take(4)?.try_into()?) as usize;
    ensure!((1..=MAX_TEXT).contains(&n), "invalid text length");
    let text = std::str::from_utf8(r.take(n)?)?.to_owned();
    ensure!(r.0.is_empty(), "trailing bytes");
    Ok(Extras {
        forwarded: flags & FLAG_FORWARDED != 0,
        reply,
        text,
    })
}

pub fn encode_reaction(target: &[u8; 16], emoji: &str) -> Result<Vec<u8>> {
    if !emoji.is_empty() {
        check_emoji(emoji)?;
    }
    let mut v = target.to_vec();
    v.push(emoji.len() as u8);
    v.extend_from_slice(emoji.as_bytes());
    Ok(v)
}

pub fn decode_reaction(payload: &[u8]) -> Result<Reaction> {
    let mut r = Rd(payload);
    let target: [u8; 16] = r.take(16)?.try_into()?;
    let n = r.take(1)?[0] as usize;
    ensure!(n <= MAX_EMOJI_BYTES, "emoji too long");
    let emoji = std::str::from_utf8(r.take(n)?)?.to_owned();
    if !emoji.is_empty() {
        check_emoji(&emoji)?;
    }
    ensure!(r.0.is_empty(), "trailing bytes");
    Ok(Reaction { target, emoji })
}

/// One person's reaction on a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reacted {
    /// "me" in a one-to-one chat for the phone's owner, "them" for the contact, or a member key in hex.
    pub who: String,
    pub emoji: String,
    /// The creation time of the reaction message; a newer one replaces an older one.
    pub at: u64,
}

/// Sets, replaces or removes `who`'s reaction. An older reaction than the one held is ignored.
pub fn apply_reaction(list: &mut Vec<Reacted>, who: &str, emoji: &str, at: u64) {
    if let Some(i) = list.iter().position(|r| r.who == who) {
        if list[i].at > at {
            return;
        }
        list.remove(i);
    }
    if !emoji.is_empty() {
        list.push(Reacted {
            who: who.to_owned(),
            emoji: emoji.to_owned(),
            at,
        });
    }
}

/// A reaction held until its message arrives.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pending {
    /// The chat it arrived in: a contact ID or a group ID.
    pub chat: String,
    pub target: String,
    pub who: String,
    pub emoji: String,
    pub at: u64,
    pub received: u64,
}

pub const PENDING_MAX_AGE_MS: u64 = 7 * 86_400_000;
pub const PENDING_MAX: usize = 256;
pub const PENDING_MAX_PER_TARGET: usize = 32;

/// Holds `p` for later. Drops expired entries first; the oldest goes when the list is full.
/// A newer reaction from the same person on the same target replaces the older one.
pub fn hold_pending(list: &mut Vec<Pending>, p: Pending, now: u64) {
    expire_pending(list, now);
    if let Some(i) = list
        .iter()
        .position(|x| x.chat == p.chat && x.target == p.target && x.who == p.who)
    {
        if list[i].at > p.at {
            return;
        }
        list.remove(i);
    }
    if list
        .iter()
        .filter(|x| x.chat == p.chat && x.target == p.target)
        .count()
        >= PENDING_MAX_PER_TARGET
    {
        return;
    }
    while list.len() >= PENDING_MAX {
        list.remove(0);
    }
    list.push(p);
}

pub fn expire_pending(list: &mut Vec<Pending>, now: u64) {
    list.retain(|p| now.saturating_sub(p.received) < PENDING_MAX_AGE_MS);
}

/// Takes the pending reactions for a message that has just arrived.
pub fn take_pending(list: &mut Vec<Pending>, chat: &str, target: &str, now: u64) -> Vec<Pending> {
    expire_pending(list, now);
    let (mine, rest): (Vec<_>, Vec<_>) = list
        .drain(..)
        .partition(|p| p.chat == chat && p.target == target);
    *list = rest;
    mine
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply() -> Extras {
        Extras {
            forwarded: false,
            reply: Some(Reply {
                target: [7; 16],
                quote: "hello there".into(),
            }),
            text: "answer".into(),
        }
    }

    #[test]
    fn extras_round_trip() {
        for e in [
            reply(),
            Extras {
                forwarded: true,
                reply: None,
                text: "fwd".into(),
            },
            Extras {
                forwarded: true,
                ..reply()
            },
        ] {
            assert_eq!(decode_extras(&encode_extras(&e).unwrap()).unwrap(), e);
        }
    }

    #[test]
    fn extras_layout_is_exact() {
        let b = encode_extras(&reply()).unwrap();
        assert_eq!(b[0], FLAG_REPLY);
        assert_eq!(&b[1..17], &[7; 16]);
        assert_eq!(&b[17..19], &[0, 11]);
        assert_eq!(&b[19..30], b"hello there");
        assert_eq!(&b[30..34], &[0, 0, 0, 6]);
        assert_eq!(&b[34..], b"answer");
    }

    #[test]
    fn extras_refusals() {
        let good = encode_extras(&reply()).unwrap();
        let mut trailing = good.clone();
        trailing.push(0);
        assert!(decode_extras(&trailing).is_err());
        assert!(decode_extras(&good[..good.len() - 1]).is_err());
        let mut unknown = good.clone();
        unknown[0] |= 4;
        assert!(decode_extras(&unknown).is_err());
        let mut none = good.clone();
        none[0] = 0;
        assert!(decode_extras(&none).is_err());
        assert!(decode_extras(&[]).is_err());
        // plain text must not use the extras kind
        assert!(
            encode_extras(&Extras {
                forwarded: false,
                reply: None,
                text: "x".into()
            })
            .is_err()
        );
        // empty text, over-long quote, control characters, bad UTF-8
        assert!(
            encode_extras(&Extras {
                text: String::new(),
                ..reply()
            })
            .is_err()
        );
        let mut long = reply();
        long.reply.as_mut().unwrap().quote = "a".repeat(101);
        assert!(encode_extras(&long).is_err());
        let mut ctl = reply();
        ctl.reply.as_mut().unwrap().quote = "a\u{0}b".into();
        assert!(encode_extras(&ctl).is_err());
        let mut bad = good.clone();
        bad[19] = 0xff;
        assert!(decode_extras(&bad).is_err());
        // a quote length claiming more than the maximum
        let mut big = good.clone();
        big[17] = 0x02;
        assert!(decode_extras(&big).is_err());
    }

    #[test]
    fn reaction_round_trip_and_refusals() {
        let b = encode_reaction(&[9; 16], "👍").unwrap();
        assert_eq!(b.len(), 16 + 1 + 4);
        assert_eq!(
            decode_reaction(&b).unwrap(),
            Reaction {
                target: [9; 16],
                emoji: "👍".into()
            }
        );
        let remove = encode_reaction(&[9; 16], "").unwrap();
        assert_eq!(decode_reaction(&remove).unwrap().emoji, "");
        let mut trailing = b.clone();
        trailing.push(1);
        assert!(decode_reaction(&trailing).is_err());
        assert!(decode_reaction(&b[..b.len() - 1]).is_err());
        assert!(decode_reaction(&b[..10]).is_err());
        assert!(encode_reaction(&[9; 16], "a b").is_err());
        assert!(encode_reaction(&[9; 16], "123456789").is_err());
        let mut bad = vec![0u8; 16];
        bad.push(33);
        bad.extend(vec![b'a'; 33]);
        assert!(decode_reaction(&bad).is_err());
        let mut ctl = vec![0u8; 16];
        ctl.push(1);
        ctl.push(7);
        assert!(decode_reaction(&ctl).is_err());
    }

    #[test]
    fn any_single_emoji_is_accepted_and_anything_longer_is_refused() {
        for ok in [
            "👍",
            "❤️",
            "❤",
            "😂",
            "🙏",
            "👍🏽",
            "🇬🇧",
            "🏴󠁧󠁢󠁥󠁮󠁧󠁿",
            "1️⃣",
            "#️⃣",
            "*️⃣",
            "👨‍👩‍👧‍👦",
            "👨🏽‍👩🏽‍👧🏽‍👦🏽",
            "🧑🏿‍🚀",
            "🏳️‍🌈",
            "🫠",
            "©️",
            "™️",
            "✈️",
            "🧑‍❤️‍💋‍🧑",
        ] {
            assert!(check_emoji(ok).is_ok(), "{ok} should be accepted");
            assert_eq!(
                decode_reaction(&encode_reaction(&[1; 16], ok).unwrap())
                    .unwrap()
                    .emoji,
                ok
            );
        }
        for bad in [
            "👍👍",
            "👍a",
            "a",
            "ab",
            "hello",
            "👍 ",
            " 👍",
            "👍\n",
            "🇬",
            "🇬🇧🇫🇷",
            "1",
            "1️",
            "👍\u{200D}",
            "\u{200D}👍",
            "\u{FE0F}",
            "🏽",
            "😀😀😀",
            "👨‍👩‍👧‍👦👨‍👩‍👧‍👦",
            "\u{7}",
            "<b>",
            "👍.",
        ] {
            assert!(check_emoji(bad).is_err(), "{bad:?} should be refused");
        }
        // Too many joined parts, even if each is an emoji.
        assert!(check_emoji(&["👍"; 9].join("\u{200D}")).is_err());
        // The empty string is only valid as "remove my reaction".
        assert!(encode_reaction(&[1; 16], "").is_ok());
    }

    #[test]
    fn one_reaction_per_person_and_newer_wins() {
        let mut l = Vec::new();
        apply_reaction(&mut l, "a", "👍", 10);
        apply_reaction(&mut l, "b", "❤", 11);
        apply_reaction(&mut l, "a", "😂", 12);
        assert_eq!(l.len(), 2);
        assert_eq!(l.iter().find(|r| r.who == "a").unwrap().emoji, "😂");
        apply_reaction(&mut l, "a", "👍", 5); // late and older: ignored
        assert_eq!(l.iter().find(|r| r.who == "a").unwrap().emoji, "😂");
        apply_reaction(&mut l, "a", "", 13);
        assert!(l.iter().all(|r| r.who != "a"));
    }

    fn p(target: &str, who: &str, at: u64, received: u64) -> Pending {
        Pending {
            chat: "c".into(),
            target: target.into(),
            who: who.into(),
            emoji: "👍".into(),
            at,
            received,
        }
    }

    #[test]
    fn pending_expires_after_seven_days_and_is_bounded() {
        let mut l = Vec::new();
        hold_pending(&mut l, p("t", "a", 1, 1_000), 1_000);
        assert_eq!(
            take_pending(&mut l.clone(), "c", "t", 1_000 + PENDING_MAX_AGE_MS - 1).len(),
            1
        );
        assert!(take_pending(&mut l, "c", "t", 1_000 + PENDING_MAX_AGE_MS).is_empty());
        for i in 0..300u64 {
            hold_pending(&mut l, p(&format!("t{i}"), "a", i, 5), 5);
        }
        assert_eq!(l.len(), PENDING_MAX);
        for i in 0..40u64 {
            hold_pending(&mut l, p("same", &format!("w{i}"), i, 5), 5);
        }
        assert_eq!(
            l.iter().filter(|x| x.target == "same").count(),
            PENDING_MAX_PER_TARGET
        );
    }

    #[test]
    fn pending_is_taken_once_and_only_for_its_chat() {
        let mut l = Vec::new();
        hold_pending(&mut l, p("t", "a", 1, 1), 1);
        assert!(take_pending(&mut l, "other", "t", 2).is_empty());
        assert_eq!(take_pending(&mut l, "c", "t", 2).len(), 1);
        assert!(take_pending(&mut l, "c", "t", 2).is_empty());
    }
}
