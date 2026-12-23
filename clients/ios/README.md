# Parlour for iPhone: internal TestFlight

This target packages the phone client, not the car or offline prototypes.
It ships through **internal TestFlight only** (D106): no App Store listing,
no external testers and no App Review, so every server stays on the tailnet.
Use [the simulator host](../README.md#ios-s1) for local development.

Before uploading, cold-launch the phone host twice on iOS 27 and check that
Sign in appears both times. Build 1 crashed before displaying a window on
iOS 27.2.1. The simulator now reads the release scene manifest from `Info.plist`.

Enter a hostname without a scheme to use HTTPS. On fresh and saved sign-ins,
one profile without a PIN opens Home directly. Check that multiple profiles
still offer a choice and a protected profile still requires its PIN.
Check that the archived app also names `PhoneScene` as its window delegate.

On Home, swipe through Continue watching, Next up and Recently added. Empty
shelves stay hidden. Check that both poster artwork and text-only covers open
the title details and that Movies and Shows open their libraries. Scroll a
library past 60 titles, open one, and check that Back returns to the same place.

## Automatic internal builds

Before merging, create a `testflight` GitHub environment under Settings →
Environments. Restrict deployments to the `main` branch only. Add these
environment secrets from App Store Connect → Users and Access → Integrations
→ App Store Connect API → Team Keys. Use a dedicated team key with access to
automatic signing (Admin works). Apple only offers the private key once.

- `ASC_KEY_ID`: the key ID for the downloaded key.
- `ASC_ISSUER_ID`: the team's issuer UUID, not the Apple team ID.
- `ASC_PRIVATE_KEY_B64`: on macOS run `base64 -i ~/Downloads/AuthKey_YOURKEYID.p8 | pbcopy`
  and paste directly into GitHub. Pasting the `.p8` file's text, including its
  BEGIN and END lines, also works. Treat either like the original private key.

Household TestFlight runs on main pushes affecting the iOS host, shared or
iOS Kotlin, Gradle configuration, mobile schema or workflow. Markdown is
excluded. For a fresh build use Actions → Household TestFlight → Run workflow
on main. Use this instead of a parallel manual upload: the workflow numbers
builds from its run counter plus two, after manual builds 1 and 2. Reruns
append the attempt number. Do not rerun old commits after a newer upload.

GitHub success means Apple accepted the upload, not that processing passed.
The existing Amp subscription **Parlour build processing** handles What to
Test, Household assignment and the install link after processing. Keep that
subscription enabled or perform step 1 under Release a build manually after
processing, without uploading again. No server credentials or VPN are needed.

## Archive locally

On an Apple Silicon Mac with JDK 21, Gradle 8.14.3, XcodeGen and Xcode 27,
run from `clients/ios` after every Kotlin or API change. XcodeGen links the
static device framework, so Xcode alone does not rebuild Kotlin. From April
2027 App Store Connect refuses builds made with an iOS SDK older than 27
(ITMS-90725); the TestFlight workflow runs on GitHub's `xcode-27` image with
Xcode 27.2 and fails an archive built with an older SDK.

```sh
gradle -p ../spike jvmTest linkReleaseFrameworkIosArm64
xcodegen generate
xcodebuild -scheme Parlour -destination 'generic/platform=iOS' \
  -archivePath build/Parlour.xcarchive CODE_SIGNING_ALLOWED=NO archive
```

For a signed build, use a Mac with the team's App Store Connect key
(`ASC_KEY_ID`, `ASC_ISSUER_ID`, `ASC_KEY_PATH`). The bundle ID
`com.nuniesmith.parlour` and team `KURKXTF337` are set in `project.yml`, and
`Info.plist` declares HTTPS-only encryption, so builds need no compliance
answer. The team has no registered devices, so archive unsigned and let the
export sign for App Store distribution and upload. Take the build number from
App Store Connect (one more than the last upload):

```sh
A=(-allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH"
   -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
xcodebuild -scheme Parlour -configuration Release -destination 'generic/platform=iOS' \
  -archivePath build/Parlour-"${BUILD_NUMBER:?}".xcarchive \
  CURRENT_PROJECT_VERSION="$BUILD_NUMBER" CODE_SIGNING_ALLOWED=NO archive
xcodebuild -exportArchive -archivePath build/Parlour-"$BUILD_NUMBER".xcarchive \
  -exportOptionsPlist Internal.plist -exportPath build/export-"$BUILD_NUMBER" "${A[@]}"
```

`Internal.plist` restricts builds to internal testing and sets `method` to `app-store-connect`, `destination` to
`upload`, `signingStyle` to `automatic` and `teamID` to `KURKXTF337`. The export
uploads, so run it only for a build you mean to ship. Apple allows about 20
uploads per app per day. Do not use the simulator Keychain entitlement.

The app runs on iPhone and iPad (all four orientations on iPad).

## Testers

Internal testers are users of the App Store Connect team, up to 100. Add each
household tester with the most limited role that allows TestFlight access, and
give them access to this app only. Their iPhone needs the Tailscale app, signed
in to the tailnet, because every Parlour address is tailnet-only. Testers sign
in with their own Parlour account at `https://parlour.7gram.xyz`, the sullivan
test instance, which is also the test server until Parlour replaces Emby.

The App Store Connect record is **Parlour Client** (app 6850023156); the home
screen shows Parlour. Testers are in the internal group **Household**. Build 1
was uploaded 2026-12-20 and expires around 2027-03-20.

## Release a build

1. With upload approval, export and upload as above. Wait for processing
   (5 to 30 minutes), set What to Test and add the build to Household.
   Internal builds need no Beta App Review.
2. On upload day, schedule a replacement build for day 75 with a second alert
   on day 85. Verify the expiry in TestFlight. Builds expire after 90 days.
3. What to Test: sign in, relaunch, reopen a saved server, choose a profile,
   play with captions and check resume on another device. Try the [network
   check](../README.md#ios-network-check-s3) and Forget. Report the iOS version,
   device and playback time without credentials or signed URLs.
4. Check crashes and feedback in TestFlight, and repeat on the oldest
   supported household phone before telling the household to update.

## Household verification

Use https://parlour.7gram.xyz over Tailscale through Princess to Sullivan.
The separate demo was retired on 2026-12-21. Build 2 launched and connected
on the owner's iPhone. Record playback results against the build tested;
that launch check does not cover later changes or iPad.
