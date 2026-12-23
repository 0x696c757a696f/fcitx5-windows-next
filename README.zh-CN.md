<div align="center">

<img src="docs/assets/banner.svg" alt="Fcitx5 for Windows Next" width="100%">

<h3>让 Fcitx5 真正融入 Windows</h3>

<p>一个系统级 TSF 入口，背后是完整的 Fcitx5 Core 与插件生态，<br>外加用 Rust 打造的原生候选窗、设置与软件包管理。</p>

[![Release](https://img.shields.io/github/v/release/0x696c757a696f/fcitx5-windows-next?include_prereleases&sort=semver&style=for-the-badge&logo=github&label=release&color=05A050)](https://github.com/0x696c757a696f/fcitx5-windows-next/releases)
[![Core CI](https://img.shields.io/github/actions/workflow/status/0x696c757a696f/fcitx5-windows-next/core.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=Core%20CI)](https://github.com/0x696c757a696f/fcitx5-windows-next/actions/workflows/core.yml)
[![Developer Preview](https://img.shields.io/badge/status-开发者预览-F97316?style=for-the-badge)](#-当前状态)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-3B82F6?style=for-the-badge)](LICENSE)
<br>
[![Windows](https://img.shields.io/badge/Windows-TSF-0078D4?style=flat-square&logo=windows11&logoColor=white)](#-架构)
[![Rust](https://img.shields.io/badge/Rust-1.100-B7410E?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Arch](https://img.shields.io/badge/arch-x64%20%7C%20x86%20%7C%20ARM64-6E56CF?style=flat-square)](#-从源码构建)
[![Fcitx5](https://img.shields.io/badge/engine-Fcitx5%20Core-2EA043?style=flat-square)](https://github.com/fcitx/fcitx5)
[![Downloads](https://img.shields.io/github/downloads/0x696c757a696f/fcitx5-windows-next/total?style=flat-square&logo=github&label=downloads&color=0F766E)](https://github.com/0x696c757a696f/fcitx5-windows-next/releases)

[English](README.md) · **简体中文**

<a href="https://github.com/0x696c757a696f/fcitx5-windows-next/releases"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD-%E5%AE%89%E8%A3%85%E5%8C%85%20%7C%20%E4%BE%BF%E6%90%BA%E7%89%88-05A050?style=for-the-badge&logo=windows11&logoColor=white" alt="下载" height="40"></a>

[快速开始](#-三步用上) · [候选窗](#-候选窗) · [主题](#-主题) · [输入法](#-输入法与插件) · [实测数据](#-实测数据) · [下载](#-下载) · [常见问题](#-常见问题) · [文档](#-文档) · [构建](#-从源码构建) · [代码签名](#-代码签名政策) · [捐助](#-捐助)

</div>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/showcase-dark.png">
  <img src="docs/assets/showcase-light.png" alt="Fcitx5 设置的外观页和候选窗" width="92%">
</picture>
<br><sub>真实窗口截图：设置的外观页与候选窗，背景和阴影为后期合成。</sub>
</p>

> [!WARNING]
> **开发者预览版：** 用于开发和评估，尚未通过全部发行门槛。详见[当前状态](#-当前状态)。

## 🚀 三步用上

1. 到 [**Releases**](https://github.com/0x696c757a696f/fcitx5-windows-next/releases) 下载 `fcitx5-windows-<版本>-setup.exe` 并运行。不想安装就下载便携版，解压后运行 `Start Fcitx5.exe`。
2. 按 <kbd>Win</kbd> + <kbd>空格</kbd> 切换到 **Fcitx5**，直接打字。默认是拼音，中州韵（白霜方案）也已经装好。
3. 从开始菜单打开 **Fcitx5 设置**，添加输入法、安装插件、换主题。所有改动立即生效，没有“应用”按钮。

| 按键 | 作用 |
| :-- | :-- |
| <kbd>Shift</kbd> | 中英文切换，已输入的编码直接上屏 |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> | 切换到下一个输入法 |
| <kbd>1</kbd> – <kbd>9</kbd>、<kbd>空格</kbd> | 选词，空格选第一个 |
| <kbd>PageUp</kbd> / <kbd>PageDown</kbd>、方向键 | 翻页或在卷轴里移动 |
| <kbd>F4</kbd> 或 <kbd>Ctrl</kbd> + <kbd>`</kbd> | 中州韵的方案菜单 |

两个切换键都可以在 **设置 → 输入法** 里改。更详细的上手说明见 [Wiki：快速上手](docs/wiki/快速上手.md)。

## ✨ 为什么选它

<table>
<tr>
<td width="33%" valign="top">

### 🐧 真正的 Fcitx5
输入法行为直接来自 **Fcitx5 Core** 和它的 addon 生态：Rime、拼音、Mozc……不是重写，也不是模仿。

</td>
<td width="33%" valign="top">

### 🪟 一个 TSF 入口
Windows 只看到**一个**输入法，而不是每个 addon 一个。在哪个方案之间切换，交给 Fcitx。

</td>
<td width="33%" valign="top">

### ⚡ 快，而且安静
按键到出字约 1 毫秒；闲着的时候几乎不唤醒 CPU。数字见下面的[实测数据](#-实测数据)。

</td>
</tr>
<tr>
<td valign="top">

### 🎨 原生候选窗
DirectWrite 渲染，按显示器 DPI 缩放，跟随系统浅色/深色。自带 12 套主题，也可以自己写。

</td>
<td valign="top">

### 🔒 按键不出本机
网络、下载与更新都在输入路径之外，拿不到你的按键和上屏历史。出错时按键原样放行，不会卡住输入。

</td>
<td valign="top">

### 📦 可回滚的插件与更新
插件和新版本先校验签名再启用，失败自动回滚。更新时输入法不用关闭。

</td>
</tr>
</table>

## 🎯 候选窗

以下都是候选窗的真实截图，浅色、深色会跟随你的 GitHub 主题切换。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-layouts-dark.png">
  <img src="docs/assets/candidate-layouts-light.png" alt="候选窗的 scroll、stacked 与 vertical_text 布局" width="100%">
</picture>

**卷轴模式展开。** 候选很多时，卷轴布局会展开成网格，用方向键、PageUp / PageDown、Home / End 连续翻动。

<table>
<tr>
<td width="50%" align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-scroll-rows-dark.png">
  <img src="docs/assets/candidate-scroll-rows-light.png" alt="横向：一页一行" width="100%">
</picture>
<br><sub>横向：一页一行</sub>

</td>
<td width="50%" align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/candidate-scroll-expanded-dark.png">
  <img src="docs/assets/candidate-scroll-expanded-light.png" alt="纵向：一页一列" width="100%">
</picture>
<br><sub>纵向：一页一列</sub>

</td>
</tr>
</table>

<sub>图片由 [README Screenshots](.github/workflows/readme-screenshots.yml) 工作流从构建出的 `fcitx5-ui.exe --demo` 截取。</sub>

<details>
<summary><b>全部布局与序号样式</b></summary>

| 布局 | `layout_type` | 说明 |
| :-- | :-- | :-- |
| 自动 | `automatic` | 默认横排分页，屏幕放不下时自动退回竖排 |
| 堆叠 | `stacked` | 经典竖排列表，分页 |
| 流式 | `flow` | 横排，超出宽度自动换行 |
| 卷轴 | `scroll` | 横向或纵向连续滚动，方向键 / PageUp / PageDown / Home / End 按布局方向翻动 |
| 竖排文字 | `vertical_text` | 竖写候选，列从右到左或从左到右 |

序号样式可选 `plain`、`dot`、`paren`、`bracket`、`circled`，只改外观，不改选词按键。

</details>

## 🖥️ 任务栏指示与切换提示

- **任务栏指示器**按 Windows 输入法的习惯显示：中文输入时是“中”，英文时是“英”，其他文字的输入法显示自己的标签。左键切换中英文，右键打开菜单（中州韵的切换方案、重新部署、同步都在这里），悬停能看到当前输入法和方案的名字。
- **方案和输入法自带的图标。** 中州韵方案在 `schema` 里写了 `icon` / `ascii_icon`（与小狼毫相同的写法）时，指示器和提示显示这个 `.ico`；其他插件直接使用它们自带的 Fcitx 图标，也可以随包带上 `status-icons/<输入法 id>.ico`。没有图标时沿用字形。
- **切换提示。** 切换中英文或方案后，光标旁会显示约一秒当前状态，不抢焦点；不需要时在 **设置 → 通用 → 切换提示** 关掉。
- **高分屏。** 候选窗、设置窗口、指示器和提示都按所在显示器的缩放绘制，多屏不同缩放时各自清晰。

## 🎨 主题

自带 12 套主题，每套都有浅色和深色两个版本，在 **设置 → 外观** 里点一下就换。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/themes-zh-dark.png">
  <img src="docs/assets/themes-zh-light.png" alt="12 套内置主题：默认、墨韵、蔚蓝、樱花、北境、琥珀、石墨、青瓷、朱砂、靛蓝、薰衣草、晚霞" width="100%">
</picture>

<sub>上图按各主题的 `theme.toml` 绘制的示意图，不是窗口截图。</sub>

主题是一个 TOML 文件，只管颜色和形状（圆角、边框、间距、阴影、序号样式）。从 [`docs/theme-template.toml`](docs/theme-template.toml) 复制一份改颜色就行，写法和对比度要求见 [Wiki：主题](docs/wiki/主题.md)。

## ⌨️ 输入法与插件

| | 内容 |
| :-- | :-- |
| **装好就有** | 拼音、双拼、中州韵（白霜方案，词库已预先编译，首次启动不用等）、Lua 扩展 |
| **中州韵方案** | 在 **设置 → 中州韵 → 获取方案** 里一键下载雾凇、万象等方案和语法模型，也可以从本机导入 |
| **中文码表** | 五笔、五笔拼音、仓颉、二笔、冰蟾全息、晚风、自然码、电报码 |
| **其他语言** | Mozc、Anthy、SKK（日语），Hangul（韩语），新酷音、注音，Unikey、Bamboo（越南语），泰语、僧伽罗语、m17n、Keyman 等 |

后两行是插件，在 **设置 → 插件与扩展** 里安装，不用手动下载文件。完整清单见 [Wiki：输入法与插件](docs/wiki/输入法与插件.md)。

## 📊 实测数据

这些数字由 CI 在每次构建时测量，超出预算构建就失败。测量环境是 GitHub 的 Windows x64 运行器，你的电脑上会有出入。

| 项目 | 实测 | 预算 |
| :-- | :-- | :-- |
| 按键延迟（拼音，中位数） | 约 1 毫秒 | — |
| 按键延迟（拼音，第 99 百分位） | 5.4 – 5.8 毫秒 | 16 毫秒 |
| 空闲 30 秒的 CPU 时间 | 0 毫秒 | — |
| 空闲时引擎的上下文切换 | 0.4 次/秒 | 2 次/秒 |
| 引擎空闲线程数 | 11 | 16 |
| 常驻进程私有内存合计（仅拼音） | 54.6 MiB | 80 MiB |
| 中州韵首次启动（白霜） | 0.33 秒 | 2 秒 |

测量方法和历史数字见 [`docs/requirements.md`](docs/requirements.md)。

## 📥 下载

在 [**Releases**](https://github.com/0x696c757a696f/fcitx5-windows-next/releases) 页面下载。支持 Windows 10 / 11 x64 和 ARM64 版 Windows 11，用同一个安装包，32 位应用里也能用。

| 文件 | 是什么 | 适合 |
| :-- | :-- | :-- |
| `fcitx5-windows-<版本>-setup.exe` | **安装包**（推荐）。安装到 `Program Files\Fcitx5` 并注册输入法。 | 正常安装使用 |
| `fcitx5-windows-<版本>-online-installer.exe` | **在线安装包**。装的东西一样，但不带词库和语言模型：已装的词库和新版一致就沿用，变了才下载数据包。 | 升级已安装的版本，少下载 |
| `fcitx5-windows-<版本>-portable.zip` | **便携版**。解压到任意文件夹，运行 `Start Fcitx5.exe`；配置保存在该文件夹里。第一次会请求一次管理员批准来注册输入法。 | 不想安装、先试用 |
| `*.fcpkg` | **插件**，例如 Mozc、新酷音、五笔。 | 不用手动下载，在 **Fcitx5 设置 → 插件与扩展** 里安装即可 |

每个 Release 页面都会逐一说明所有文件（包括插件目录、签名、SBOM 和构建来源证明）是什么、给谁用，以及如何校验。安装、升级和卸载的细节见 [Wiki：安装与卸载](docs/wiki/安装与卸载.md)。

<details>
<summary><b><code>main</code> 分支的预览构建</b></summary>

每次推送到 `main` 都会运行 [Preview Package](https://github.com/0x696c757a696f/fcitx5-windows-next/actions/workflows/preview-package.yml) 工作流，可以在对应运行的 Artifacts 中下载开发者预览包。这些包没有签名，仅供测试。

</details>

## ❓ 常见问题

<details>
<summary><b>游戏里按键冲突，或者反作弊不让加载</b></summary>

在 **设置 → 通用 → 不使用输入法的程序** 里写上游戏的程序名（每行一个，例如 `game.exe`），之后启动的这个程序里按键会原样送给游戏。背景和各种反作弊的情况见 [`docs/anti-cheat-compatibility.md`](docs/anti-cheat-compatibility.md)。

</details>

<details>
<summary><b>全屏游戏里看不到候选窗</b></summary>

候选窗是另一个进程画的，独占全屏时画不上去。把游戏改成无边框窗口模式即可。

</details>

<details>
<summary><b>安装时 Windows 提示“未知发布者”</b></summary>

目前的预发布版还没有 Authenticode 签名，所以 SmartScreen 会提示。每个文件都有 Ed25519 和 ML-DSA-65 双签名，校验方法写在 Release 页面里。

</details>

<details>
<summary><b>会自动更新吗</b></summary>

安装版每天检查一次新版本，在后台下载并核对签名，下次登录时安装，可以在 **设置 → 通用 → 更新** 里关掉。便携版和预览构建不会自动更新。

</details>

更多问题见 [Wiki：常见问题](docs/wiki/常见问题.md)。

## 📚 文档

| 想做什么 | 看哪里 |
| :-- | :-- |
| 安装、升级、卸载 | [安装与卸载](docs/wiki/安装与卸载.md) |
| 第一次用 | [快速上手](docs/wiki/快速上手.md) |
| 加输入法、装插件 | [输入法与插件](docs/wiki/输入法与插件.md) |
| 用中州韵、换方案、同步词库 | [中州韵](docs/wiki/中州韵.md) |
| 换主题、自己写主题 | [主题](docs/wiki/主题.md) |
| 手动改配置、用命令行 | [配置](docs/wiki/配置.md) |
| 遇到问题 | [常见问题](docs/wiki/常见问题.md) |
| 了解隐私和安全设计 | [隐私与安全](docs/wiki/隐私与安全.md) |
| 了解内部结构、参与开发 | [架构](docs/wiki/架构.md)、[从源码构建](docs/wiki/从源码构建.md) |

这些页面也会同步到本仓库的 [Wiki](https://github.com/0x696c757a696f/fcitx5-windows-next/wiki)。

## 🧭 架构

```mermaid
flowchart TB
    apps["🖥️ Windows 应用"]
    tsf["<b>fcitx5-tsf.dll</b><br/>TSF / composition 边界"]
    launcher["<b>fcitx5-launcher.exe</b><br/>进程监管"]
    ui["<b>fcitx5-ui.exe</b><br/>候选窗"]
    engine["<b>fcitx5-engine.exe</b><br/>Fcitx5 Core + addons"]
    apps --> tsf --> launcher
    launcher --> ui
    launcher --> engine

    subgraph offpath["输入热路径之外"]
        direction LR
        settings["⚙️ 设置"]
        pkg["📦 软件包 / 插件"]
        update["🔄 更新与下载"]
    end
```

TSF、候选窗、设置、启动器、软件包与更新逻辑由 Rust 实现；C++ 只保留与 Fcitx 对象直接对接的薄适配层。设置、软件包管理、更新与下载都位于输入路径之外，不接收会话中的实时按键、预编辑文本、候选状态或上屏历史。

## 📝 配置

用户配置是一个带注释的 TOML 文件，未写出的字段继承当前主题。设置程序写的就是这个文件，一般不需要手动编辑。

<details>
<summary><b><code>config.toml</code> 示例</b></summary>

全部选项见 [`resources/config.toml`](resources/config.toml)。

```toml
[appearance]
mode = "system"            # system | light | dark，实时生效

[candidate]
layout_type = "scroll"     # automatic | stacked | flow | scroll | vertical_text
scroll_direction = "horizontal"
page_size = 5              # 1–9
opacity = 1.0              # 0.20–1.00
preedit_mode = "inline"    # inline（应用内）| panel（候选窗顶部）

[candidate.label]
style = "dot"              # plain | dot | paren | bracket | circled

[fonts.candidate]
families = ["Microsoft YaHei", "system"]
size_dip = 18.0
```

</details>

## 🔧 从源码构建

<details>
<summary><b>环境要求与命令</b></summary>

需要：

- Windows，安装 Visual Studio 2022 C++ x86/x64 工具与 ATL（`Microsoft.VisualStudio.Component.VC.ATL`）
- CMake 3.29 或更新版本
- PowerShell 7

仓库的 bootstrap 会管理固定版本的 Rust 和配套工具链，不需要手动安装。

本地构建使用 [huacnlee/cargo](https://huacnlee.github.io/cargo/)，这是一个可直接替换官方 Cargo 的分支，版本固定在 `tools/prepare-rust.ps1`。仓库的所有 git worktree 共用固定 `CARGO_HOME` 下的同一个构建目录，它会自动清理，新 worktree 直接复用其他 worktree 已编译的结果；Rust 产物在 `./target`。新建的 linked worktree 会把 `out/toolchains` 链接到主检出的同名目录。设置 `FCITX_SHARED_CARGO=0` 可改回官方 Cargo；CI 始终使用官方 Cargo。

```powershell
./tools/build.ps1 bootstrap
./tools/build.ps1 dev  -Architecture x64
./tools/build.ps1 test -Architecture x64
```

生成本地发行形态的软件包（x64、x86、ARM64）：

```powershell
./tools/build.ps1 package -Architecture all -Configuration Release
```

这只会生成本地软件包，不等同于受保护的签名与发布流程。

</details>

## 🧪 当前状态

在剩余的发行证据收集完成前，版本都以预发布版（pre-release）形式发布。

<details>
<summary><b>仅凭自动化测试无法证明的内容</b></summary>

- 真实主机输入、无障碍和 UAC/安装生命周期；
- 受保护的生产签名；
- 在线软件包 / 插件生命周期；
- 声明的 Windows 兼容性矩阵。

声明的 Windows 兼容性矩阵尚未在所需的真实主机环境中完成发行级验证，证据记录见 [`docs/host-compatibility-matrix-2026-08-20.md`](docs/host-compatibility-matrix-2026-08-20.md)。

</details>

<details>
<summary><b>仓库结构与文档</b></summary>

| 目录 | 内容 |
| :-- | :-- |
| [`rust/`](rust) | Windows 产品逻辑和随产品发布的 Rust 组件 |
| [`native-engine/`](native-engine)、[`src/`](src) | 面向 Fcitx 的原生适配边界 |
| [`resources/`](resources) | 品牌图标、主题与默认配置 |
| [`tools/`](tools) | bootstrap、构建、测试、打包与发布工具 |
| [`docs/`](docs) | 契约、验证矩阵和工程证据 |

- [`docs/current.md`](docs/current.md)：当前实现与证据事实
- [`docs/product-contract.md`](docs/product-contract.md)：产品与架构契约
- [`docs/tasks/current.md`](docs/tasks/current.md)：当前有界任务
- [`SECURITY.md`](SECURITY.md)：安全模型与漏洞报告
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)：依赖声明
- [`AGENTS.md`](AGENTS.md)：贡献者说明

</details>

## 🔏 代码签名政策

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).（代码签名由 SignPath.io 免费提供，证书由 SignPath Foundation 签发。）

只有本仓库 GitHub Actions 发布流程从公开源码构建的文件会被签名：安装包、便携 ZIP、其中的可执行文件和 DLL，以及从[我们 fork 的 Fcitx5 插件仓库](https://github.com/0x696c757a696f/fcitx5-plugins)构建的插件包。

| 角色 | 成员 |
| --- | --- |
| 提交者与审查者 | [@0x696c757a696f](https://github.com/0x696c757a696f) |
| 签名批准者 | [@0x696c757a696f](https://github.com/0x696c757a696f) |

每次发布的签名请求都由批准者手动批准。

### 隐私

除非用户或安装、使用本程序的人明确要求，本程序不会向其他联网系统传输任何信息。检查更新，或安装、更新、刷新插件时，程序会从 GitHub Releases 下载发布信息和安装包，这些请求适用 GitHub 的[隐私声明](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)。你输入的任何内容都不会被发送出去。

## 💖 捐助

如果这个项目对你有帮助，欢迎捐助，用于支付构建机器、测试设备和开发时间。

**以太坊及 EVM 链**（ETH 或该链原生币、USDC、USDT）：`0x619FeeF5986b9ed8E75D7CFD67AdB575355b9F80`

<details>
<summary><b>全部网络与地址</b></summary>

| 网络 | 币种 | 地址 |
| --- | --- | --- |
| **以太坊及 EVM 链**<br><sub>Ethereum、Arbitrum One、Base、Optimism、Polygon、BNB Smart Chain</sub> | ETH 或该链原生币、USDC、USDT | `0x619FeeF5986b9ed8E75D7CFD67AdB575355b9F80` |
| **Bitcoin · Taproot** | BTC | `bc1p7jf7pzep76cld4pd6xmtfjckpn6qamdqc2rhjus64re2cvuc72sqdwszqc` |
| **Bitcoin · Native SegWit** | BTC | `bc1q4rp3ag5lmnyy8eqwjm9s4xx62uulfr6n43ycvc` |
| **Bitcoin · Nested SegWit** | BTC | `3Lu1yzQYfNZLpvh2dt6T6NuRbtwQkJHmT6` |
| **Bitcoin · Legacy** | BTC | `123mpbi91xQitVkh9oosY4VczFqJB9kjDQ` |
| **TRON (TRC-20)** | USDT | `TBHXcP2ReM5sqpRDTyrL1UWtcSmYeyrmnB` |
| **Solana (SPL)** | USDT | `4s6uaauKCgwSNVzb5Lq1kxUe9dpm8V64D6FPw7hTwrQ6` |

</details>

> [!CAUTION]
> EVM 地址在该行列出的所有链上通用；其余地址只适用于各自的网络。转账前请在钱包或交易所里选择相同的网络，选错网络的资产可能无法找回。四个比特币地址都可以接收 BTC，按你钱包支持的格式任选其一即可。确认前请逐字核对地址。

## 📄 许可证

根项目以 **GNU GPL 第 3 版或任何更新版本** 发布，见 [`LICENSE`](LICENSE)。部分可复用 Rust crate 声明为 `LGPL-2.1-or-later`，第三方组件保留各自条款。各组件适用的许可证以其许可证文件和 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) 为准。

<div align="center">
<sub>Fcitx5 输入法框架由 <a href="https://github.com/fcitx/fcitx5">fcitx 社区</a> 维护；本项目是它的 Windows 前端与发行层。</sub>
</div>
