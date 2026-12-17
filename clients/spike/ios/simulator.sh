#!/bin/bash
set -eu
# Run from clients/spike after linkDebugFrameworkIosSimulatorArm64.
app=build/Parlour.app
mkdir -p "$app"
ffmpeg -loglevel error -y -f lavfi -i 'sine=frequency=440:duration=60' -af 'volume=0.15,tremolo=f=1' "$app/sample.wav"
plutil -create xml1 "$app/Info.plist"
plist="$app/Info.plist"
plutil -insert CFBundleIdentifier -string org.parlour.spike "$plist"
plutil -insert CFBundleName -string Parlour "$plist"
plutil -insert CFBundleExecutable -string Parlour "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert UILaunchScreen -dictionary "$plist"
plutil -insert CADisableMinimumFrameDurationOnPhone -bool true "$plist"
plutil -insert UIBackgroundModes -json '["audio"]' "$plist"
xcrun --sdk iphonesimulator swiftc -parse-as-library -Xlinker -dead_strip -target arm64-apple-ios17.2-simulator \
    -F build/bin/iosSimulatorArm64/debugFramework -framework ParlourSpike ios/App.swift -o "$app/Parlour"
codesign -s - -f "$app"
xcrun simctl install booted "$app"
xcrun simctl launch booted org.parlour.spike
