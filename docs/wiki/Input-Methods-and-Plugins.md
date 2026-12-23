# Input Methods and Plugins

Input behavior comes from Fcitx5 and its addons. This project does not rewrite them.

## Installed out of the box

| Input method | Notes |
| :-- | :-- |
| Pinyin | Fcitx5's own Pinyin (libime); the default |
| Shuangpin | The same engine; choose the Shuangpin scheme in the Pinyin options on the **Advanced** page |
| Rime | Ships with the Frost scheme and dictionaries compiled ahead of time. See [Rime](Rime.md) |
| Lua extensions | The loader for Lua script addons |

## Plugins

Choose **Install** under **Settings → Add-ons & Extensions**. The package is downloaded from this project's GitHub release, checked against both its Ed25519 and ML-DSA-65 signatures and then switched on; a failure rolls back by itself. Afterwards choose **Add** on the **Input Methods** page.

| Group | Plugins |
| :-- | :-- |
| Chinese tables (Simplified) | Wubi, Wubi Pinyin, Cangjie, Erbi, Bingchan, Wanfeng, Ziranma, Dianbaoma |
| Chinese tables (more) | Wubi 86, Wubi 98, Zhengma, Cangjie, Quick, Array 30, Boshiamy, Stroke, Cantonese, Wu |
| Chinese (other) | Chewing, Zhuyin, Jyutping |
| Japanese | Mozc, Anthy, SKK, CSKK, KKC |
| Korean | Hangul |
| Vietnamese | Unikey, Bamboo, VIQR |
| Other languages | Thai, Sinhala (Sayura), Arabic, Amharic, Malayalam, Tamil, Russian and Ukrainian transliteration |
| Tools | Hallelujah (English with suggestions), Emoji, LaTeX, IPA (X-SAMPA), Compose, CNS 11643 |
| Multilingual | m17n, Keyman |

Each release page lists every plugin package with its size.

## Manage plugins

- **Update**: when a plugin has a new version, an update button appears on the same page.
- **Disable / Enable**: a disabled plugin is no longer loaded; its files stay.
- **Remove**: deletes the plugin's files.

## Options of each input method

Each entry on the **Input Methods** page has **Options**, and the **Advanced** page holds the global Fcitx options and those of each addon. Fcitx provides these options; they are the ones the Fcitx5 configuration tool shows on Linux.

## The plugin list does not load

- The plugin page needs to reach GitHub. Without a connection it reports that it cannot refresh; installed plugins keep working.
- Do not open Settings with "Run as administrator": the downloader refuses to run elevated.
