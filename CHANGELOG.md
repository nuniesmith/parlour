# Changelog

What changes for someone who runs Parlour, newest release first. Each section is also that release's notes on GitHub, which keeps line breaks, so a paragraph here is one line.

## 0.1.0

The first numbered release. Parlour runs every day on its owner's server, and now looks for other people's libraries, devices and graphics cards.

**What is in it:** a server and web UI for movies, shows, music, audiobooks, podcasts, live TV with a guide, and internet radio. Each profile has its own history, playlists, recommendations and limits.

**To install it,** follow the [steps in the README](https://github.com/nuniesmith/parlour#try-it). You need Docker on a 64-bit Intel or AMD machine.

**What nobody has proven yet:**

- Converting video on an Intel or AMD graphics card. On NVIDIA, only a short test has passed. Without a card, the processor does it.
- The Android and Fire TV apps on real devices. You [build them yourself](https://github.com/nuniesmith/parlour/blob/v0.1.0/clients/README.md). The iOS app has no public build.
- Paying a podcast from a real Lightning wallet.

**Before you trust it:** keep your current server, reach this one over your own network or a private one such as Tailscale, and back up the database before each update. An older image can't open a database that a newer one upgraded.

[Tell us how it went](https://github.com/nuniesmith/parlour/issues/new/choose), also when it went well.
