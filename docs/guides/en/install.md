---
title: Install and update
description: Install LettAi on macOS or Windows, and keep it up to date.
---

Choose the installer for your computer on the [download page](/en/download/), then open it to install.

## Installing on your system

### macOS

- The published macOS installer is for **Apple silicon (M series)**. Click the Apple menu in the top-left corner → **About This Mac**, and check **Chip**. An Intel Mac is not supported by the current release.
- The macOS build is notarized by Apple and opens normally after download.
- If you use [Homebrew](https://brew.sh/) on Apple silicon, you can also install LettAi from a terminal with `brew install --cask lettai`.

### Windows

- The published installer is **x64** (64-bit Intel or AMD). Run it and follow the steps on screen. Windows on ARM is not included in the current release.
- If Windows shows a blue security prompt the first time you open it, click **More info** → **Run anyway**.

## Keeping LettAi up to date

LettAi checks for new versions shortly after launch and while running. Manage updates under **Settings → About**.

- Checks and downloads use **GitHub** only. Release notes and project links always stay on GitHub.
- **Automatic updates (default)**: once an update is downloaded, choose **Restart now**, or keep working and let it install the next time you quit LettAi completely. LettAi never restarts on its own.
- **Manual checks**: click **Check for updates** at any time. If you turn off automatic updates, you can read the release notes first and choose when to download.

:::note
Closing the window while keeping LettAi in the background does not install an update — quit the app completely to finish upgrading. On macOS, upgrading from an older unsigned build to a signed one asks for Keychain access once; choose **Always Allow**.
:::

Want to keep a backup before upgrading? See [how to back up your local data](/en/docs/troubleshooting/#where-is-my-data-stored-how-do-i-back-it-up).
