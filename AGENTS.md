# Working on Yap

Yap is a free, open-source, offline-first messenger. Keep the code practical and the writing natural. Use plain British English in documentation and commit messages.

## Writing docs

Every doc is for people reading the project on GitHub, written as if I wrote it myself.

- Say "I" where a person is needed. Never write "the owner", "owner decision" or "the project owner", and never mention planners, agents or sessions.
- State the result, not how it was reached: what it is, what's decided, what's built, what's next and what the shortcomings are. Leave out who said what, when it was approved, and review rounds.
- Keep it current. Change the text that is now wrong instead of adding a dated note underneath. Git keeps the history.
- Say plainly what hasn't been tested, and never call a review independent when it wasn't.
- In a specification, never change a rule, number, format or section number while tidying the wording. Code and tests refer to them.

## Project decisions and security guardrails

Before making architectural, messaging, identity, encryption, routing or group changes, read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/SECURITY.md](docs/SECURITY.md), plus [docs/GROUP_MECHANICS.md](docs/GROUP_MECHANICS.md) for any group-related work. These preserve agreed direction but explicitly mark unresolved details. Never invent cryptographic or group-governance policy. Propose a written specification and obtain review before implementing it. The old unencrypted Bluetooth chat has been removed; all messaging goes through the encrypted endpoint.

Security audit findings, status and rules for follow-up work are in [docs/audit/2026-11-25-security-audit.md](docs/audit/2026-11-25-security-audit.md). Read it before changing the endpoint, native bridge, relay or Bluetooth mesh code. Nearby messaging (Bluetooth and Wi-Fi) is described in [docs/proposals/local-mesh-v2.md](docs/proposals/local-mesh-v2.md): nothing sent to nearby strangers may be permanent or trackable, and users should only ever see one "nearby messaging" switch.

## Protected code: nearby messaging and the mesh

The nearby messaging system (Bluetooth, Wi-Fi, Wi-Fi Aware, Wi-Fi Direct and the mesh that joins them) took a lot of work and is working. **UI and design work must not change it.** Screens may call it as they do now, but must not edit, move, rename, reformat or delete these files, or change their behaviour:

- Android mesh and transport: `LocalMesh.kt`, `MeshHub.kt`, `MeshService.kt`, `MeshLog.kt`, `MeshBluetooth.kt`, `MeshWifi.kt`, `MeshWifiAware.kt`, `MeshWifiDirect.kt`, `FloodGuard.kt`, `EffortStamp.kt`
- Android encryption, relay and storage: `SecureModel.kt`, `EndpointRepository.kt`, `NativeBridge.kt`
- Their tests in `android/app/src/test/` and `android/app/src/androidTest/`
- Permissions, services and receivers in `AndroidManifest.xml`
- The Rust code: `core/`, `endpoint/`, `native/`, `groups/`

(The Android files are in `android/app/src/main/java/org/yapmessenger/app/`.)

Screens and styling (`*Screen.kt`, `SecureScreens.kt`, `YapApp.kt`, `YapComponents.kt`, `YapButtons.kt`, `YapTheme.kt`, `DesignPreview.kt`, the composables in `Profile.kt`, and `res/`) are open to UI work. If a redesign needs something new from a protected file, stop and ask for that change separately, with its own review. Do UI work on its own branch, and run the unit and instrumented tests before merging.

## Design direction

Read [docs/design-system.md](docs/design-system.md) before changing the interface. Our reference is the **approved refined six-screen v2 mockup**, based on the first concept: dark ink, electric lime, cobalt, restrained coral, expressive typography and a living network visualisation. The approved image is linked from the design document; unrelated, busier alternatives are not our target.

## Design review

Use these upstream design skills **when they are installed in your coding agent**:

- UI UX Pro Max: https://github.com/nextlevelbuilder/ui-ux-pro-max-skill
- Impeccable: verify the upstream repository and licence before adding it.
- Emil Design Engineering: https://github.com/emilkowalski/skills
- Taste Skill: https://github.com/tasteskill/tasteskill

These are references, **not installed skills** in this repository. Don't claim a skill ran unless you loaded its instructions and applied them. Review third-party instructions and licences before installation.

For UI changes, check hierarchy, contrast, text scaling, touch targets, reduced motion, navigation, loading/error states, privacy and feasibility. Never invent nearby devices, measured distances, delivery confirmations or relay routes for the sake of a prettier screen.

## Engineering

Before changing paired Android messaging, read [the endpoint contract](docs/android-endpoint-v1.md) and [release boundaries](docs/debug-release-0.2.md). Never infer an independent audit, physical multi-hop validation or production readiness from emulator tests.

## Lean code

These rules are adapted from [Ponytail](https://github.com/DietrichGebert/ponytail) (MIT, [licence](docs/licences/ponytail-MIT.txt)). **Everything above comes first**: where a rule here disagrees with the project decisions, the protected code or the security guardrails, follow those. Lean code is never a reason to change protected code, cryptography or a written specification without the approval they need.

Before writing, read the task and the code it touches. List every place the change must reach: callers, tests, fixtures, config and exports. Check what it could break for users. Then take the first option that fully works:

1. Does it need to exist? Skip features, options and flexibility nobody asked for, and say so in one line.
2. Is it already in this codebase? Use it the way the surrounding code does.
3. Does the standard library or Android do it? Use that, unless Yap has its own component.
4. Does an installed dependency do it? Use it. Never add a dependency for a few lines.
5. Otherwise, write the minimum code that works and reads at a glance.

- Finish every part the task needs, including the callers, tests and fixtures the change breaks.
- Add no abstraction, wrapper, option or "for later" code nobody asked for. Deleting beats adding. Keep the existing layers and conventions.
- Comment only on the why that the code cannot show.
- For a bug, check every caller of the function first, then fix the cause once in the shared code.
- Code that is moved or merged keeps its error handling and validation.
- New logic that is not trivial leaves a small test.
- Mark a shortcut with a known limit: `shortcut: <the limit>, <when to upgrade>`.

Never cut validation of anything from outside, error handling that prevents data loss, security, accessibility, or anything I asked for.
