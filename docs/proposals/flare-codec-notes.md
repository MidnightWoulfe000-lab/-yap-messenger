# Flare: codec notes

These notes are the research behind [Flare's](flare-v1.md) choice of photo and video formats, for
anyone who wants to know why it does not use AV1.

**Result:** Flare uses the encoders and decoders built into Android and adds no codec library. Clips
are HEVC where the phone has a hardware HEVC encoder and H.264 otherwise, with AAC sound. Photos are
WebP, with JPEG as a fallback. This is built, in debug builds. **Nothing here was measured on a
phone.**

Labels used below: **Desktop** means measured on a Windows PC with ffmpeg 9.1 and 12 threads,
**Published** means a linked source, and **Recalled** means from memory of the upstream projects,
not checked.

## 1. Licences

No codec library is added, so there are no new licences to carry. For the record, the libraries I
looked at (SVT-AV1, libaom, dav1d, libavif and libopus) are all under BSD-style licences that fit
with Yap's GPL-3.0 and AGPL-3.0 (Recalled). The AV1 ones also carry the AOMedia patent licence.

## 2. Android support

AV1 (a newer video format that makes smaller files) was the first idea.

- **Playing AV1** would have been manageable. Android lists AV1 decoding from Android 10
  ([Android media formats](https://developer.android.com/guide/appendix/media-formats)), and a
  software decoder has been rolled out to Android 12 and later
  ([9to5Google](https://9to5google.com/2024/04/19/android-av1-software-decoder/),
  [Android Central](https://www.androidcentral.com/phones/google-confirms-software-based-av1-decoder-switch)).
- **AVIF photos** are reported to be built in from Android 12
  ([CNX Software](https://www.cnx-software.com/2021/02/23/encoding-and-decoding-avif-pictures-with-open-source-software-libraries/)),
  which I did not confirm.
- **Making AV1 is the problem.** Hardware AV1 encoders are rare. The one chip I found confirmed was
  Google's Tensor G3
  ([Notebookcheck](https://www.notebookcheck.net/Source-code-confirms-Google-Tensor-G3-as-the-first-smartphone-SoC-to-have-hardware-accelerated-AV1-encoding-support.806980.0.html)),
  and other chips still record in HEVC
  ([Android Authority](https://www.androidauthority.com/qualcomm-av1-encoding-3271556/)). The share
  of phones with one is unknown.

Without one, an app has to bring its own software encoder, which means unknown heat and encoding
time, or leave those phones able to post photos only. Hardware H.264, and on most phones HEVC
(Recalled), is fast, cool and already there. That is why Flare uses them.

## 3. Desktop measurement

**These are desktop figures and say nothing about phones.** The source was a synthetic Mandelbrot
zoom at 854x480 and 15 frames a second, not real footage. Real camera video with noise and motion
usually needs more bits for the same quality. Video only, target 100 kbit/s, a keyframe every 10
seconds.

| Encoder and settings | 15 s clip | Encode time | 30 s clip | Encode time |
| --- | --- | --- | --- | --- |
| SVT-AV1, preset 8 | 200,755 B | 2.0 s | 378,604 B | 3.4 s |
| SVT-AV1, preset 10 | 199,361 B | 1.4 s | 375,967 B | 2.2 s |
| libaom, cpu-used 6 | 222,890 B | 23.9 s | 365,045 B | 50.2 s |
| libaom, cpu-used 6, one thread | 219,811 B | 49.1 s | 366,623 B | 109.5 s |
| x264 veryfast (comparison) | 232,116 B | 0.8 s | 392,527 B | 1.9 s |
| x265 veryfast (comparison) | 194,703 B | 2.4 s | 384,654 B | 7.1 s |

- Audio is not in those sizes. Opus came to about 11 to 25 KB per 15 seconds of pink noise at
  8 to 16 kbit/s. AAC, which Flare uses, was not measured.
- Still photos, from a noisy 1600x1200 synthetic image: AVIF was 46 to 163 KB depending on encoder
  and settings, and JPEG 238 KB at similar settings. WebP was not measured.
- Quality was not compared, so the same size does not mean the same picture between codecs. Decoding
  speed was not measured.

## 4. What this means for Flare

- A 15-second clip of about 190 KB of video is plausible at 100 kbit/s, and larger with sound. Flare
  caps a clip at 256,000 bytes, chooses the bitrate from its length and encodes again if the file
  comes out too big.
- A hardware encoder's rate control varies between phones, so the real sizes need phone tests.
- A phone that can receive a clip but not play it says so.

## 5. Real-phone codec test: what to measure

Use at least three phones, ideally including an old, cheap one. Record the model, Android version,
chipset and room temperature.

- [ ] Which H.264 and HEVC encoders are there, and are they hardware ones?
- [ ] Encoding time for a 15-second clip, with and without a caption.
- [ ] Output sizes with sound, against the 256,000-byte limit.
- [ ] Photo to WebP: time and size, and whether the JPEG fallback is ever needed.
- [ ] Heat, throttling and battery use after three clips in a row.
- [ ] Do the screen and camera stay responsive while encoding?
- [ ] Is playback smooth on each phone, including the oldest?
- [ ] Do clips with real motion (people, lights, a crowd) look acceptable at the size limit?
- [ ] Time from tapping send to the flare being ready.
- [ ] Does the finished file carry any location, device or time tags?
