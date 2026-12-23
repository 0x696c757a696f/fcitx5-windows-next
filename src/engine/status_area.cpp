#include "status_area.h"

#include "engine_core_ffi.h"
#include "status_icon.h"

#include <fcitx/action.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputmethodgroup.h>
#include <fcitx/inputmethodmanager.h>
#include <fcitx/menu.h>
#include <fcitx/statusarea.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <utility>

namespace fcitx::windows::engine {

namespace {

std::string shortLabelFromRust(std::string_view text) {
    std::uint8_t buffer[16]{};
    const auto written = fcitx5_engine_core_status_short_label(
        reinterpret_cast<const std::uint8_t*>(text.data()), text.size(), buffer, sizeof(buffer));
    if (written > sizeof(buffer))
        return {};
    return std::string(reinterpret_cast<const char*>(buffer), written);
}

// The status area payload is lines of tab-separated fields; see
// fcitx5_protocol_core::StatusArea. Texts must not break a line or a field.
std::string statusAreaField(std::string_view text) {
    std::string output(text);
    std::replace_if(
        output.begin(), output.end(),
        [](char character) { return character == '\t' || character == '\n' || character == '\r'; },
        ' ');
    return output;
}

bool typesLatinLetters(Instance& instance, InputContext& context, const std::string& id) {
    if (id.rfind("keyboard-", 0) == 0)
        return true;
    const auto* entry = instance.inputMethodManager().entry(id);
    auto* engine = instance.inputMethodEngine(&context);
    if (!entry || !engine)
        return false;
    // fcitx5-rime names this icon while ascii_mode is on.
    return engine->subModeIcon(*entry, context).rfind("fcitx_rime_latin", 0) == 0;
}

// The current Rime schema's display name. fcitx5-rime's sub-mode names the
// Latin mode while that is on, but the long text of its status action, the
// one that carries the schema menu, always names the schema.
std::string schemaNameFor(InputContext& context, std::string_view inputMethodId) {
    if (inputMethodId != "rime")
        return {};
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (action && !action->isSeparator() && action->menu())
            return action->longText(&context);
    }
    return {};
}

// The switches of the current Rime schema, each with its current choice.
// fcitx5-rime names their actions fcitx-rime-<schema>-<option>, and its toggles
// read "<now> → <next>".
std::string schemaStates(InputContext& context) {
    constexpr std::string_view kArrow = " → ";
    std::string lines;
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (!action || action->isSeparator())
            continue;
        const std::string_view name = action->name();
        if (name.rfind("fcitx-rime-", 0) != 0 || name == "fcitx-rime-im")
            continue;
        std::string text = action->shortText(&context);
        if (const auto arrow = text.find(kArrow); arrow != std::string::npos)
            text.resize(arrow);
        if (text.empty())
            continue;
        const auto option = name.substr(name.rfind('-') + 1);
        const bool common = option == "ascii_punct" || option == "full_shape" ||
                            option == "traditionalization" || option == "simplification" ||
                            option == "traditional" || option == "simplified" ||
                            option.starts_with("zh_") || option.starts_with("s2");
        lines += "state\t" + statusAreaField(text) + '\t' + (common ? "1" : "0") + '\n';
    }
    return lines;
}

// Deploying and syncing Rime go on in the background.
bool startsBackgroundTask(const Action& action) {
    return action.name() == "fcitx-rime-deploy" || action.name() == "fcitx-rime-sync";
}

// Whether Rime is deploying or syncing, or did so in vain the last time.
std::string schemaTask(InputContext& context, std::string_view subMode) {
    // fcitx5-rime shows an hourglass while Rime is busy.
    if (subMode == "\xe2\x8c\x9b")
        return "task\trunning\n";
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (!action || !action->menu())
            continue;
        for (Action* child : action->menu()->actions()) {
            if (child && child->name() == "fcitx-rime-deploy" &&
                child->longText(&context) == "failed") {
                return "task\tfailed\n";
            }
        }
    }
    return {};
}

} // namespace

InputMethodStatus inputMethodStatusFor(Instance& instance, InputContext* context) {
    InputMethodStatus output;
    auto& manager = instance.inputMethodManager();
    const std::string id =
        context ? instance.inputMethod(context) : manager.currentGroup().defaultInputMethod();
    if (id.empty())
        return output;
    output.id = id;
    const auto* entry = manager.entry(id);
    if (!entry) {
        output.name = id;
        output.shortLabel = shortLabelFromRust(output.name);
        return output;
    }
    output.name = entry->name();
    output.nativeName = entry->nativeName();
    std::string display;
    if (context) {
        if (auto* engine = instance.inputMethodEngine(context)) {
            display = engine->subModeLabel(*entry, *context);
        }
    }
    if (display.empty())
        display = entry->label().empty() ? output.nativeName : entry->label();
    if (display.empty())
        display = output.nativeName.empty() ? output.name : output.nativeName;
    output.shortLabel = shortLabelFromRust(display);
    return output;
}

std::vector<StatusAreaEntry> statusAreaEntries(InputContext& context, std::string_view subMode) {
    std::vector<StatusAreaEntry> entries;
    auto separator = [&entries] {
        if (!entries.empty() && !entries.back().separator)
            entries.push_back(StatusAreaEntry{0, {}, false, true});
    };
    for (const auto group : {StatusGroup::InputMethod, StatusGroup::AfterInputMethod}) {
        for (Action* action : context.statusArea().actions(group)) {
            if (!action)
                continue;
            if (action->isSeparator()) {
                separator();
                continue;
            }
            Menu* menu = action->menu();
            if (!menu || menu->actions().empty()) {
                entries.push_back(StatusAreaEntry{action->id(), action->shortText(&context),
                                                  action->isChecked(&context), false});
                continue;
            }
            const std::string parentShort = action->shortText(&context);
            const std::string parentLong = action->longText(&context);
            separator();
            for (Action* child : menu->actions()) {
                if (!child)
                    continue;
                if (child->isSeparator()) {
                    separator();
                    continue;
                }
                std::string text = child->shortText(&context);
                const bool current =
                    !text.empty() && (text == parentShort || text == parentLong || text == subMode);
                const bool checked = child->isChecked(&context) || current;
                entries.push_back(StatusAreaEntry{child->id(), std::move(text), checked, false,
                                                  startsBackgroundTask(*child)});
            }
            separator();
        }
    }
    while (!entries.empty() && entries.back().separator)
        entries.pop_back();
    return entries;
}

std::string statusAreaPayload(Instance& instance, InputContext& context, bool modeHint) {
    const InputMethodStatus status = inputMethodStatusFor(instance, &context);
    std::string subMode;
    if (const auto* entry = instance.inputMethodManager().entry(status.id)) {
        if (auto* engine = instance.inputMethodEngine(&context))
            subMode = engine->subMode(*entry, context);
    }
    std::string payload = "im\t" + statusAreaField(status.id) + '\t' +
                          statusAreaField(status.name) + '\t' + statusAreaField(status.nativeName) +
                          '\t' + statusAreaField(status.shortLabel) + '\n';
    const bool latin = typesLatinLetters(instance, context, status.id);
    payload += "mode\t" + statusAreaField(subMode) + '\t' + (latin ? "1" : "0") + '\n';
    // The icon is an extra: nothing about it may cost the indicator its
    // status.
    try {
        if (const auto icon = statusIconPath(status.id, schemaNameFor(context, status.id),
                                             instance.inputMethodIcon(&context), latin);
            !icon.empty()) {
            payload += "icon\t" + statusAreaField(icon) + '\n';
        }
    } catch (...) {
    }
    if (!modeHint)
        payload += "hint\t0\n";
    if (status.id == "rime")
        payload += schemaStates(context) + schemaTask(context, subMode);
    for (const auto& entry : statusAreaEntries(context, subMode)) {
        if (entry.id < 0)
            continue;
        const int flags = entry.separator ? 1 : (entry.checked ? 2 : 0) + (entry.task ? 4 : 0);
        payload += "item\t" + std::to_string(entry.separator ? 0 : entry.id) + '\t' +
                   std::to_string(flags) + '\t' + statusAreaField(entry.text) + '\n';
    }
    // The protocol caps the payload; a menu this long is cut, never sent broken.
    constexpr std::size_t kMaxPayload = 16 * 1024;
    if (payload.size() > kMaxPayload) {
        payload.resize(payload.rfind('\n', kMaxPayload - 1) + 1);
    }
    return payload;
}

} // namespace fcitx::windows::engine
