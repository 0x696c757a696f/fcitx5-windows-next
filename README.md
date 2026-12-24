<div align="center">

<img src="docs/assets/banner.svg" alt="Fcitx5 for Windows Next" width="100%">

<h3>Fcitx5, natively integrated with Windows.</h3>

<p>One system-level TSF entry, the full Fcitx5 Core and addon ecosystem behind it,<br>and a native candidate window, settings and package manager written in Rust.</p>

[![Release](https://img.shields.io/github/v/release/0x696c757a696f/fcitx5-windows-next?include_prereleases&sort=semver&style=for-the-badge&logo=github&label=release&color=05A050)](https://github.com/0x696c757a696f/fcitx5-windows-next/releases)
[![Core CI](https://img.shields.io/github/actions/workflow/status/0x696c757a696f/fcitx5-windows-next/core.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=Core%20CI)](https://github.com/0x696c757a696f/fcitx5-windows-next/actions/workflows/core.yml)
[![Developer Preview](https://img.shields.io/badge/status-Developer%20Preview-F97316?style=for-the-badge)](#-status)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-3B82F6?style=for-the-badge)](LICENSE)
<br>
[![Windows](https://img.shields.io/badge/Windows-TSF-0078D4?style=flat-square&logo=windows11&logoColor=white)](#-architecture)
[![Rust](https://img.shields.io/badge/Rust-1.100-B7410E?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Arch](https://img.shields.io/badge/arch-x64%20%7C%20x86%20%7C%20ARM64-6E56CF?style=flat-square)](#-build-from-source)
[![Fcitx5](https://img.shields.io/badge/engine-Fcitx5%20Core-2EA043?style=flat-square)](https://github.com/fcitx/fcitx5)
[![Downloads](https://img.shields.io/github/downloads/0x696c757a696f/fcitx5-windows-next/total?style=flat-square&logo=github&label=downloads&color=0F766E)](https://github.com/0x696c757a696f/fcitx5-windows-next/releases)

**English** · [简体中文](README.zh-CN.md)

<a href="https://github.com/0x696c757a696f/fcitx5-windows-next/releases"><img src="https://img.shields.io/badge/Download-Installer%20%7C%20Portable-05A050?style=for-the-badge&logo=windows11&logoColor=white" alt="Download" height="40"></a>

[Quick start](#-up-and-running-in-three-steps) · [Candidate window](#-candidate-window) · [Themes](#-themes) · [Input methods](#-input-methods-and-plugins) · [Measured](#-measured) · [Download](#-download) · [FAQ](#-faq) · [Docs](#-documentation) · [Build](#-build-from-source) · [Code signing](#-code-signing-policy) · [Sponsor](#-sponsor)

</div>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/showcase-dark.png">
  <img src="docs/assets/showcase-light.png" alt="The Appearance page of Fcitx5 Settings with the candidate window" width="92%">
</picture>
<br><sub>Real window captures of the Appearance page and the candidate window; the backdrop and shadows are added.</sub>
</p>

> [!WARNING]
> **Developer Preview:** built for development and evaluation, and not yet through every release gate. See [Status](#-status).

## 🚀 Up and running in three steps

1. Download `fcitx5-windows-<version>-setup.exe` from [**Releases**](https://github.com/0x696c757a696f/fcitx5-windows-next/releases) and run it. To try it without installing, take the portable build, extract it and run `Start Fcitx5.exe`.
2. Press <kbd>Win</kbd> + <kbd>Space</kbd> to switch to **Fcitx5** and type. Pinyin is the default, and Rime (with the Frost scheme) is already installed.
3. Open **Fcitx5 Settings** from the Start menu to add input methods, install plugins and pick a theme. Every change applies at once; there is no Apply button.

| Key | What it does |
| :-- | :-- |
| <kbd>Shift</kbd> | Switch between Chinese and English; the code typed so far is committed |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> | Next input method |
| <kbd>1</kbd> – <kbd>9</kbd>, <kbd>Space</kbd> | Pick a candidate; Space picks the first |
| <kbd>PageUp</kbd> / <kbd>PageDown</kbd>, arrow keys | Turn the page, or move through the scroll layout |
| <kbd>Ctrl</kbd> + <kbd>`</kbd> | Rime scheme menu |

Both switch keys can be changed in **Settings → Input Methods**. The [Getting Started](docs/wiki/Getting-Started.md) wiki page goes into more detail.

## ✨ Why this one

<table>
<tr>
<td width="33%" valign="top">

### 🐧 Real Fcitx5
Input behavior comes straight from **Fcitx5 Core** and its addon ecosystem: Rime, Pinyin, Mozc and more. Not a rewrite, not an imitation.

</td>
<td width="33%" valign="top">

### 🪟 One TSF entry
Windows sees **one** input method instead of one per addon. Switching between schemes is left to Fcitx.

</td>
<td width="33%" valign="top">

### ⚡ Fast and quiet
About 1 ms from key press to result, and almost no CPU wake-ups while idle. The numbers are under [Measured](#-measured).

</td>
</tr>
<tr>
<td valign="top">

### 🎨 Native candidate window
Rendered with DirectWrite, scaled per monitor, following the system light or dark mode. Thirteen themes are built in, and you can write your own.

</td>
<td valign="top">

### 🔒 Keys stay on your PC
Networking, downloads and updates sit outside the typing path and never see your keys or what you committed. When something fails, keys pass through untouched instead of blocking input.

</td>
<td valign="top">

### 📦 Plugins and updates that roll back
Plugins and new versions are signature-checked before they are switched on, and rolled back when that fails. Updating does not interrupt typing.

</td>
</tr>
</table>

## 🎯 Candidate window

These are real captures of the candidate window. Light and dark follow your GitHub theme.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-layouts-dark.png">
  <img src="docs/assets/candidate-layouts-light.png" alt="Candidate window in scroll, stacked and vertical_text layouts" width="100%">
</picture>

**Scroll mode, expanded.** With many candidates the scroll layout opens into a grid; arrow keys, PageUp / PageDown and Home / End move through it.

<table>
<tr>
<td width="50%" align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-scroll-rows-dark.png">
  <img src="docs/assets/candidate-scroll-rows-light.png" alt="Horizontal: one page per row" width="100%">
</picture>
<br><sub>Horizontal: one page per row</sub>

</td>
<td width="50%" align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-scroll-expanded-dark.png">
  <img src="docs/assets/candidate-scroll-expanded-light.png" alt="Vertical: one page per column" width="100%">
</picture>
<br><sub>Vertical: one page per column</sub>

</td>
</tr>
</table>

<sub>Captured from the built `fcitx5-ui.exe --demo` by the [README Screenshots](.github/workflows/readme-screenshots.yml) workflow.</sub>

<details>
<summary><b>All layouts and label styles</b></summary>

| Layout | `layout_type` | Description |
| :-- | :-- | :-- |
| Automatic | `automatic` | Paged horizontal list that falls back to vertical when the screen has no room |
| Stacked | `stacked` | Classic vertical list, paged |
| Flow | `flow` | Horizontal, wraps when it runs out of width |
| Scroll | `scroll` | Scrolls horizontally or vertically; arrow keys / PageUp / PageDown / Home / End follow the layout direction |
| Vertical text | `vertical_text` | Candidates written vertically, columns right-to-left or left-to-right |

Label styles are `plain`, `dot`, `paren`, `bracket` and `circled`. They change the look only, not the selection keys.

</details>

## 🖥️ Taskbar indicator and switch hint

- **The taskbar indicator** shows the first character of the scheme or input method name (白 for 白霜拼音, 拼 for Pinyin, あ, 한) and A while typing English. Left-click switches between Chinese and English, right-click opens the menu (Rime's scheme switch, redeploy and sync are there), and hovering shows the name of the input method and scheme.
- **Icons that schemes and input methods bring along.** When a Rime scheme sets `icon` / `ascii_icon` under `schema` (the same keys Weasel uses), the indicator and the hint show that `.ico`; other plugins use the Fcitx icon they already bring, or can ship `status-icons/<input method id>.ico`. Without an icon the glyph is used.
- **Switch hint.** After you switch between Chinese and English or change the scheme, the current state appears next to the caret for about a second without taking focus. Turn it off under **Settings → General → Switch hint** if you do not want it.
- **High-DPI displays.** The candidate window, Settings, the indicator and the hint are all drawn at the scale of the monitor they are on, so each stays sharp when monitors use different scales.

## 🎨 Themes

Thirteen themes are built in, each with a light and a dark variant. Pick one in **Settings → Appearance**.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/themes-en-dark.png">
  <img src="docs/assets/themes-en-light.png" alt="The thirteen built-in themes: Default, Ink, Azure, Sakura, Nord, Amber, Graphite, Celadon, Cinnabar, Indigo, Lavender, Sunset, Fluent" width="100%">
</picture>

<sub>Drawn from each theme's `theme.toml`; an illustration, not a window capture.</sub>

A theme is one TOML file that sets colors and shape only (corner radius, border, padding, shadow, label style). Copy [`docs/theme-template.toml`](docs/theme-template.toml) and change the colors; the [Themes](docs/wiki/Themes.md) wiki page covers the format and the contrast rules.

## ⌨️ Input methods and plugins

| | What |
| :-- | :-- |
| **Installed out of the box** | Pinyin, Shuangpin, Rime (Frost scheme, with dictionaries compiled ahead of time so the first start does not wait), Lua extensions |
| **Rime schemes** | **Settings → Rime → Get schemes** downloads Rime Ice, Wanxiang and other schemes and grammar models in one click; you can also import from this computer |
| **Chinese tables** | Wubi, Wubi Pinyin, Cangjie, Erbi, Bingchan, Wanfeng, Ziranma, Dianbaoma |
| **Other languages** | Mozc, Anthy, SKK (Japanese), Hangul (Korean), Chewing, Zhuyin, Unikey, Bamboo (Vietnamese), Thai, Sinhala, m17n, Keyman and more |

The last two rows are plugins: install them from **Settings → Add-ons & Extensions**, with no files to download by hand. The full list is on the [Input Methods and Plugins](docs/wiki/Input-Methods-and-Plugins.md) wiki page.

## 📊 Measured

CI measures these on every build and fails the build when a budget is exceeded. The numbers come from GitHub's Windows x64 runners; your machine will differ.

| What | Measured | Budget |
| :-- | :-- | :-- |
| Key latency (Pinyin, median) | about 1 ms | — |
| Key latency (Pinyin, 99th percentile) | 5.4 – 5.8 ms | 16 ms |
| CPU time over 30 idle seconds | 0 ms | — |
| Engine context switches while idle | 0.4 per second | 2 per second |
| Engine threads while idle | 11 | 16 |
| Private memory of the resident processes (Pinyin only) | 54.6 MiB | 80 MiB |
| Rime first start (Frost) | 0.33 s | 2 s |

How these are measured, and the earlier numbers, are in [`docs/requirements.md`](docs/requirements.md) (Chinese).

## 📥 Download

Get it from the [**Releases**](https://github.com/0x696c757a696f/fcitx5-windows-next/releases) page. Windows 10 / 11 x64 and Windows 11 on ARM64, with the same installer; 32-bit apps are covered too.

| File | What it is | For |
| :-- | :-- | :-- |
| `fcitx5-windows-<version>-setup.exe` | **Installer** (recommended). Installs to `Program Files\Fcitx5` and registers the input method. | A normal installation |
| `fcitx5-windows-<version>-online-installer.exe` | **Online installer.** Installs the same thing but carries no dictionaries or language models: it keeps the installed ones when they match the new version and downloads the data pack only when they changed. | Updating an existing install with a smaller download |
| `fcitx5-windows-<version>-portable.zip` | **Portable build.** Extract anywhere and run `Start Fcitx5.exe`; settings stay inside that folder. The first start asks once for administrator approval to register the input method. | Trying it out, or running without installing |
| `*.fcpkg` | **Plugins** such as Mozc, Chewing and Wubi. | You do not need to download these: install them from **Fcitx5 Settings → Add-ons & Extensions** |

Every release page explains each file (including the plugin index, signatures, SBOM and build provenance): what it is, who needs it, and how to verify it. Installing, updating and uninstalling are covered on the [Installation](docs/wiki/Installation.md) wiki page.

<details>
<summary><b>Preview builds from <code>main</code></b></summary>

Every push to `main` runs the [Preview Package](https://github.com/0x696c757a696f/fcitx5-windows-next/actions/workflows/preview-package.yml) workflow; developer preview packages are available from the run's Artifacts. They are unsigned and for testing only.

</details>

## ❓ FAQ

<details>
<summary><b>Keys conflict in a game, or its anti-cheat refuses the input method</b></summary>

List the game's executable under **Settings → General → Apps without the input method** (one name per line, such as `game.exe`). The next time that program starts, its keys go straight to the game. Background and what each anti-cheat does are in [`docs/anti-cheat-compatibility.md`](docs/anti-cheat-compatibility.md).

</details>

<details>
<summary><b>No candidate window in a fullscreen game</b></summary>

Another process draws the candidate window, and it cannot draw over exclusive fullscreen. Switch the game to borderless windowed mode.

</details>

<details>
<summary><b>Windows says “unknown publisher” when I install</b></summary>

The current pre-releases have no Authenticode signature yet, so SmartScreen warns. Every file carries both an Ed25519 and an ML-DSA-65 signature; the release page shows how to verify them.

</details>

<details>
<summary><b>Does it update itself?</b></summary>

An installed copy checks once a day, downloads the new version in the background, verifies its signatures and shows a notification; click it to update. Turn this off in **Settings → General → Updates**. Portable and preview builds do not update themselves.

</details>

More on the [Troubleshooting](docs/wiki/Troubleshooting.md) wiki page.

## 📚 Documentation

| To | Read |
| :-- | :-- |
| Install, update, uninstall | [Installation](docs/wiki/Installation.md) |
| Use it for the first time | [Getting Started](docs/wiki/Getting-Started.md) |
| Add input methods, install plugins | [Input Methods and Plugins](docs/wiki/Input-Methods-and-Plugins.md) |
| Use Rime, change schemes, sync dictionaries | [Rime](docs/wiki/Rime.md) |
| Change the theme or write one | [Themes](docs/wiki/Themes.md) |
| Edit the configuration by hand, use the command line | [Configuration](docs/wiki/Configuration.md) |
| Fix a problem | [Troubleshooting](docs/wiki/Troubleshooting.md) |
| Understand the privacy and security design | [Privacy and Security](docs/wiki/Privacy-and-Security.md) |
| Understand the internals, contribute | [Architecture](docs/wiki/Architecture.md), [Building](docs/wiki/Building.md) |

These pages are also published to this repository's [Wiki](https://github.com/0x696c757a696f/fcitx5-windows-next/wiki).

## 🧭 Architecture

```mermaid
flowchart TB
    apps["Windows apps"]
    tsf["fcitx5-tsf.dll<br/>TSF text service"]
    engine["fcitx5-engine.exe<br/>Fcitx5 Core and addons"]
    ui["fcitx5-ui.exe<br/>candidate window"]
    launcher["fcitx5-launcher.exe<br/>process supervisor"]
    apps --> tsf
    tsf -- named pipe --> engine
    engine -- named pipe --> ui
    launcher -. starts and supervises .-> engine
    launcher -. starts and supervises .-> ui

    subgraph offpath["Outside the typing path"]
        direction LR
        settings["Settings"]
        pkg["Packages and plugins"]
        update["Updates and downloads"]
    end
```

TSF, the candidate window, Settings, the launcher, packages and updates are written in Rust; C++ stays a thin adapter where Fcitx objects are touched directly. Settings, package management, updates and downloads sit outside the typing path and never receive live keys, preedit text, candidate state or commit history.

## 📝 Configuration

User configuration is one commented TOML file; fields you leave out come from the active theme. Settings writes this same file, so you rarely need to edit it by hand.

<details>
<summary><b><code>config.toml</code> example</b></summary>

All options are in [`resources/config.toml`](resources/config.toml).

```toml
[appearance]
mode = "system"            # system | light | dark, applied live

[candidate]
layout_type = "scroll"     # automatic | stacked | flow | scroll | vertical_text
scroll_direction = "horizontal"
page_size = 5              # 1–9
opacity = 1.0              # 0.20–1.00
preedit_mode = "inline"    # inline (in the app) | panel (top of the candidate window)

[candidate.label]
style = "dot"              # plain | dot | paren | bracket | circled

[fonts.candidate]
families = ["Microsoft YaHei", "system"]
size_dip = 18.0
```

</details>

## 🔧 Build from source

<details>
<summary><b>Requirements and commands</b></summary>

Requirements:

- Windows with Visual Studio 2022 C++ x86/x64 tools and ATL (`Microsoft.VisualStudio.Component.VC.ATL`)
- CMake 3.29 or newer
- PowerShell 7

The repository bootstrap manages the pinned Rust and supporting toolchains; you do not need to install them by hand.

Local builds use [huacnlee/cargo](https://huacnlee.github.io/cargo/), a drop-in Cargo fork pinned in `tools/prepare-rust.ps1`. Every git worktree of the repository shares one build directory under the pinned `CARGO_HOME` that trims itself, so a new worktree reuses what the others built; Rust artifacts land in `./target`. A new linked worktree links `out/toolchains` to the main checkout's. Set `FCITX_SHARED_CARGO=0` to go back to the stock Cargo; CI always uses the stock Cargo.

```powershell
./tools/build.ps1 bootstrap
./tools/build.ps1 dev  -Architecture x64
./tools/build.ps1 test -Architecture x64
```

For a quicker Release-configuration loop, add `-FastRelease`: the Rust binaries skip LTO, so a cold build takes about half as long and a rebuild after a one-file change drops from about 100 s to under 20 s (binaries grow 1-10 %). Core CI uses it too; `package` and `release` (and the preview-package workflow) refuse it and always build with fat LTO.

```powershell
./tools/build.ps1 dev -Architecture x64 -Configuration Release -FastRelease
```

Produce local release-shaped packages (x64, x86, ARM64):

```powershell
./tools/build.ps1 package -Architecture all -Configuration Release
```

This produces local package artifacts; it is not equivalent to the protected signing and publication release gate.

</details>

## 🧪 Status

Releases are published as pre-releases while the remaining release evidence is collected.

<details>
<summary><b>What automated tests alone do not establish</b></summary>

- real-host typing, accessibility, or UAC/install lifecycle;
- protected production signing;
- the online package/plugin lifecycle;
- the declared Windows compatibility matrix.

The declared Windows compatibility matrix is not yet release-qualified across the required real-host environments. See [`docs/host-compatibility-matrix-2026-08-20.md`](docs/host-compatibility-matrix-2026-08-20.md) for the evidence record.

</details>

<details>
<summary><b>Repository layout and documentation</b></summary>

| Path | Contents |
| :-- | :-- |
| [`rust/`](rust) | Windows product logic and shipping Rust components |
| [`native-engine/`](native-engine), [`src/`](src) | Fcitx-facing and native adapter boundaries |
| [`resources/`](resources) | Branding icons, themes and default configuration |
| [`tools/`](tools) | Bootstrap, build, test, package and release tooling |
| [`docs/`](docs) | Contracts, verification matrices and engineering evidence |

- [`docs/current.md`](docs/current.md): current implementation and evidence truth
- [`docs/product-contract.md`](docs/product-contract.md): product and architecture contract
- [`docs/tasks/current.md`](docs/tasks/current.md): current bounded task
- [`SECURITY.md`](SECURITY.md): security model and reporting
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md): dependency notices
- [`AGENTS.md`](AGENTS.md): contributor instructions

</details>

## 🔏 Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

Only binaries built by this repository's GitHub Actions release workflow from its public source are signed: the installer, the portable ZIP, the executables and DLLs inside them, and the plugin packages built from [our fork of the Fcitx5 addons](https://github.com/0x696c757a696f/fcitx5-plugins).

| Role | Members |
| --- | --- |
| Committers and reviewers | [@0x696c757a696f](https://github.com/0x696c757a696f) |
| Approvers | [@0x696c757a696f](https://github.com/0x696c757a696f) |

Every release signing request is approved manually by an approver.

### Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. When you check for updates or install, update or refresh plugins, it downloads the release metadata and packages from GitHub Releases; GitHub's [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) applies to those requests. Nothing you type is ever sent anywhere.

## 💖 Sponsor

If this project is useful to you, donations help cover build machines, test devices and development time.

**Ethereum and EVM chains** (ETH or the chain's native coin, USDC, USDT): `0x619FeeF5986b9ed8E75D7CFD67AdB575355b9F80`

<details>
<summary><b>All networks and addresses</b></summary>

| Network | Assets | Address |
| --- | --- | --- |
| **Ethereum and EVM chains**<br><sub>Ethereum, Arbitrum One, Base, Optimism, Polygon, BNB Smart Chain</sub> | ETH or the chain's native coin, USDC, USDT | `0x619FeeF5986b9ed8E75D7CFD67AdB575355b9F80` |
| **Bitcoin · Taproot** | BTC | `bc1p7jf7pzep76cld4pd6xmtfjckpn6qamdqc2rhjus64re2cvuc72sqdwszqc` |
| **Bitcoin · Native SegWit** | BTC | `bc1q4rp3ag5lmnyy8eqwjm9s4xx62uulfr6n43ycvc` |
| **Bitcoin · Nested SegWit** | BTC | `3Lu1yzQYfNZLpvh2dt6T6NuRbtwQkJHmT6` |
| **Bitcoin · Legacy** | BTC | `123mpbi91xQitVkh9oosY4VczFqJB9kjDQ` |
| **TRON (TRC-20)** | USDT | `TBHXcP2ReM5sqpRDTyrL1UWtcSmYeyrmnB` |
| **Solana (SPL)** | USDT | `4s6uaauKCgwSNVzb5Lq1kxUe9dpm8V64D6FPw7hTwrQ6` |

</details>

> [!CAUTION]
> The EVM address is the same on every chain listed in its row; each other address only works on its own network. Pick the same network in your wallet or exchange before sending: assets sent on any other network may be lost. Any of the four Bitcoin addresses can receive BTC; use whichever format your wallet supports. Check that the address matches character for character before confirming.

## 📄 License

The root project is released under **GNU GPL version 3 or any later version**; see [`LICENSE`](LICENSE). Some reusable Rust crates declare `LGPL-2.1-or-later`, and third-party components retain their own terms. The applicable license for each component is defined by its license files and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

<div align="center">
<sub>The Fcitx5 input method framework is maintained by the <a href="https://github.com/fcitx/fcitx5">fcitx community</a>; this project is its Windows frontend and distribution layer.</sub>
</div>
