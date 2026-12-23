# Configuration

You rarely need to edit configuration by hand: every change in **Fcitx5 Settings** is written and applied at once. This page is for editing the files directly or using the command line.

## Where the files are

| | Installed | Portable |
| :-- | :-- | :-- |
| Data folder | `%LOCALAPPDATA%\Fcitx5` | `data` inside the program folder |
| Main configuration | `<data folder>\config.toml` | same |
| User themes | `<data folder>\themes\<id>\theme.toml` | same |
| Apps without the input method | `<data folder>\tsf-excluded-apps.txt` | same |

## config.toml

Commented TOML. Fields you leave out come from the active theme or the defaults. Every option is described in [`resources/config.toml`](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/resources/config.toml).

```toml
[appearance]
mode = "system"            # system | light | dark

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

[hotkeys]
toggle_input_method = "Shift"
next_input_method = "Ctrl+Shift"
```

When you save, the engine is notified of the change and reads the file again; no restart is needed. To check a file before using it, see `--validate-config` below.

## Apps without the input method

`tsf-excluded-apps.txt` holds one executable name per line (a full path works too; only the file name counts, and case does not matter). Lines starting with `#` are comments. In a listed app the input method handles no keys. A change applies to programs started afterwards. The same list can be edited under **Settings → Input Methods → Apps without the input method**.

```text
# A game
game.exe
```

## Command line: fcitx5-control

`fcitx5-control.exe` is in the program's `bin` folder. It prints JSON, which suits scripts.

| Command | What it does |
| :-- | :-- |
| `--status` | Current state of the engine, launcher and input methods |
| `--restart-engine` | Restart the input engine |
| `--validate-config <file>` | Check a configuration file without applying it |
| `--apply-config <file>` | Check and apply a configuration file |
| `--reset-config` | Restore the default configuration |
| `--get-startup` / `--set-startup enabled\|disabled` | Start at sign-in |
| `--get-input-methods` / `--set-input-method <id>` | Show or switch the input method |
| `--themes-list` / `--themes-import <file>` / `--themes-check <file>` | Themes; see [Themes](Themes.md) |
| `--packages-list` / `--packages-install <id>` / `--packages-update <id>` / `--packages-remove <id>` | Plugins |
| `--packages-repair` | Repair the plugin installation state |
| `--app-update-status` / `--app-update-check` / `--app-update-install` | Program updates |
| `--app-update-set automatic\|prereleases on\|off` | Automatic updates and pre-releases |
| `--version` | Version |

For the portable build or a custom data location, put `--data-root <path>` first.
