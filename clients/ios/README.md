# Parlour for iPhone: TestFlight and App Review

This target packages the phone client, not the car or offline prototypes.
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

## Store copy and access

- Name pending clearance: Parlour. Subtitle: Video from your own server.
- Description: Browse movies and series on your Parlour server. Pick a profile,
  resume a video and choose subtitles. Requires an existing account on a
  reachable HTTPS Parlour server. No media or subscription is included.
- Keywords: media server,movies,series,streaming,subtitles
- Capture Home, title details and playback on an accepted iPhone display size
  using only [review media](../../docs/STORE-DEMO.md). Remove personal addresses.
- Publish a support URL and [privacy page](../../docs/PHONE-PRIVACY.md). Confirm
  the publisher contact, retention, demo logging and App Privacy answers. Make
  the policy accessible in the app before submitting. Finish name clearance,
  content rights and age rating before publication.
- Review notes: Enter the supplied HTTPS server address and sign in with the
  review account. Choose Review, then Movies → Parlour Test Pattern → Play.
  Choose English. Tap Done and reopen the movie to check resume. Supply access
  privately in App Store Connect, including the server URL, not in public copy.

## TestFlight before release

1. With upload approval, distribute the validated archive to App Store Connect.
   Wait for processing, resolve compliance and assign an internal group (up to
   100 eligible App Store Connect users). External testing supports up to 10,000
   testers and may require Beta App Review. Get approval before invitations or review.
2. On upload day, schedule a replacement build for day 75 with a second alert
   on day 85. Verify the expiry in TestFlight. Builds expire after 90 days.
3. What to Test: sign in, relaunch, reopen a saved server, choose a profile,
   play with captions and check resume on another device. Try the [network
   check](../README.md#ios-network-check-s3) and Forget. Report the iOS version,
   device and playback time without credentials or signed URLs.
4. Check crashes and feedback, repeat on the oldest supported household phone,
   then select the tested build for App Review only after owner approval.
