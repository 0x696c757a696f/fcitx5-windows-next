#include "rime_build_cache.h"

#include <fcitx-utils/standardpaths.h>

#include <filesystem>
#include <string>
#include <string_view>
#include <system_error>

namespace fcitx::windows::engine {

void removeOutdatedRimeDictionaries() {
    const auto& paths = StandardPaths::global();
    const auto defaultYaml = paths.locate(StandardPathsType::Data, "rime-data/default.yaml");
    if (defaultYaml.empty())
        return;
    const auto shared = defaultYaml.parent_path();
    const auto user = paths.userDirectory(StandardPathsType::PkgData) / "rime";
    std::error_code error;
    std::filesystem::directory_iterator entry(shared / "build", error);
    for (; !error && entry != std::filesystem::directory_iterator(); entry.increment(error)) {
        constexpr std::wstring_view kTable = L".table.bin";
        const std::wstring name = entry->path().filename().wstring();
        if (!name.ends_with(kTable))
            continue;
        const std::wstring dictionary = name.substr(0, name.size() - kTable.size());
        const std::wstring source = dictionary + L".dict.yaml";
        // With a source at hand Rime compares it with the compiled file itself.
        std::error_code ignored;
        if (std::filesystem::exists(shared / source, ignored) ||
            std::filesystem::exists(user / source, ignored))
            continue;
        std::filesystem::remove(user / "build" / name, ignored);
        std::filesystem::remove(user / "build" / (dictionary + L".reverse.bin"), ignored);
    }
}

} // namespace fcitx::windows::engine
