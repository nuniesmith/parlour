# Parlour clients

Thin clients only: connect to a Parlour server, browse, play.
All catalog, users, and transcoding live in the Rust server.

A server entry holds several addresses, tried in order:
**LAN -> Tailscale -> public** (see `docs/ARCHITECTURE.md` §3).

## Android phone (N1–N3)

Use JDK 21, Gradle 8.14.3 and Android SDK 35 with `ANDROID_HOME` set.
From `clients/spike`, run `gradle jvmTest :phone:testDebugUnitTest :phone:assembleDebug`.
The phone APK appears under `clients/android/build/outputs/apk/debug/`.
It installs separately from the offline `:android` audio prototype.

Install the matching server first. Enter its HTTPS origin without a path,
sign in and select a profile. The phone remembers one account per origin.
Forget removes the local copy; revoke the sign-in in web Settings → Devices.
Set HTTPS LAN, tailnet and public addresses before signing in. The phone
skips HTTP entries, even on a private network. Sign in again after changing
the address list. No Google Play Services dependency is required.

Check Home, search and a series down to an episode. Try a direct MKV with
embedded PGS and multiple audio tracks, then an HLS conversion. Use the
Media3 settings and captions controls. Only tracks carried by the stream
or supplied as WebVTT are available; a converted stream can lose PGS or
alternate audio. Leave after 30 seconds and reopen to check progress.
Switch networks during playback to check that a new plan starts near the
old position. The app retries other matching origins once each.

## Phone clients — D56
The [KMP0 spike](spike/README.md) tests shared Compose screens with
native playback before the production clients choose a UI architecture.
