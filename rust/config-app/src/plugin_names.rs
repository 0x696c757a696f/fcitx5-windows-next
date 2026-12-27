#![forbid(unsafe_code)]

//! Chinese names and descriptions of the plugin packages. The signed package
//! index carries English metadata only; other languages show it as is.

/// (package id, zh-CN name, zh-CN description, zh-TW name, zh-TW description)
const NAMES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "fcitx5-rime",
        "中州韵（Rime）",
        "可定制的输入引擎，支持拼音、双拼、五笔、仓颉等各类方案",
        "中州韻（Rime）",
        "可自訂的輸入引擎，支援拼音、雙拼、五筆、倉頡等各類方案",
    ),
    (
        "fcitx5-lua",
        "Lua 扩展",
        "运行 Lua 写的输入法扩展",
        "Lua 擴充",
        "執行 Lua 寫的輸入法擴充",
    ),
    (
        "fcitx5-chinese-addons",
        "拼音与双拼",
        "内置的拼音、双拼输入法和标点、云拼音等中文功能",
        "拼音與雙拼",
        "內建的拼音、雙拼輸入法和標點、雲端拼音等中文功能",
    ),
    (
        "fcitx5-chttrans",
        "简繁转换",
        "在简体和繁体中文之间转换输出",
        "簡繁轉換",
        "在簡體和繁體中文之間轉換輸出",
    ),
    (
        "librime-lua",
        "Rime Lua 扩展",
        "让中州韵方案使用 Lua 脚本",
        "Rime Lua 擴充",
        "讓中州韻方案使用 Lua 指令碼",
    ),
    (
        "librime-js",
        "Rime JavaScript 扩展",
        "让中州韵方案使用 JavaScript 脚本",
        "Rime JavaScript 擴充",
        "讓中州韻方案使用 JavaScript 指令碼",
    ),
    (
        "fcitx5-unikey",
        "Unikey 越南语",
        "越南语输入法",
        "Unikey 越南語",
        "越南語輸入法",
    ),
    (
        "fcitx5-bamboo",
        "Bamboo 越南语",
        "越南语输入法",
        "Bamboo 越南語",
        "越南語輸入法",
    ),
    (
        "fcitx5-anthy",
        "Anthy 日语",
        "日语假名汉字输入法",
        "Anthy 日語",
        "日語假名漢字輸入法",
    ),
    (
        "fcitx5-mozc",
        "Mozc 日语",
        "Google 日语输入法的开源版本",
        "Mozc 日語",
        "Google 日語輸入法的開源版本",
    ),
    (
        "fcitx5-kkc",
        "KKC 日语",
        "基于 libkkc 的日语假名汉字输入法",
        "KKC 日語",
        "基於 libkkc 的日語假名漢字輸入法",
    ),
    (
        "fcitx5-skk",
        "SKK 日语",
        "SKK 风格的日语输入法",
        "SKK 日語",
        "SKK 風格的日語輸入法",
    ),
    (
        "fcitx5-cskk",
        "CSKK 日语",
        "基于 libcskk 的 SKK 日语输入法",
        "CSKK 日語",
        "基於 libcskk 的 SKK 日語輸入法",
    ),
    ("fcitx5-hangul", "韩语", "韩文输入法", "韓語", "韓文輸入法"),
    (
        "fcitx5-chewing",
        "酷音（注音）",
        "繁体中文注音输入法",
        "酷音（注音）",
        "繁體中文注音輸入法",
    ),
    (
        "fcitx5-zhuyin",
        "注音",
        "基于 libzhuyin 的繁体中文注音输入法",
        "注音",
        "基於 libzhuyin 的繁體中文注音輸入法",
    ),
    (
        "fcitx5-jyutping",
        "粤拼",
        "粤语拼音输入法",
        "粵拼",
        "粵語拼音輸入法",
    ),
    (
        "fcitx5-hallelujah",
        "Hallelujah 英文",
        "带单词联想的英文输入法",
        "Hallelujah 英文",
        "帶單字聯想的英文輸入法",
    ),
    (
        "fcitx5-keyman",
        "Keyman",
        "Keyman 键盘布局",
        "Keyman",
        "Keyman 鍵盤配置",
    ),
    (
        "fcitx5-m17n",
        "M17N 多语言",
        "来自 m17n 的多种语言输入法",
        "M17N 多語言",
        "來自 m17n 的多種語言輸入法",
    ),
    (
        "fcitx5-sayura",
        "僧伽罗语",
        "Sayura 僧伽罗语输入法",
        "僧伽羅語",
        "Sayura 僧伽羅語輸入法",
    ),
    (
        "fcitx5-thai",
        "泰语",
        "基于 libthai 的泰语输入法",
        "泰語",
        "基於 libthai 的泰語輸入法",
    ),
    (
        "fcitx5-chinese-addons-wbx",
        "五笔字型",
        "中文码表输入法",
        "五筆字型",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-wbpy",
        "五笔拼音",
        "五笔与拼音混输的码表",
        "五筆拼音",
        "五筆與拼音混輸的碼表",
    ),
    (
        "fcitx5-chinese-addons-cangjie",
        "仓颉（简体）",
        "中文码表输入法",
        "倉頡（簡體）",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-erbi",
        "二笔",
        "中文码表输入法",
        "二筆",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-qxm",
        "冰蟾全息",
        "中文码表输入法",
        "冰蟾全息",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-wanfeng",
        "晚风",
        "中文码表输入法",
        "晚風",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-zrm",
        "自然码",
        "中文码表输入法",
        "自然碼",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-chinese-addons-db",
        "电报码",
        "中文码表输入法",
        "電報碼",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-array",
        "行列 30",
        "中文码表输入法",
        "行列 30",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-boshiamy",
        "嘸蝦米",
        "中文码表输入法",
        "嘸蝦米",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-cangjie",
        "仓颉",
        "中文码表输入法",
        "倉頡",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-cantonese",
        "粤语",
        "中文码表输入法",
        "粵語",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-quick",
        "速成",
        "中文码表输入法",
        "速成",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-stroke",
        "笔画",
        "中文码表输入法",
        "筆畫",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-wu",
        "吴语",
        "中文码表输入法",
        "吳語",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-wubi86",
        "五笔 86",
        "中文码表输入法",
        "五筆 86",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-wubi98",
        "五笔 98",
        "中文码表输入法",
        "五筆 98",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-zhengma",
        "郑码",
        "中文码表输入法",
        "鄭碼",
        "中文碼表輸入法",
    ),
    (
        "fcitx5-table-amharic",
        "阿姆哈拉语",
        "码表输入法",
        "阿姆哈拉語",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-arabic",
        "阿拉伯语",
        "码表输入法",
        "阿拉伯語",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-cns11643",
        "CNS 11643 内码",
        "码表输入法",
        "CNS 11643 內碼",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-compose",
        "组合字符",
        "码表输入法",
        "組合字元",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-emoji",
        "表情符号",
        "用英文名输入表情符号",
        "表情符號",
        "用英文名輸入表情符號",
    ),
    (
        "fcitx5-table-ipa-x-sampa",
        "国际音标（X-SAMPA）",
        "码表输入法",
        "國際音標（X-SAMPA）",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-latex",
        "LaTeX 符号",
        "用 LaTeX 命令输入数学符号",
        "LaTeX 符號",
        "用 LaTeX 指令輸入數學符號",
    ),
    (
        "fcitx5-table-malayalam-phonetic",
        "马拉雅拉姆语音译",
        "码表输入法",
        "馬拉雅拉姆語音譯",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-rustrad",
        "俄语传统",
        "码表输入法",
        "俄語傳統",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-tamil-remington",
        "泰米尔语 Remington",
        "码表输入法",
        "坦米爾語 Remington",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-thai",
        "泰语码表",
        "码表输入法",
        "泰語碼表",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-translit",
        "俄语音译",
        "码表输入法",
        "俄語音譯",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-translit-ua",
        "乌克兰语音译",
        "码表输入法",
        "烏克蘭語音譯",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-viqr",
        "越南语 VIQR",
        "码表输入法",
        "越南語 VIQR",
        "碼表輸入法",
    ),
    (
        "fcitx5-table-yawerty",
        "Yawerty 俄语",
        "码表输入法",
        "Yawerty 俄語",
        "碼表輸入法",
    ),
];

fn entry(
    id: &str,
) -> Option<&'static (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    NAMES.iter().find(|entry| entry.0 == id)
}

/// The package's name in the Settings language `tag`, or `fallback`.
pub(crate) fn plugin_title(tag: &str, id: &str, fallback: &str) -> String {
    match (tag, entry(id)) {
        ("zh-CN", Some(entry)) => entry.1.to_owned(),
        ("zh-TW", Some(entry)) => entry.3.to_owned(),
        _ => fallback.to_owned(),
    }
}

/// The package's description in the Settings language `tag`, or `fallback`.
pub(crate) fn plugin_summary(tag: &str, id: &str, fallback: &str) -> String {
    match (tag, entry(id)) {
        ("zh-CN", Some(entry)) => entry.2.to_owned(),
        ("zh-TW", Some(entry)) => entry.4.to_owned(),
        _ => fallback.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_published_package_has_chinese_names() {
        for inventory in [
            include_str!("../../../tools/release-plugin-inventory.json"),
            include_str!("../../../tools/fork-plugin-inventory.json"),
        ] {
            let value: serde_json::Value = serde_json::from_str(inventory).unwrap();
            for package in value["packages"].as_array().unwrap() {
                let id = package["id"].as_str().unwrap();
                assert!(entry(id).is_some(), "{id} has no Chinese name");
            }
        }
        for id in [
            "fcitx5-chinese-addons",
            "fcitx5-chttrans",
            "librime-lua",
            "librime-js",
        ] {
            assert!(entry(id).is_some(), "bundled {id} has no Chinese name");
        }
        let mut ids: Vec<_> = NAMES.iter().map(|entry| entry.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), NAMES.len());
    }

    #[test]
    fn falls_back_to_the_index_metadata() {
        assert_eq!(
            plugin_title("zh-CN", "fcitx5-rime", "Rime"),
            "中州韵（Rime）"
        );
        assert_eq!(
            plugin_title("zh-TW", "fcitx5-rime", "Rime"),
            "中州韻（Rime）"
        );
        assert_eq!(plugin_title("ja-JP", "fcitx5-rime", "Rime"), "Rime");
        assert_eq!(plugin_summary("zh-CN", "other", "Other"), "Other");
    }
}
