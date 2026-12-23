#pragma once

#include <string>
#include <string_view>

namespace fcitx::windows::engine {

// The icon an input method brings for the taskbar indicator, as the absolute
// UTF-8 path of an .ico file, or empty when it has none.
//
// Rime schemas name theirs the way Weasel reads them: `schema/icon` and, for
// the Latin mode, `schema/ascii_icon`, relative to the user or the shared
// data directory. `schemaName` is the schema's display name. Any other input
// method may ship `status-icons/<input method id>.ico` in its Fcitx data.
//
// Only regular .ico files of at most 1 MiB inside those directories are
// returned. Rime's schema files are read on a worker thread, so the first
// answers for Rime are empty until that reading ends; a status query never
// waits for it.
std::string statusIconPath(std::string_view inputMethodId, std::string_view schemaName, bool latin);

} // namespace fcitx::windows::engine
