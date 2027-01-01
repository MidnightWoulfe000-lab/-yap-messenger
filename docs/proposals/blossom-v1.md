# Bigger files over the internet with Blossom

**Status: plan only. Nothing here is built, and nothing has been uploaded to any server.** The
cryptography and privacy choices below are proposals until I have written a specification and had it
reviewed.

[Blossom](https://github.com/hzrd149/blossom) stores files on web servers anyone can run. A file is
fetched by the SHA-256 of its bytes, and an upload may have to be signed with a Nostr key. This is my
plan for using it for Yap's bigger encrypted files over the internet. Nearby messaging does not
change.

## The short answer

It can work, but only as an extra that is allowed to fail. Of the 15 public servers I looked at, only
a handful have any evidence of accepting encrypted bytes, several refuse them, and none promises to
keep them. So Yap should never depend on Blossom for a message to arrive: the small version keeps
going through relays as now, and Blossom adds a better copy on top. Before building anything, the
remaining question needs real upload tests.

## What it is for

Today everything over the internet travels as small pieces through [Nostr relays via
Tor](internet-v2-stage1.md), and an attachment is at most 262,144 encrypted bytes
([attachments](attachments-v1.md)). Blossom would allow:

- sharper photos;
- longer and better clips and voice notes;
- files larger than about 256 KB;
- better friends' flares, uploaded once instead of once for each friend.

A photo or flare would arrive as now, then sharpen once the full copy is fetched. A large file would
show its name, size and a download button.

## How it would work

1. The phone prepares the file as now, removing photo location and camera details.
2. It encrypts the file with a fresh random key and nonce, using the STREAM construction Yap already
   uses for attachments.
3. Proposal: it pads the file to a standard size first (see below).
4. It makes a one-time Nostr key and signs an upload permission (BUD-11) limited to that one server
   and that one file.
5. Through Tor, on its own circuit, it uploads to `PUT /upload` as `application/octet-stream`. It
   never pretends the bytes are an image, and never uses `/media`, which lets a server change them.
6. It repeats with a second server.
7. It sends each recipient, inside the existing end-to-end encrypted chat, the key, nonce, size,
   hash and the servers that accepted the file. This message goes over the internet only.
8. The recipient's phone downloads through Tor on its own circuit, stops at the stated size, checks
   the hash, decrypts every segment and only then shows the file.

The recipient should fetch only `https://<server>/<hash>` from servers on a list Yap knows, or that
the user added. A friend's message must not be able to make my phone contact any address it likes.
Redirects would follow the same rule.

For friends' flares, steps 1 to 6 happen once and only step 7 is repeated for each friend.

## What reuses the existing code

| Part | Change |
| --- | --- |
| `core/src/attachment.rs`: encryption and hash check | The construction is reused unchanged. It holds the whole file in memory, which is fine for a few megabytes. Tens of megabytes need a segment by segment version. Protected. |
| The `YAM1` manifest | Cannot be reused as it is. The small class is capped at 262,144 bytes, the big class is refused and reserved for [direct transfer](attachments-v1.md), and there is nowhere to name servers. A new message format is needed. Protected. |
| `endpoint/src/attachments.rs`: staging, crash recovery, quota | Mostly reusable. Its 262,144 limit must differ for downloaded files, and the final check reads the whole file at once. The 5 GB space limit and the 8 per chat and 64 per phone unfinished limits can stay. Protected. |
| `endpoint/src/engine.rs` and `vault.rs` | A new message kind, and rules for friends' flares, whose limits are 102,400 bytes for a photo and 256,000 for a clip. Protected. |
| `internet/` | The Tor connector and one-circuit-per-request isolation are reused. Uploading and downloading over HTTP is new. The Nostr library already there can sign the permission. Not protected. |
| `native/`, `NativeBridge.kt`, `EndpointRepository.kt` | New calls and progress reporting. Protected. |

"Protected" means the files listed in [AGENTS.md](../../AGENTS.md), so each change needs its own
review.

Two existing time rules matter. A sealed envelope lives at most 24 hours, so a friend who is away
longer never gets the key. Friends' flares also expire after 24 hours, and Flare still refuses
anything captured more than 2 minutes before posting.

**Older versions** refuse a message kind or manifest they do not know, and do not acknowledge it, so
it never shows as delivered. The small version must therefore go as today's ordinary message, and the
extra one only to friends whose app has said it understands it.

## What a server or a watcher could learn

A server sees the Tor exit's address, the one-time key, the encrypted size, the hash, the upload
time, and every download with its time. It cannot read the file, its name or its type.

From that it can still guess:

- **Size:** roughly what kind of thing it is.
- **Downloads:** how many people a flare went to and when they opened it.
- **Linking:** that two uploads minutes apart, of similar sizes, or fetched by the same circuit,
  belong together. Two servers that compare notes can match the same hash.
- **Use of Yap:** one-time keys uploading padded, unreadable files may be a recognisable pattern.

A Tor exit sees the server's name and the amount of data, but not the file address. Someone watching
the phone sees Tor traffic and its volume.

What reduces it, all proposals:

- A new upload key for every file, never my Nostr or chat identity.
- A separate Tor circuit for every upload and download.
- Padding to standard sizes. A published scheme such as
  [Padmé](https://arxiv.org/abs/1806.03160) is the candidate, at up to about 12% extra. It needs the
  real length inside the manifest, so it belongs in the specification.
- Encrypting separately for each server, so the hashes differ. The phone uploads twice anyway.
- No `/mirror` request, which would tell one server about the other.

None of this hides timing, and I would not claim it does.

## Choosing servers

A short built-in list of servers that have passed real tests, with spares. I would publish no BUD-03
server list, because it is public and tied to a key. Each file's servers travel inside the encrypted
message.

- **A server refuses** (413, 415, 402, 429 or anything else): try the next one with the same size.
- **A server is down or slow:** time out when no data moves, then try the next one.
- **Fewer than two accept:** send with one and remember it may vanish.
- **None accepts:** send only the small version through relays, and say so.
- **A file is deleted early:** try the other server, then keep the small version and say the full one
  is gone.

A server's answer to the `HEAD /upload` check cannot be trusted on its own. Two of those I asked
answered "yes" without any permission at all.

## Retention and deletion

Blossom has no way for the uploader to ask for an expiry. A server may keep a file for a week or for
ever, or remove it the next day. Yap can ask for deletion with the same one-time key, which means
keeping that key until then. A success answer does not prove the file is gone, and copies may remain
in caches and backups.

So treat a file as stored for ever by someone who cannot read it: if a key later leaks from a
recipient's phone, a surviving copy can be opened. I propose asking for
deletion when a flare expires or is cancelled, and after 7 days for chat files.

## Cost to phones

These are **estimates**, not measurements. Yap has not moved a file of this size through Tor.

- **Data:** the sender uploads each file twice; each recipient downloads it once.
- **A 256 KB flare to 64 friends today:** posting each piece to three relays, with base64, is roughly
  65 MB. One upload to two servers plus 64 key messages would be under 2 MB.
- **Time:** at an assumed 100 to 500 KB a second over Tor, a 2 MB photo takes about 8 to 40 seconds to
  upload to two servers, and 4 to 20 to download.
- **Battery:** unknown. Long transfers keep the radio and Tor awake, and a dropped upload starts
  again from the beginning, because Blossom defines no resumable upload.

## Abuse, and why servers might block this

Servers cannot scan encrypted files, so they cannot tell Yap from someone storing illegal material,
and some already accept only real media.
nostr.build's terms ban bots and systematic storage on the free service and reserve the right to
block Tor. Ditto's server software limits uploads by internet address, which Tor users share through
each exit. A new key every time defeats limits by key, so operators may well answer with payment,
allow lists or blocking.

Yap should keep uploads small and few, never disguise file types, delete when done and drop a server
whose operator objects. Before relying on anyone's server I should ask them.

## User controls

- **Download automatically:** on Wi-Fi by default; on mobile data, tap to download. Proposal.
- **Size when sending:** "Small" or "Full", with the size shown.
- **A switch** to turn file servers off altogether.
- **Enhanced security:** off. It hands data to more third parties and shows more patterns.
- **My own server:** adding one by address or QR code could come later. Both phones must agree to
  contact it.

## Other ways to do it

| | Relays, as now | Phone to phone through Tor | My own server | Blossom |
| --- | --- | --- | --- | --- |
| Size | about 256 KB | large | what I pay for | varies by server |
| Friend offline | works, up to 24 hours | does not work | works | works |
| Flare to many | once per friend | once per friend | once | once |
| Third parties | relays | none beyond Tor | me | file servers |
| Cost to me | none | none | money, upkeep and legal responsibility for content | none |
| Reliability | measured, reasonable | [built for messages](internet-v2-stage2.md), off by default, not tried between two phones | one point of failure | unproven |

Direct transfer is the most private, needs nobody's permission and remains the better answer for
very large files between two people who are both online. My own server would be the most dependable,
but I pay for no servers.

## Recommended first stage

1. **Test first, build nothing in the app.** A small script uploads random bytes through Tor with
   throwaway keys to the likely servers, reads them back, deletes them, and checks again over 30
   days. If fewer than two independent servers pass, stop and develop direct transfer instead.
2. **Then one feature:** a sharper copy of a photo in one-to-one chats, at most 2 MB, on two servers,
   downloaded on tap. The ordinary small photo is sent exactly as now.

Friends' flares save the most and come next, once Flare has had its own review. Files, voice notes,
clips and groups follow.

## What needs a specification and a cryptographic review

- The new message format: keys, nonces, sizes, hashes, servers and expiry.
- Reusing STREAM for larger files, including segment by segment decryption.
- Padding, and whether each server gets its own encryption.
- The one-time upload key, the signed permission, and keeping the key for deletion.
- Download rules: allowed hosts, redirects, size caps and failed checks.
- Storage, quotas, crash recovery, backup (files are not in it) and how friends say what they
  support.

## Open questions

| Question | My recommended answer |
| --- | --- |
| Start with photos or flares? | Photos. One recipient, and a simple fallback. |
| Two servers or three? | Two, and count how often one is lost. |
| Largest first-stage file? | 2 MB, raised once speed and battery are measured. |
| Pad sizes from the start? | Yes. Adding it later changes the format. |
| Encrypt separately for each server? | Yes, if the reviewer agrees. |
| Delete after how long? | 7 days for chat files, expiry for flares. |
| Use servers whose operators have not agreed? | For testing only. Ask before a release. |
| Use paid servers? | No. Yap has no payments. |

## Appendix: public servers, checked 1 January 2027

Only reading requests were sent (GET, HEAD and OPTIONS), over an ordinary connection, **not through
Tor**. Nothing was uploaded. Labels: **P** read on the server's own page, documentation, terms or
source; **O** observed from its responses; **S** second hand, from other developers' public reports;
**U** unknown. "Encrypted" means whether it takes `application/octet-stream`.

| Server | Size limit | Types and encrypted bytes | Who may upload |
| --- | --- | --- | --- |
| blossom.ditto.pub | U live; software default 2 GiB, 1 GiB an hour per address (P) | Yes: small test blob, December 2026 (S) | Signed (O); new key worked (S) |
| blossom.divine.video | 50 GB (P) | Yes: small test blob, December 2026 (S) | Signed (P); new key worked (S) |
| nostr.download | 10 GB on its NIP-96 page (P) | Yes: 19 MB, October 2026 (S), although that page lists only media (P) | Signed (O); new key worked (S) |
| cdn.hzrd149.com | 2 GB (P) | Page says any type (P); not tried | Signed (P); new keys U |
| blossom.yakihonne.com | 200 MB (P) | Conflicting: page lists `*` (P), check answered 415 (O), may have worked September 2026 (S) | Signed (P); new keys U |
| 24242.io | 100 MiB (P) | U | Signed (O); new keys U |
| blossom.data.haus | 2 GB (P) | Probably not: lists text, image, video and model only (P) | Signed (P); new keys U |
| blossom.primal.net | U | No: 415 (S) | Signed (S) |
| blossom.band | 20 MiB free, 100 MiB paid (P) | No: free takes media only (P), 415 (S) | Signed (O); free (P) |
| blossom.nostr.build | As blossom.band (S) | No: 415 (S) | Signed (O) |
| cdn.nostrcheck.me | U | No: refused (S) | Signed (O) |
| blossom.azzamo.media | U | No: 415 (S); images, video and audio (P) | Paid members (P) |
| files.sovbit.host | 500 MB free, registered (P, NIP-96) | Probably not: media and PDF (P) | Signed (O); registration for free plan (P) |
| cdn.satellite.earth | U | U | Prepaid per gigabyte (P) |
| nostrmedia.com | 25 MiB on its free NIP-96 plan (P) | Probably not: lists file extensions (P) | Terms say prepaid (P) |

| Server | Retention | Delete | Network | Software | Terms and notes |
| --- | --- | --- | --- | --- | --- |
| blossom.ditto.pub | U | Yes (P) | Caddy (O) | ditto-blossom (P) | Software can ban and scan uploads (P) |
| blossom.divine.video | No duty to keep (P) | Yes (P) | Cloudflare in headers (O); source says Fastly (P) | divine-blossom (P) | Moderates uploads; terms limit bulk automated posting (P) |
| nostr.download | U | Advertised (O) | U | route96 (P) | Encrypted content terms U |
| cdn.hzrd149.com | U; software supports expiry rules (P) | Advertised (O) | Caddy (O) | Looks like blossom-server (O) | U |
| blossom.yakihonne.com | U | Advertised (O) | nginx (O) | Looks like blossom-server (O) | U |
| 24242.io | Deleted after 60 days unread (P) | Advertised (O) | BunnyCDN (O) | U | No warranties (P) |
| blossom.data.haus | U | Advertised (O) | U | Looks like blossom-server (O) | U |
| blossom.primal.net | U | Advertised (O) | nginx (O) | U | Upload check answered 400 (O) |
| blossom.band, blossom.nostr.build | No expiry on free (P) | Advertised (O) | Cloudflare (O) | nostr.build's own (P) | May block Tor; bans bots (P) |
| cdn.nostrcheck.me | U | U | Cloudflare (O) | nostrcheck-server (P) | May log addresses (P) |
| blossom.azzamo.media | Depends on plan (P) | Advertised (O) | Cloudflare (O) | U | Upload check says yes without permission (O) |
| files.sovbit.host | U | U | nginx (O) | U | Terms page not found |
| cdn.satellite.earth | While paid for (P) | U | nginx (O); R2 storage (P) | satellite-cdn (P) | No upload check (O) |
| nostrmedia.com | Removed after non-payment (P) | U | Cloudflare (O) | U | Encrypted content U |

For all of them: no onion address was seen in the headers or front page (O), and whether Tor is
blocked is **unknown**. A server must store `/upload` bytes unchanged under the specification (P);
whether each one does is untested apart from the reports above.

### Where the second hand reports come from

- [Lightning Piggy issue 1558](https://github.com/LightningPiggy/lightning-piggy-mobile/issues/1558)
  (October 2026): Primal and blossom.band answer 415.
- [zap-gallery pull request 5](https://github.com/dmcarrington/zap-gallery/pull/5) (October 2026):
  nostr.download took 19 MB; nostr.build, blossom.band, Primal and nostrcheck refused.
- [MDK pull request 4356](https://github.com/marmot-protocol/mdk/pull/4356) (December 2026): Divine
  and Ditto took a test blob signed with a new key. It moved to a new key per file so servers cannot
  tie uploads to an account.
- [Amethyst pull request 4245](https://github.com/vitorpamplona/amethyst/pull/4245) (September 2026):
  Primal, Azzamo and blossom.band refuse encrypted files, so it tries servers in turn with the same
  bytes.

Other lessons from those apps: Marmot's [reference
policy](https://github.com/marmot-protocol/marmot) has pointed at Primal, which refuses encrypted
bytes; [silent and slow servers need their own
timeouts](https://github.com/marmot-protocol/mdk/issues/4982); and a server may return a download
address on another host, which a strict client rejects. Nostr's encrypted file message (NIP-17,
kind 15) carries the address, key and nonce inside the encrypted message, with AES-GCM.
