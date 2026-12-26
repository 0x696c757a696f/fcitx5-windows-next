#pragma once

#include "fcitx_runtime.h"

#include <fcitx/inputcontext.h>
#include <fcitx/instance.h>

#include <string>
#include <string_view>
#include <vector>

namespace fcitx::windows::engine {

struct StatusAreaEntry {
    int id{};
    std::string text;
    bool checked{};
    bool separator{};
    // The entry starts work that goes on in the background.
    bool task{};
};

// The input method of `context`, or the default one without a context.
InputMethodStatus inputMethodStatusFor(Instance& instance, InputContext* context);

// Whether input method `id` types Latin letters in `context` now: a keyboard
// layout, or Rime while its ascii_mode is on.
bool typesLatinLetters(Instance& instance, InputContext& context, const std::string& id);

// The actions the input method shows in its status area, flattened for one
// popup menu: an action with a menu contributes its entries, between
// separators. Rime's schema menu has plain actions, so the entry naming the
// current schema, or the Latin mode while it is on, counts as checked.
std::vector<StatusAreaEntry> statusAreaEntries(InputContext& context, std::string_view subMode);

// The StatusAreaResponse payload for `context`.
std::string statusAreaPayload(Instance& instance, InputContext& context, bool modeHint,
                              bool safeMode);

} // namespace fcitx::windows::engine
