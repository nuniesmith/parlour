#!/bin/bash
set -eu
# Run from clients/spike after linkDebugFrameworkIosSimulatorArm64.
target=${1:-spike}
flags=()
case "$target" in
    spike) source=ios/App.swift ;;
    phone) source=../ios/App.swift
        flags=(-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker ios/phone-simulator.plist) ;;
    *) echo 'Expected spike or phone' >&2; exit 2 ;;
esac
app=build/$target/Parlour.app
mkdir -p "$app"
if [ "$target" = spike ]; then
    ffmpeg -loglevel error -y -f lavfi -i 'sine=frequency=440:duration=60' -af 'volume=0.15,tremolo=f=1' "$app/sample.wav"
fi
plutil -create xml1 "$app/Info.plist"
plist="$app/Info.plist"
plutil -insert CFBundleIdentifier -string "org.parlour.$target" "$plist"
plutil -insert CFBundleName -string Parlour "$plist"
plutil -insert CFBundleExecutable -string Parlour "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert UILaunchScreen -dictionary "$plist"
plutil -insert UIUserInterfaceStyle -string Dark "$plist"
plutil -insert UIBackgroundModes -json '["audio"]' "$plist"
plutil -insert CADisableMinimumFrameDurationOnPhone -bool true "$plist"
if [ "$target" = phone ]; then
    manifest=$(plutil -extract UIApplicationSceneManifest json -o - ../ios/Info.plist)
    plutil -insert UIApplicationSceneManifest -json "$manifest" "$plist"
fi
if [ "$target" = spike ]; then
    plutil -insert UIApplicationSceneManifest -json '{"UIApplicationSupportsMultipleScenes":true,"UISceneConfigurations":{
        "UIWindowSceneSessionRoleApplication":[{"UISceneDelegateClassName":"PhoneScene"}],
        "CPTemplateApplicationSceneSessionRoleApplication":[{"UISceneClassName":"CPTemplateApplicationScene","UISceneDelegateClassName":"CarScene"}]
    }}' "$plist"
fi
xcrun --sdk iphonesimulator swiftc -parse-as-library -Xlinker -dead_strip -target arm64-apple-ios17.2-simulator \
    ${flags[@]+"${flags[@]}"} -F build/bin/iosSimulatorArm64/debugFramework -framework ParlourSpike "$source" -o "$app/Parlour"
codesign -s - -f "$app"
xcrun simctl install booted "$app"
xcrun simctl launch --terminate-running-process booted "org.parlour.$target"
