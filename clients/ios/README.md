# Parlour for iPhone: internal TestFlight

This target packages the phone client, not the car or offline prototypes.
It ships through **internal TestFlight only** (D106): no App Store listing,
no external testers and no App Review, so every server stays on the tailnet.
Use [the simulator host](../README.md#ios-s1) for local development.

## Archive locally

On an Apple Silicon Mac with JDK 21, Gradle 8.14.3, XcodeGen and Xcode,
run from `clients/ios` after every Kotlin or API change. XcodeGen links the
static device framework, so Xcode alone does not rebuild Kotlin.

```sh
gradle -p ../spike jvmTest linkReleaseFrameworkIosArm64
xcodegen generate
xcodebuild -scheme Parlour -destination 'generic/platform=iOS' \
  -archivePath build/Parlour.xcarchive CODE_SIGNING_ALLOWED=NO archive
```

For a signed archive, use a Mac signed in to the developer team. Confirm the
registered bundle ID matches the App Store Connect record. Set `APPLE_TEAM_ID`,
`BUNDLE_ID` and an unused numeric `BUILD_NUMBER` locally. Replace the last
command above with:

```sh
xcodebuild -scheme Parlour -destination 'generic/platform=iOS' \
  -archivePath build/Parlour-"${BUILD_NUMBER:?}".xcarchive \
  DEVELOPMENT_TEAM="${APPLE_TEAM_ID:?}" PRODUCT_BUNDLE_IDENTIFIER="${BUNDLE_ID:?}" \
  CURRENT_PROJECT_VERSION="$BUILD_NUMBER" -allowProvisioningUpdates archive
```

Neither command uploads. Validate the signed archive in Organizer with an
Apple-supported submission SDK. Check provisioning, privacy reports and required
reason APIs for the linked Kotlin/Compose runtime. Confirm encryption answers
against the final binary. Do not use the simulator Keychain entitlement.

## Testers

Internal testers are users of the App Store Connect team, up to 100. Add each
household tester with the most limited role that allows TestFlight access, and
give them access to this app only. Their iPhone needs the Tailscale app, signed
in to the tailnet, because every Parlour address is tailnet-only. Testers sign
in with their own Parlour account. For a clean check, use the `review` account
on the [test server](../../docs/STORE-DEMO.md).

## Release a build

1. With upload approval, distribute the validated archive to App Store Connect.
   Wait for processing, answer export compliance and add the build to the
   internal group. Internal builds need no Beta App Review.
2. On upload day, schedule a replacement build for day 75 with a second alert
   on day 85. Verify the expiry in TestFlight. Builds expire after 90 days.
3. What to Test: sign in, relaunch, reopen a saved server, choose a profile,
   play with captions and check resume on another device. Try the [network
   check](../README.md#ios-network-check-s3) and Forget. Report the iOS version,
   device and playback time without credentials or signed URLs.
4. Check crashes and feedback in TestFlight, and repeat on the oldest
   supported household phone before telling the household to update.

## Publishing later

App Review and external TestFlight both need a server Apple's reviewers can
reach, which a tailnet-only server is not. Publishing needs a new decision
first (D106): a built-in demo mode, or a public test server for the review
window. The [privacy draft](../../docs/PHONE-PRIVACY.md) is kept for that, along
with this listing draft: name Parlour, pending clearance; subtitle "Video from
your own server"; keywords media server, movies, series, streaming, subtitles.
