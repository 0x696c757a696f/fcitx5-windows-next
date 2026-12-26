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
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include <windows.h>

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

// What tells two switches apart on screen: their two choices, in either
// order. A schema may define the same switch under a second name so that
// other tools find it; shown twice, the user sees one entry repeated.
std::string switchChoices(std::string_view text) {
    constexpr std::string_view kArrow = " → ";
    const auto arrow = text.find(kArrow);
    if (arrow == std::string_view::npos)
        return std::string(text);
    auto now = text.substr(0, arrow);
    auto next = text.substr(arrow + kArrow.size());
    if (next < now)
        std::swap(now, next);
    return std::string(now) + '\n' + std::string(next);
}

// Half and full width as a sign every reader knows, set before the name the
// schema or Fcitx gives the two, whatever language that is in: an empty
// circle and a filled one. A sign alone would be a riddle. Windows fonts
// carry both in one design and size; a half disc comes from another font and
// is drawn larger than the filled circle beside it.
// Empty when the action's icon does not tell the state.
std::string widthSign(std::string_view icon) {
    if (icon == "fcitx-rime-option-on" || icon == "fcitx-fullwidth-active")
        return "\u25CF";
    if (icon == "fcitx-rime-option-off" || icon == "fcitx-fullwidth-inactive")
        return "\u25CB";
    return {};
}

// The switches of the current Rime schema, each with its current choice.
// fcitx5-rime names their actions fcitx-rime-<schema>-<option>, and its toggles
// read "<now> → <next>".
std::string schemaStates(InputContext& context) {
    constexpr std::string_view kArrow = " → ";
    std::string lines;
    std::vector<std::string> seen;
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (!action || action->isSeparator())
            continue;
        const std::string_view name = action->name();
        if (name.rfind("fcitx-rime-", 0) != 0 || name == "fcitx-rime-im")
            continue;
        std::string text = action->shortText(&context);
        if (auto choices = switchChoices(text);
            std::find(seen.begin(), seen.end(), choices) != seen.end())
            continue;
        else
            seen.push_back(std::move(choices));
        if (const auto arrow = text.find(kArrow); arrow != std::string::npos)
            text.resize(arrow);
        if (text.empty())
            continue;
        const auto option = name.substr(name.rfind('-') + 1);
        if (option == "full_shape") {
            if (const auto width = widthSign(action->icon(&context)); !width.empty())
                text = width + ' ' + text;
        }
        const bool common = option == "ascii_punct" || option == "full_shape" ||
                            option == "traditionalization" || option == "simplification" ||
                            option == "traditional" || option == "simplified" ||
                            option.starts_with("zh_") || option.starts_with("s2");
        lines += "state\t" + statusAreaField(text) + '\t' + (common ? "1" : "0") + '\n';
    }
    return lines;
}

// Fcitx's own switches that the input method put in its status area:
// simplified or traditional, punctuation and character width. Each names its
// current choice.
std::string sharedStates(InputContext& context) {
    std::string lines;
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (!action || action->isSeparator())
            continue;
        const std::string_view name = action->name();
        if (name != "chttrans" && name != "punctuation" && name != "fullwidth")
            continue;
        auto text = action->shortText(&context);
        if (name == "fullwidth") {
            if (const auto width = widthSign(action->icon(&context)); !width.empty())
                text = width + ' ' + text;
        }
        if (!text.empty())
            lines += "state\t" + statusAreaField(text) + "\t1\n";
    }
    return lines;
}

// Deploying and syncing Rime go on in the background.
bool startsBackgroundTask(const Action& action) {
    return action.name() == "fcitx-rime-deploy" || action.name() == "fcitx-rime-sync";
}

// Whether Rime is deploying or syncing, or did so in vain the last time. The
// long text of its deploy action says so.
std::string schemaTask(InputContext& context) {
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (!action || !action->menu())
            continue;
        for (Action* child : action->menu()->actions()) {
            if (!child || child->name() != "fcitx-rime-deploy")
                continue;
            const std::string state = child->longText(&context);
            if (state == "running" || state == "failed")
                return "task\t" + state + '\n';
        }
    }
    return {};
}

// Safe Mode loads only the built-in Pinyin. The indicator says so, or the user sees their
// input method gone without a reason.
std::string_view safeModeLabel() {
    const LANGID language = GetUserDefaultUILanguage();
    switch (PRIMARYLANGID(language)) {
    case LANG_CHINESE:
        return "安全模式";
    case LANG_JAPANESE:
        return "セーフモード";
    case LANG_KOREAN:
        return "안전 모드";
    default:
        return "Safe Mode";
    }
}

} // namespace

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
    // fcitx5-rime hands out the first character of the schema's name, which
    // may be a decoration ("🌟晨星"). The whole name lets the label skip it.
    if (context && !display.empty() && static_cast<unsigned char>(display.front()) >= 0x80) {
        if (auto schema = schemaNameFor(*context, id); !schema.empty())
            display = std::move(schema);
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
    std::vector<std::string> switches;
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
                auto choices = switchChoices(action->shortText(&context));
                if (std::find(switches.begin(), switches.end(), choices) != switches.end())
                    continue;
                switches.push_back(std::move(choices));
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

// The icon of the state the context is in. The toggle key leaves a Rime
// schema for the keyboard, not for Rime's own Latin mode; when Rime is what
// the key returns to, the keyboard shows the Latin icon of the schema last
// used, as it does in Weasel. Called on the event loop thread only.
std::string stateIcon(Instance& instance, InputContext& context, const std::string& id,
                      bool latin) {
    static std::string lastSchema;
    if (id == "rime") {
        auto schema = schemaNameFor(context, id);
        if (!schema.empty())
            lastSchema = schema;
        return statusIconPath(id, schema, instance.inputMethodIcon(&context), latin);
    }
    if (id.rfind("keyboard-", 0) == 0 && !lastSchema.empty() &&
        instance.inputMethodManager().currentGroup().defaultInputMethod() == "rime") {
        return statusIconPath("rime", lastSchema, {}, true);
    }
    return statusIconPath(id, {}, instance.inputMethodIcon(&context), latin);
}

std::string statusAreaPayload(Instance& instance, InputContext& context, bool modeHint,
                              bool safeMode) {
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
        if (const auto icon = stateIcon(instance, context, status.id, latin); !icon.empty()) {
            payload += "icon\t" + statusAreaField(icon) + '\n';
        }
    } catch (...) {
    }
    if (!modeHint)
        payload += "hint\t0\n";
    if (safeMode)
        payload += "state\t" + statusAreaField(std::string(safeModeLabel())) + "\t1\n";
    if (status.id == "rime")
        payload += schemaStates(context) + schemaTask(context);
    else
        payload += sharedStates(context);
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
