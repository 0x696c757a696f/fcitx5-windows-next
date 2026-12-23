#include "engine_input_context.h"

#include <fcitx/candidatelist.h>
#include <fcitx/inputpanel.h>
#include <fcitx/text.h>

#include <algorithm>

namespace fcitx::windows::engine {

std::pair<std::string, std::uint32_t> readPreedit(EngineInputContext& context) {
    const auto& client = context.inputPanel().clientPreedit();
    const auto& server = context.inputPanel().preedit();
    const Text& selected = client.empty() ? server : client;
    std::string text = selected.toString();
    int cursor = selected.cursor();
    if (cursor < 0)
        cursor = static_cast<int>(text.size());
    cursor = std::clamp(cursor, 0, static_cast<int>(text.size()));
    return {std::move(text), static_cast<std::uint32_t>(cursor)};
}

bool warmupHasNoUserState(EngineInputContext& context) {
    if (!context.takeCommit().empty() || context.takeDeleteSurroundingText() ||
        context.takeForwardKey()) {
        return false;
    }
    if (const auto [preedit, caret] = readPreedit(context); !preedit.empty() || caret != 0) {
        return false;
    }
    const auto candidateList = context.inputPanel().candidateList();
    return !candidateList || candidateList->empty();
}

} // namespace fcitx::windows::engine
