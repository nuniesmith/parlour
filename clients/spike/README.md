# KMP0: shared screens, native playback

Keep testing B. Do not commit the phone apps to shared screens yet.
An iOS-only accessibility or scrolling failure would favour SwiftUI on
iOS and Compose on Android. A shared UI failure on both favours A.
Audio session failures need native fixes under either choice.

The app uses a generated one-minute test tone, not a server stream.
It repeats one book across 100 rows to exercise scrolling. Gradle generates
the shelf and book projections from [the server contract](../../docs/mobile-api.yaml).
The JVM test reads a partial response with extra server fields and a 64-bit duration.

| D56 check | Result |
| --- | --- |
| iOS Home and player | Pass on iPhone 15 Pro simulator, iOS 17.5. Selected the first row and pressed Play. |
| iOS playback | AVPlayer advanced from 0 to 7 seconds. Physical audio output and network playback untested. |
| Background and lock screen | iPhone SE (3rd generation), iOS 26.5 simulator: after Play and +10, the counter advanced from 12 to 28 seconds across Settings in the same process. Test actual audio continuity and remote Play/Pause on both locked phones. |
| Android Home, player and service | SDK 35 debug APK built and verified with apksigner (v2), minimum API 26. No connected phone. Verify Media3 notification, seek, background and resume. |
| CarPlay and Android Auto | Both browsing paths compile. The native CarPlay scene and Android MediaLibraryService offer North Channel and share the phone player. Neither car surface has been run. CarPlay requires Apple's audio entitlement. |
| Oldest household iPhone | Pending. Profile repeated full-list flicks in a release build with Instruments and record hitches. |
| VoiceOver | Pending. Check reading order, titles, current time and actions; play, seek and return without sight. |

## Phone check

Open North Channel at low volume. Start the pulsing tone, skip forward
10 seconds, then back. Lock the phone for 15 seconds. Check that the tone
continues, pause and resume from the lock screen, then unlock and compare
elapsed time. Report phone model, OS, elapsed time and any missing control.

For Android Auto, connect the test phone to the desktop head unit. For
CarPlay, use a signed build with `com.apple.developer.carplay-audio` and
connect to a CarPlay display. Select North Channel from Audiobooks, then
pause in the car and resume on the phone. Check that only one player runs.
The car sample never opens a server library or accepts arbitrary media URLs.

## N1 first step

The shared resolver tries configured LAN, tailnet, public and finally the
original address once each. It skips a failed origin and requires the
expected server ID. The sample stays offline. The [phone app](../README.md)
uses the resolver with real HTTPS probes. Public identity alone does not
establish trust.

## Reproduce

Use JDK 21, Gradle 8.14.3 and FFmpeg in this directory. Run `gradle jvmTest`.
On Apple Silicon with Xcode and one booted iOS 17.2+ simulator, run
`gradle linkDebugFrameworkIosSimulatorArm64` then `bash ios/simulator.sh`.
The default target installs only the spike. `bash ios/simulator.sh phone`
installs the separate [S1 client](../README.md#ios-s1). A physical iPhone needs a
signed host with background audio and the device framework instead.

For Android, set `ANDROID_HOME` to a licensed SDK with platform and build
tools 35. Run `gradle :android:assembleDebug` and install the debug APK
on a test phone. The sample needs no account or media library.
