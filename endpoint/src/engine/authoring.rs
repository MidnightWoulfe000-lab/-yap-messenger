//! Making a group, and authoring governance events from this phone (group mechanics §3, §5).
//!
//! `group_create` makes the pending group the first founder shows a code for; the second
//! founder's join request, arriving on the pairing link, becomes the signed `Genesis`. The
//! other operations make one signed event each (`approve`, `admit`, `propose_revoke`,
//! `vote_revoke`), add it to this phone's log and send it to the group when this phone holds a
//! sending key.
//!
//! Gap, stated: `approve` and `admit` carry the proposal's age as the caller reads it (the age
//! counter). Nothing here measures that age; the host or test passes `age_ms`.
use super::group_keys::hex_to_32;
use super::*;
use yap_groups::{Body, Event, GroupId, Identity, Origin, Settings};

/// What the first founder chose, kept until the second founder's request arrives.
#[derive(Clone, Serialize, Deserialize)]
pub struct Creating {
    pub minutes: u64,
    pub independent_approval: bool,
    pub group_revoking: bool,
    pub group_scramble: bool,
    pub rejection_review: bool,
}

impl Creating {
    pub fn settings(&self) -> Result<Settings> {
        Settings::new(
            self.minutes,
            self.independent_approval,
            self.group_revoking,
            self.group_scramble,
            self.rejection_review,
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))
    }
}

impl State {
    /// Starts a group: a fresh group ID, the chosen settings, and this phone's own catch-up bundle
    /// and fallback inbox for it. Nothing is in the log until the second founder joins.
    pub(in crate::engine) fn group_create(&mut self, args: &Value, now: u64) -> Result<Value> {
        let flag = |k: &str, d: bool| args.get(k).and_then(Value::as_bool).unwrap_or(d);
        let creating = Creating {
            minutes: args.get("minutes").and_then(Value::as_u64).unwrap_or(5),
            independent_approval: flag("independent_approval", true),
            group_revoking: flag("group_revoking", true),
            // Only a collective has group scramble, and it is turned on later by a vote
            // (owner decision, 2 December 2026).
            group_scramble: false,
            // An ordinary group cannot start as a collective (owner decision, 29 Nov 2026).
            rejection_review: false,
        };
        creating.settings()?;
        // A name is required; description and photo are optional (owner decision, 1 December 2026).
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        ensure!(!name.is_empty(), "a group needs a name");
        self.info_body(args)?;
        // A group whose second founder never joined exists only on this phone. Starting a new one
        // drops those, so failed attempts cannot pile up and block new groups (owner decision,
        // 4 December 2026).
        let unfinished: Vec<String> = self.groups.creating.keys().cloned().collect();
        for old in unfinished {
            self.group_leave_local(&old)?;
            self.groups.pending_info.remove(&old);
        }
        ensure!(self.groups.creating.len() < 4, "too many groups being made");
        let mut id = [0u8; 16];
        rand::Rng::fill(&mut OsRng.unwrap_err(), &mut id);
        let group = bytes::encode(&id);
        self.group_join_request(&group, now)?;
        self.gt(format!(
            "create: group {} made (scramble {}, window {} min); own catch-up bundle and fallback inbox ready; waiting for the second founder",
            super::pair_ops::h4(&id),
            creating.group_scramble,
            creating.minutes
        ));
        self.groups.creating.insert(group.clone(), creating);
        if let Some(mine) = args.get("my_name").and_then(Value::as_str)
            && !mine.trim().is_empty()
        {
            self.set_my_group_name(&group, mine)?;
        }
        self.groups.pending_info.insert(
            group.clone(),
            json!({
                "name": args.get("name"),
                "description": args.get("description"),
                "photo_hash": args.get("photo_hash"),
                "photo_size": args.get("photo_size"),
            }),
        );
        Ok(json!({"group": group}))
    }

    /// The Genesis for a group being made, with the second founder's signed request.
    pub(in crate::engine) fn genesis_for(
        &self,
        group: &str,
        second: yap_groups::JoinRequest,
    ) -> Result<Event> {
        let creating = self
            .groups
            .creating
            .get(group)
            .ok_or_else(|| anyhow::anyhow!("no group is being made with that ID"))?;
        let (_, bundle) = self
            .groups
            .bundles
            .iter()
            .find(|(_, b)| b.group == group && b.purpose == 1)
            .ok_or_else(|| anyhow::anyhow!("no catch-up bundle for the new group"))?;
        let fallback: [u8; 32] = self
            .groups
            .inboxes
            .get(group)
            .ok_or_else(|| anyhow::anyhow!("no fallback inbox for the new group"))?
            .0
            .as_slice()
            .try_into()?;
        self.gt(format!(
            "genesis: building for group {} (own bundle id {}, second founder {})",
            super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default()),
            self.groups
                .bundles
                .iter()
                .find(|(_, b)| b.group == group && b.purpose == 1)
                .map(|(i, _)| *i)
                .unwrap_or(0),
            super::pair_ops::h4(&second.candidate.0)
        ));
        let identity = Identity::from_key_pair(self.crypto.identity.pair()?);
        let gid = GroupId(
            bytes::decode(group, 16)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("group id"))?,
        );
        Event::create(
            &identity,
            gid,
            vec![],
            Body::Genesis {
                settings: creating.settings()?,
                second,
                author_bundle: bundle.public.0.clone(),
                author_fallback: fallback,
                origin: Origin::Ordinary,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))
    }

    /// A group this phone made now has its founding event: author the first name, description and
    /// photo as its first event. It is in the log at once; the second founder gets it with the
    /// log, and members who hold this phone's sending key get later changes as group messages.
    pub(in crate::engine) fn first_group_infos(&mut self) {
        let ready: Vec<String> = self
            .groups
            .pending_info
            .keys()
            .filter(|g| {
                self.groups.groups.contains_key(*g) && !self.groups.creating.contains_key(*g)
            })
            .cloned()
            .collect();
        for group in ready {
            let Some(args) = self.groups.pending_info.remove(&group) else {
                continue;
            };
            let (Ok(body), Ok(pair)) = (self.info_body(&args), self.crypto.identity.pair()) else {
                continue;
            };
            let Ok(mut log) = self.groups.log(&group) else {
                continue;
            };
            let identity = Identity::from_key_pair(pair);
            let Ok(hash) = log.append(&identity, body) else {
                continue;
            };
            if log.is_valid(&hash) == Some(true)
                && let Some(event) = log.get(&hash)
            {
                self.groups.push_event(&group, event.encode());
            }
        }
    }

    /// Checks a name against the group name rules and keeps it as this phone's name in `group`.
    /// The next `author_member_names` pass announces it.
    pub(in crate::engine) fn set_my_group_name(&mut self, group: &str, name: &str) -> Result<()> {
        let name = name.trim();
        let probe = yap_groups::Identity::generate();
        yap_groups::Event::create(
            &probe,
            yap_groups::GroupId([0; 16]),
            vec![[0; 32]],
            Body::MemberName {
                name: name.to_owned(),
            },
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        self.groups
            .my_names
            .insert(group.to_owned(), name.to_owned());
        Ok(())
    }

    /// "Hide my real name in groups". Turning it off puts the screen name back in every group.
    pub(in crate::engine) fn group_names_mode(&mut self, hide: bool) -> Value {
        self.groups.hide_names = hide;
        if !hide {
            self.groups.my_names.clear();
        }
        json!({})
    }

    /// Each group this phone is in: when the name the log holds for this member is missing or
    /// differs from the profile name, author a `MemberName` for it (group mechanics 2b). It goes
    /// to the others with the rest of this phone's own events (`group_announce`). Nothing is
    /// authored while there is no profile name or the group does not accept it.
    pub(in crate::engine) fn author_member_names(&mut self) {
        let profile = self.profile.trim().to_owned();
        let Ok(pair) = self.crypto.identity.pair() else {
            return;
        };
        let identity = Identity::from_key_pair(pair);
        let groups: Vec<String> = self.settled_groups();
        for group in groups {
            // A name chosen for this group wins; otherwise the profile name, unless real names
            // are hidden, in which case nothing is announced until a name is chosen.
            let name = match self.groups.my_names.get(&group) {
                Some(n) => n.clone(),
                None if !self.groups.hide_names => profile.clone(),
                None => continue,
            };
            if name.is_empty() {
                continue;
            }
            let Ok(mut log) = self.groups.log(&group) else {
                continue;
            };
            let Ok(state) = log.state() else { continue };
            if !state.is_active(&identity.key())
                || state.names.get(&identity.key()).map(String::as_str) == Some(name.as_str())
            {
                continue;
            }
            let Ok(hash) = log.append(&identity, Body::MemberName { name: name.clone() }) else {
                continue;
            };
            if log.is_valid(&hash) == Some(true)
                && let Some(event) = log.get(&hash)
            {
                self.groups.push_event(&group, event.encode());
            }
        }
    }

    /// Notes the working time at which this phone first saw each change to a group's info.
    pub(in crate::engine) fn stamp_info_changes(&mut self, now: u64) {
        let mut seen: Vec<String> = Vec::new();
        for id in self.groups.groups.keys() {
            if let Ok(log) = self.groups.log(id)
                && let Ok(state) = log.state()
            {
                seen.extend(state.info_changes.iter().map(|c| bytes::hex(&c.event)));
            }
        }
        for event in seen {
            self.groups.info_seen.entry(event).or_insert(now);
        }
    }

    async fn author(&mut self, group: &str, body: Body, now: u64) -> Result<Value> {
        let identity = Identity::from_key_pair(self.crypto.identity.pair()?);
        let mut log = self.groups.log(group)?;
        let hash = log
            .append(&identity, body)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        self.gt(format!(
            "author: event {} in group {} valid={}",
            super::pair_ops::h4(&hash),
            super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default()),
            log.is_valid(&hash) == Some(true)
        ));
        if log.is_valid(&hash) != Some(true) {
            // Nothing is stored; the person is told, and the app keeps running.
            return Ok(
                json!({"valid": false, "refused": "the group's rules do not allow that yet"}),
            );
        }
        let event = log
            .get(&hash)
            .ok_or_else(|| anyhow::anyhow!("event missing"))?
            .encode();
        // Sent first: a member who has just left may no longer send as a member of the group.
        let sent = if self.groups.keys.own.contains_key(group) {
            self.group_send_event(group, &event, now).await?;
            true
        } else {
            false
        };
        self.groups.push_event(group, event);
        if sent {
            self.groups.pieces.announced.insert(bytes::hex(&hash));
        }
        Ok(json!({"event": bytes::hex(&hash), "valid": true}))
    }

    pub(in crate::engine) async fn group_author(
        &mut self,
        group: &str,
        action: &str,
        args: &Value,
        now: u64,
    ) -> Result<Value> {
        let hash_arg = |k: &str| -> Result<[u8; 32]> { hex_to_32(args[k].as_str().unwrap_or("")) };
        let age = args.get("age_ms").and_then(Value::as_u64).unwrap_or(0);
        let body = match action {
            "approve" => Body::Approve {
                proposal: hash_arg("proposal")?,
                age_ms: age,
            },
            "admit" => Body::Admit {
                proposal: hash_arg("proposal")?,
                age_ms: age,
                rejection_ages: vec![],
            },
            "propose_revoke" => {
                let log = self.groups.log(group)?;
                let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
                Body::ProposeRevoke {
                    electorate: state.active_members(),
                    target: yap_groups::MemberKey(hash_arg("target")?),
                }
            }
            // Leaving: one signed event from this member, no vote (owner decision, 29 to 30 Nov).
            "leave" => Body::Leave,
            "vote_revoke" => Body::VoteRevoke {
                proposal: hash_arg("proposal")?,
            },
            "info" => self.info_body(args)?,
            // "Members can't back up this group" (profile backup specification 10.5). The
            // `groups` crate decides who may: the authority of `GroupInfo`.
            "backup_policy" => Body::BackupPolicy {
                members_may_back_up: args
                    .get("members_may_back_up")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| anyhow::anyhow!("say whether members may back up the group"))?,
            },
            // Admin and toolkit controls (group mechanics §3). The `groups` crate decides who may.
            "set_admin" => Body::SetAdmin {
                target: yap_groups::MemberKey(hash_arg("target")?),
                admin: args
                    .get("admin")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| anyhow::anyhow!("say whether to make or remove an admin"))?,
            },
            "change_settings" => Body::ChangeSettings {
                settings: self.settings_from(group, args)?,
            },
            "propose_settings" => {
                let settings = self.settings_from(group, args)?;
                let log = self.groups.log(group)?;
                let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
                Body::ProposeSettings {
                    settings,
                    electorate: state.active_members(),
                }
            }
            "vote_settings" => Body::VoteSettings {
                proposal: hash_arg("proposal")?,
            },
            _ => bail!("unknown governance action"),
        };
        self.author(group, body, now).await
    }

    /// The group's current settings with the changes the request names. Anything it leaves out
    /// stays as it is, including the temporary-groups flag. Turning rejection review on needs at
    /// least two members (owner decision, 29 November 2026; checked here, not in the crate).
    fn settings_from(&self, group: &str, args: &Value) -> Result<Settings> {
        let log = self.groups.log(group)?;
        let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let now = state.settings;
        let flag = |k: &str, d: bool| args.get(k).and_then(Value::as_bool).unwrap_or(d);
        let review = flag("rejection_review", now.rejection_review);
        ensure!(
            !review || now.rejection_review || state.active_count() >= 2,
            "a collective needs at least 2 members"
        );
        Ok(Settings::new(
            args.get("minutes")
                .and_then(Value::as_u64)
                .unwrap_or(now.objection_window_ms() / 60_000),
            flag("independent_approval", now.independent_approval),
            flag("group_revoking", now.group_revoking),
            // Only a collective can have group scramble (owner decision, 2 December 2026), so
            // anything that leaves a normal group clears it.
            review && flag("group_scramble", now.group_scramble),
            review,
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
        .with_temporary_groups(now.temporary_groups))
    }
}
