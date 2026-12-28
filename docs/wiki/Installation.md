# Installation

Windows 10 and Windows 11 (x64) are supported, and Windows 11 on ARM64 with the same installer: native ARM64 apps load an ARM64 component, while the input engine itself runs through the x64 emulation of Windows. 32-bit apps are covered too.

## Which file to download

Get it from [Releases](https://github.com/0x696c757a696f/fcitx5-windows-next/releases). Most people only need the installer.

| File | What it is | For |
| :-- | :-- | :-- |
| `fcitx5-windows-<version>-setup.exe` | Installer with all dictionaries. Works as soon as it is installed. | A first install |
| `fcitx5-windows-<version>-online-installer.exe` | Online installer without dictionaries: it keeps the installed ones when they match the new version and downloads the data pack only when they differ. | Updating an existing install |
| `fcitx5-windows-<version>-portable.zip` | Portable build. Extract and run; settings stay in the folder. | Trying it out, or not installing |
| `fcitx5-windows-data-<id>.7z` | Data pack (dictionaries, language models, Rime data). The online installer downloads it by itself. | Only for updating offline |
| `*.fcpkg` | Plugin packages. | Nobody by hand: install plugins from Settings |

The other files on a release page are the plugin index, signatures, SBOM and build provenance. They are for verification and are not installed.

## Install

1. Run `setup.exe`. Windows asks once for administrator rights.
2. Choose which Chinese the input method appears under: **Chinese (Simplified, China)**, **Chinese (Traditional, Taiwan)**, or both. Windows groups keyboards by language, so pick one you have already added in Windows: under a language you have not added, Windows adds that language to the input list too, the input method appears twice, and the extra entry cannot be removed without installing that language. Setup preselects from the languages you have added; updates, including automatic ones, keep the earlier choice, and running the installer again changes it. For a silent install, pass `/TSFLANGUAGES=zh-CN`, `zh-TW` or `both`.
3. Pre-releases have no Authenticode signature yet, so SmartScreen may warn about an unknown publisher. Choose **More info → Run anyway**. To check the file first, follow "How to verify" on the release page.
4. Press <kbd>Win</kbd> + <kbd>Space</kbd> and switch to **Fcitx5**.

The program is installed in `Program Files\Fcitx5`; your settings and dictionaries are in `%LOCALAPPDATA%\Fcitx5`.

## Portable build

1. Extract the zip to any folder you can write to without administrator rights.
2. Run `Start Fcitx5.exe`. The first start asks once for administrator approval to register the input method with Windows.
3. Open Settings with `Fcitx5 Settings.exe`.
4. When you are done with it, run `Unregister Fcitx5.exe` and delete the folder.

Settings and dictionaries of the portable build live in its `data` folder. It does not update itself; download the new zip to update.

## Update

An installed copy checks for a new version once a day by default: it downloads in the background, verifies the official signatures and shows a notification when the update is ready. Click it to update: Windows asks once for administrator rights, and the input method keeps working meanwhile.

- The switch is under **Settings → General → Updates**. **Include pre-releases** also takes versions marked as pre-release.
- You can also download the new `setup.exe` or `online-installer.exe` and run it; it updates in place and keeps your settings.
- Offline: download the data pack first, then run `fcitx5-windows-<version>-online-installer.exe /DATAPACK=<path to the data pack>`.

## Uninstall

In Windows **Settings → Apps → Installed apps**, find Fcitx5 and choose Uninstall. This removes the program and the input method registration. Your settings and dictionaries (`%LOCALAPPDATA%\Fcitx5`) are kept; delete that folder yourself if you no longer want them.
