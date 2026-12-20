# Flare: codec feasibility notes

**Status: stage 1 research for the owner. Nothing here changes the app, and no codec has been
added.** It supports [the Flare plan](flare-v1.md) (sections "Media" and question 10). It
decides nothing: the owner's rule is "existing open-source codecs only", and this note
only says what that would mean.

Labels used throughout: **Desktop** (measured here on a Windows PC with ffmpeg 9.1, 12
threads), **Published** (a source linked), **Recalled** (from memory of upstream projects,
not re-checked online; check the upstream licence files before any codec is added).
Nothing here was measured on a phone.

## 1. Licences

Yap is GPL-3.0 for the core and AGPL-3.0 for the endpoint and Android native code (`LICENSE`,
`LICENSE-AGPL-3.0`, README). `docs/licences` currently holds only the Outfit font licence.

| Library | Use | Licence (Recalled) | Next to Yap's licence |
| --- | --- | --- | --- |
| SVT-AV1 | AV1 encoder | BSD-3-Clause-Clear plus the AOMedia Patent License 1.0 | BSD-style, compatible with GPL-3.0 and AGPL-3.0 as a dependency. The patent licence needs reading by the owner (it ends if you sue over AV1 patents). |
| libaom | AV1 reference encoder and decoder | BSD-2-Clause plus the AOMedia Patent License 1.0 | Same as above. |
| dav1d | AV1 decoder | BSD-2-Clause | Compatible. |
| libavif | AVIF still images (wraps an AV1 codec) | BSD-2-Clause; bundled helpers such as libyuv are BSD-style | Compatible. |
| Opus (libopus) | audio | BSD-3-Clause with patent grants from the contributors | Compatible. |

All five are permissive and, as Recalled, can sit under GPL or AGPL code. What would need
doing: ship their licence texts in `docs/licences` and the app's licence screen, and have the
owner decide about the AOMedia patent licence. Separately, outside patent-pool claims about
AV1 exist; I have not researched them, and they are a question for whoever reviews the
decision, not something to assume away.

## 2. Android support

- **Decoding AV1 video.** Android's media formats table lists AV1 decode from Android 10
  ([Android media formats](https://developer.android.com/guide/appendix/media-formats)).
  Google has also rolled out a software AV1 decoder based on dav1d: it reached Android 12
  and later devices through a Google Play system update from March 2024, apps need to opt in,
  and software AV1 decoding was reported as required from Android 14, with most devices managing
  720p30 in software
  ([9to5Google](https://9to5google.com/2024/04/19/android-av1-software-decoder/),
  [Android Central](https://www.androidcentral.com/phones/google-confirms-software-based-av1-decoder-switch)).
  Hardware AV1 decode arrived with the Dimensity 1000 and Snapdragon 8 Gen 2 on those
  reports. Playing a 480p clip is therefore a small job; bundling dav1d ourselves would
  remove the dependence on the system update.
- **Decoding AVIF photos.** AVIF in the Android framework is reported as arriving with
  Android 12 ([CNX Software](https://www.cnx-software.com/2021/02/23/encoding-and-decoding-avif-pictures-with-open-source-software-libraries/));
  I did not confirm how it decodes. libavif has an Android JNI wrapper, so older phones
  would need that, or dav1d directly.
- **Hardware AV1 encoders are rare.** The one chip I found confirmed was Google's Tensor G3
  (Pixel 8 series): the code supports hardware AV1 encoding, but Google reportedly did not
  use it for the camera
  ([Notebookcheck](https://www.notebookcheck.net/Source-code-confirms-Google-Tensor-G3-as-the-first-smartphone-SoC-to-have-hardware-accelerated-AV1-encoding-support.806980.0.html)).
  Android Authority reports that Snapdragon 8 Gen 2 and other chips still record in HEVC, and
  a Google engineer called the AV1 encoder complicated, with less benefit on mobile than HEVC
  ([Android Authority](https://www.androidauthority.com/qualcomm-av1-encoding-3271556/)).
  I could not find a current list of 2025 to 2026 phones with an AV1 encoder, so the
  share of phones with one is **unknown**. Treat it as a small minority until the
  real-phone test (section 5) says otherwise. The owner's phone is not known to have one.
- **MediaCodec.** `MediaCodec` exposes whatever encoders the vendor registers
  (`MediaCodecList` with `video/av01`), and software encoders are not part of the platform,
  so on phones with no AV1 encoder an app must bring its own (SVT-AV1 or libaom, built for
  Android with the NDK). The platform does include hardware or software H.264 and, on most
  phones, HEVC encoders (Recalled).

### The fallback for phones with no AV1 encoder

Three options exist; this note does not choose.

1. **Software AV1 in the app (SVT-AV1 or libaom).** Meets "existing open-source codecs only"
   and works on every phone, but the encode time and heat on a phone are **unmeasured**. On
   the desktop (below) SVT-AV1 took 1.4 to 3.4 seconds for the clips and libaom 24 to 50
   seconds on 12 threads and 49 to 110 seconds on one thread; a phone is much slower than
   this desktop, and by an unknown factor. libaom looks too slow; SVT-AV1 may be viable.
2. **Photos only on those phones** (question 10, answer A). Photos encode in about a second on
   the desktop. They still receive and play everything.
3. **Hardware H.264 or HEVC via MediaCodec.** Fast and cool, available on nearly all
   phones, and the system encoders are "existing" codecs, but it changes the format: at the
   same bit rate, H.264 and HEVC are less efficient than AV1. On the desktop at about
   100 kbit/s, 15 seconds came to 232 KB (x264 veryfast) and 195 KB (x265 veryfast) against
   200 KB (SVT-AV1), with no quality comparison done, so the sizes only show the same
   ballpark at an equal target, not equal quality. A hardware encoder's rate control also
   varies by phone. Receivers would need to decode more than one format (the phones can),
   and HEVC has its own licensing questions in a free app. Not an "AV1 only" outcome, so
   it would revisit the wording of the owner decision. **Not decided here.**

## 3. Desktop measurement

**Desktop figures only. They say nothing about phones.** ffmpeg 9.1 (a winget "full
build") with libsvtav1 (SVT-AV1 4.3), libaom, x264, x265 and libopus was already on this
machine, so no binary was downloaded. Source: a synthetic Mandelbrot zoom at 854x480, 15 fps,
which is not real footage (real camera video with noise and motion usually costs more bits
at the same quality). Video only, target 100 kbit/s, keyframe every 10 seconds. Windows
PC, 12 threads unless stated.

| Encoder and settings | 15 s clip | Encode time | 30 s clip | Encode time |
| --- | --- | --- | --- | --- |
| SVT-AV1, preset 8 | 200,755 B | 2.0 s | 378,604 B | 3.4 s |
| SVT-AV1, preset 10 | 199,361 B | 1.4 s | 375,967 B | 2.2 s |
| libaom, cpu-used 6 | 222,890 B | 23.9 s | 365,045 B | 50.2 s |
| libaom, cpu-used 6, one thread | 219,811 B | 49.1 s | 366,623 B | 109.5 s |
| x264 veryfast (comparison) | 232,116 B | 0.8 s | 392,527 B | 1.9 s |
| x265 veryfast (comparison) | 194,703 B | 2.4 s | 384,654 B | 7.1 s |

- The plan's "about 190 KB for 15 seconds" is **video only**. It lands at 200 to 223 KB here, so
  the plan is about 5 to 15% optimistic on this content.
- **Audio is not in those sizes.** Opus in the same test: 15 seconds of pink noise came to
  11,150 B at a nominal 8 kbit/s, 19,084 B at 12 and 25,476 B at 16 (noise is harder than
  speech, so these are rough). Budget about 15 to 30 KB per 15 seconds for audio, so a clip
  is about 215 to 250 KB, not 190. The simulation uses 190 KB; this would push loads up by
  about 15 to 25%.
- **Photos**, a synthetic noisy 1600x1200 Mandelbrot (3.7 MB as PNG): AVIF with libaom was
  163 KB at CRF 30 and 115 KB at CRF 40 (1.2 to 1.8 s); with SVT-AV1 at CRF 40, 46 KB (1.0 s);
  JPEG at similar settings 238 KB. The plan's 50 to 100 KB is plausible but depends on
  resolution and settings, and a smooth synthetic image says little about real photos.
- Quality was not measured (no PSNR or visual comparison), so "same size" does not mean
  "same quality" between codecs. Decode speed was not measured.

## 4. What this means for the plan

- AV1 at about 100 kbit/s gives the plan's sizes on the desktop. Clip size is closer to
  215 to 250 KB once audio is included.
- Whether phones can encode AV1 in a few seconds without overheating is the open question
  and only the owner's phone test answers it. Photos-only on weaker phones remains the safe
  fallback.
- The fallback to H.264 or HEVC hardware encoding trades the "AV1 everywhere" rule for speed;
  it is the owner's call.

## 5. Real-phone codec test: what to measure (owner, stage 1)

Use at least three phones, with and without a hardware AV1 encoder, ideally one old and low-end.
Record phone model, Android version, chipset, and room temperature.

- [ ] Does `MediaCodecList` list a `video/av01` encoder (hardware or software)? Name it.
- [ ] Which decoders are listed for `video/av01`, and is the dav1d one in use?
- [ ] Does the phone decode AVIF natively (Android 12 and later), or only with a bundled library?
- [ ] Encode time for a 15-second and a 30-second 480p, 15 fps clip, at about 100 kbit/s, with a
      hardware encoder (if any), with SVT-AV1 in software, and with hardware H.264 or HEVC.
- [ ] Output sizes with audio included (Opus at 12 and 16 kbit/s), against 190 KB and 380 KB.
- [ ] Photo to AVIF: time and size at the settings chosen.
- [ ] Does an unplugged, mid-battery phone get hot? Surface temperature and any throttling
      after three encodes in a row; battery percentage used for one clip.
- [ ] Can the screen and camera stay responsive during encoding (does the encode block capture)?
- [ ] Decode and play: smooth at 15 fps on each phone, including the oldest; CPU load and heat.
- [ ] Do clips with real motion (people, lights, a crowd) hold about 100 kbit/s, and how do they look
      against the synthetic figures above?
- [ ] Time from tapping post to the clip being ready to send, at the longest allowed length.
- [ ] Metadata check: the re-encoded file carries no location, device or time tags.
- [ ] For each phone, the longest clip length that encodes in an acceptable time (sets question 9).
