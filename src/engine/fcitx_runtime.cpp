#include "fcitx_runtime.h"
#include "engine_core_ffi.h"
#include "engine_environment.h"
#include "engine_input_context.h"
#include "engine_snapshot.h"
#include "fcitx_config_bridge.h"
#include "key_event.h"
#include "protocol_ffi.h"
#include "rime_build_cache.h"
#include "status_area.h"

#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx/action.h>
#include <fcitx/addonmanager.h>
#include <fcitx/globalconfig.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputmethodgroup.h>
#include <fcitx/inputmethodmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/userinterfacemanager.h>

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <filesystem>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

namespace fcitx::windows::engine {
namespace {

constexpr int kMaximumCandidateViews = 128;
// Candidate ids carry the candidate's index plus one in their low byte. These two values, above
// every index, stand for the candidate window's page arrows.
constexpr std::uint64_t kPreviousPageCandidate = 0xfeU;
constexpr std::uint64_t kNextPageCandidate = 0xffU;

// Number of candidates reachable through the list's bulk API, or -1 when the
// list must be read page by page. Rime implements candidateFromAll() but
// reports totalSize() == -1, so in scroll mode its candidates are counted by
// reading ahead until the list ends; without that the expanded grid never
// opens for Rime.
int bulkCandidateCount(const CandidateList& list, bool scrollMode) {
    const auto* bulk = list.toBulk();
    if (!bulk)
        return -1;
    if (const int total = bulk->totalSize(); total >= 0)
        return total;
    if (!scrollMode)
        return -1;
    int count = 0;
    try {
        while (count < kMaximumCandidateViews) {
            (void)bulk->candidateFromAll(count);
            ++count;
        }
    } catch (const std::exception&) {
    }
    return count > list.size() ? count : -1;
}

const CandidateWord& candidateAt(const CandidateList& list, bool bulk, int index) {
    return bulk ? list.toBulk()->candidateFromAll(index) : list.candidate(index);
}

} // namespace

class FcitxRuntime::Impl final {
  public:
    std::unique_ptr<Instance> instance;
    std::unordered_map<ClientContextKey, std::unique_ptr<EngineInputContext>, KeyHash> contexts;
    std::unique_ptr<EngineInputContext> warmupContext;
    EngineInputContext* focused{};
    bool safeMode{};
    // Rust-authoritative context/composition/revision ledger (E2 cutover).
    // The ledger also owns the per-context product state maps
    // (`carets`/`popupAllowed`/`selectedOverride`/`inputMethodOverridden`).
    EngineLedger ledger;
    // Immutable snapshot of config.toml, loaded once at startup. The input
    // hot path (processKey) reads this in memory instead of reopening and
    // re-parsing the file on every keystroke.
    EngineConfig config;
    // config.toml's modification time when `config` was last read.
    std::optional<std::filesystem::file_time_type> configReadStamp;

    // The engine starts with only the addons of the startup configuration, so
    // an input method enabled later has no entry until the engine restarts.
    // Leaving it out keeps the switch hotkeys from cycling onto it.
    void dropUnavailableInputMethods(EngineConfig& next) {
        auto& manager = instance->inputMethodManager();
        // Fcitx lists the input methods of every installed addon, also of one that is
        // disabled (Rime in Safe Mode) or has failed to load.
        const auto available = [this, &manager](const std::string& id) {
            const auto* entry = manager.entry(id);
            const auto* addon =
                entry ? instance->addonManager().addonInfo(entry->addon()) : nullptr;
            return addon && addon->isEnabled();
        };
        std::erase_if(next.enabled, [&available](const std::string& id) { return !available(id); });
        // When none of the configured input methods loads, Pinyin keeps the user typing
        // instead of the engine refusing to start and being restarted over and over. The
        // default goes first, so the others stay unloaded when it works.
        const auto loads = [this](const std::string& id) {
            return instance->inputMethodEngine(id) != nullptr;
        };
        const std::string preferred = next.defaultInputMethod.value_or("");
        const bool usable =
            (std::find(next.enabled.begin(), next.enabled.end(), preferred) != next.enabled.end() &&
             loads(preferred)) ||
            std::any_of(next.enabled.begin(), next.enabled.end(), loads);
        if (!usable && available("pinyin")) {
            next.enabled.assign(1, "pinyin");
        }
    }

    // Loads the engine of `id` unless it is loaded, and gives it the page size from
    // Settings. Every switch goes through here: only the default input method is loaded
    // at startup, and idle ones are released. Returns whether `id` can be used.
    bool prepareInputMethod(const std::string& id) {
        if (!instance->inputMethodManager().entry(id) || !instance->inputMethodEngine(id))
            return false;
        applyPageSizeTo(id);
        return true;
    }

    // Releases an engine once no window has used it for a while; its dictionaries take
    // tens of megabytes. It loads again on the next switch. Only engines known to survive
    // being loaded twice in one process are listed; an addon's destructor normally runs
    // only when the engine exits.
    void releaseIdleInputMethods() {
        const auto now = std::chrono::steady_clock::now();
        std::set<std::string> used;
        const auto& manager = instance->inputMethodManager();
        const auto use = [&used, &manager](const std::string& id) {
            if (const auto* entry = manager.entry(id))
                used.insert(entry->addon());
        };
        use(manager.currentGroup().defaultInputMethod());
        if (warmupContext)
            use(instance->inputMethod(warmupContext.get()));
        for (const auto& [contextKey, context] : contexts)
            use(instance->inputMethod(context.get()));
        for (const char* addon : {"pinyin", "rime"}) {
            if (used.contains(addon) || !instance->addonManager().lookupAddon(addon)) {
                idleSince.erase(addon);
                continue;
            }
            const auto since = idleSince.try_emplace(addon, now).first->second;
            if (now - since < inputMethodIdleTime)
                continue;
            idleSince.erase(addon);
            instance->addonManager().unloadAddon(addon);
        }
    }

    // When each loaded but unused engine was first seen unused.
    std::map<std::string, std::chrono::steady_clock::time_point> idleSince;
    std::chrono::milliseconds inputMethodIdleTime = std::chrono::minutes(5);

    void ensureInputMethods() {
        auto& manager = instance->inputMethodManager();
        manager.refresh();
        configReadStamp = configStamp();
        config = readEngineConfig();
        dropUnavailableInputMethods(config);
        applyInputMethodGroup();
    }

    // Rebuilds the current group from `config`. setGroup resets the input
    // method of every input context, so this runs only when the list or the
    // default changed.
    void applyInputMethodGroup() {
        auto& manager = instance->inputMethodManager();
        InputMethodGroup group = manager.currentGroup();
        auto& items = group.inputMethodList();
        auto contains = [&items](const std::string& name) {
            return std::any_of(items.begin(), items.end(),
                               [&](const auto& item) { return item.name() == name; });
        };
        const std::string previousDefault = group.defaultInputMethod();
        // Config Core owns the enabled list and its order, so an input method
        // removed in Settings also leaves the switch cycle.
        items.clear();
        for (const std::string& id : config.enabled) {
            if (manager.entry(id) && !contains(id)) {
                items.emplace_back(id);
            }
        }
        // Only the default input method is loaded here; the others load when the
        // user switches to them. A switch hotkey has its own, longer deadline for
        // that (`may_switch_input_method` in protocol-core).
        const auto usable = [this, &contains](const std::string& id) {
            return contains(id) && prepareInputMethod(id);
        };
        std::string selected;
        const std::string configuredDefault = config.defaultInputMethod.value_or("");
        if (!configuredDefault.empty() && usable(configuredDefault)) {
            selected = configuredDefault;
        }
        if (selected.empty() && !previousDefault.empty() && previousDefault != "keyboard-us" &&
            usable(previousDefault)) {
            selected = previousDefault;
        }
        for (auto fallback = config.enabled.begin();
             selected.empty() && fallback != config.enabled.end(); ++fallback) {
            if (usable(*fallback))
                selected = *fallback;
        }
        if (selected.empty())
            return;
        const auto keyboard = std::find_if(items.begin(), items.end(), [](const auto& item) {
            return item.name() == "keyboard-us";
        });
        if (!manager.entry("keyboard-us"))
            throw std::runtime_error("Windows keyboard passthrough addon is unavailable");
        if (keyboard == items.end())
            items.insert(items.begin(), InputMethodGroupItem("keyboard-us"));
        else if (keyboard != items.begin())
            std::rotate(items.begin(), keyboard, std::next(keyboard));
        group.setDefaultInputMethod(selected);
        manager.setGroup(std::move(group));
        manager.save();
        switchedForAll = false;
        switchedPrograms.clear();
        // A window the user had switched by hotkey keeps that input method on
        // its next key. A new default from Settings must win there too, not
        // only in windows that were never switched.
        for (auto& [contextKey, context] : contexts) {
            const FcitxEngineContextKeyC ledgerKey = toLedgerKey(contextKey);
            (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 0);
            if (instance->inputMethod(context.get()) != selected)
                instance->setCurrentInputMethod(context.get(), selected, true);
        }
        // With no window focused, the status Settings and the language bar
        // read is the warm-up context's; it must show the new default too.
        if (warmupContext && instance->inputMethod(warmupContext.get()) != selected)
            instance->setCurrentInputMethod(warmupContext.get(), selected, true);
        dispatchPendingEvents();
    }

    // Fcitx copies a switch to the other input contexts that share input state
    // (Settings > Advanced > Share Input State). Those contexts must then keep the
    // shared input method instead of being reset to the default on their next key.
    // Pinyin learns from every commit, but Fcitx saves only after a long idle
    // period or on exit; a crash or forced restart would lose what it learned.
    bool userDataUnsaved{};
    std::chrono::steady_clock::time_point lastCommit;

    bool switchedForAll{};
    std::set<std::string> switchedPrograms;

    void recordSharedSwitch(const EngineInputContext& context) {
        switchedForAll = true;
        switchedPrograms.insert(context.program());
    }

    bool sharesSwitch(const EngineInputContext& context) const {
        switch (instance->globalConfig().shareInputState()) {
        case PropertyPropagatePolicy::All:
            return switchedForAll;
        case PropertyPropagatePolicy::Program:
            return switchedPrograms.contains(context.program());
        default:
            return false;
        }
    }

    // A Shift tap in Rime belongs to the schema: its ascii_composer commits
    // or keeps the typed code as the schema says and turns ascii_mode on or
    // off. Rime acts on the release, so it gets both halves of the tap.
    // Returns false when that did not change what the keys type, as with a
    // schema that binds Shift to nothing, so the caller switches as usual.
    bool schemaTakesShiftTap(EngineInputContext& context, KeyEvent& press) {
        if (press.isRelease() || press.rawKey().sym() != FcitxKey_Shift_L ||
            instance->inputMethod(&context) != "rime") {
            return false;
        }
        auto* engine = instance->inputMethodEngine(&context);
        const auto* entry = instance->inputMethodEntry(&context);
        if (!engine || !entry)
            return false;
        const bool latin = typesLatinLetters(*instance, context, "rime");
        // Straight to Rime: on the way through Fcitx, its own Shift trigger
        // would leave the input method on the release.
        engine->keyEvent(*entry, press);
        KeyEvent release(&context, press.rawKey(), true);
        engine->keyEvent(*entry, release);
        dispatchPendingEvents();
        return instance->inputMethod(&context) == "rime" &&
               typesLatinLetters(*instance, context, "rime") != latin;
    }

    void toggleInputMethod(const EngineConfig& config, const ClientContextKey& key,
                           EngineInputContext& context) {
        auto& manager = instance->inputMethodManager();
        const std::string current = instance->inputMethod(&context);
        if (current == "keyboard-us") {
            const auto defaultName = config.defaultInputMethod.value_or("pinyin");
            if (prepareInputMethod(defaultName))
                instance->setCurrentInputMethod(&context, defaultName, true);
        } else if (manager.entry("keyboard-us")) {
            instance->setCurrentInputMethod(&context, "keyboard-us", true);
        }
        // The per-key reset to the group default below must not undo a user
        // switch on the following keystroke.
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
        (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 1);
        recordSharedSwitch(context);
    }

    void nextInputMethod(const EngineConfig& config, const ClientContextKey& key,
                         EngineInputContext& context) {
        const std::string current = instance->inputMethod(&context);
        const std::size_t count = config.enabled.size();
        const auto iter = std::find(config.enabled.begin(), config.enabled.end(), current);
        const std::size_t first = iter == config.enabled.end()
                                      ? 0
                                      : static_cast<std::size_t>(iter - config.enabled.begin()) + 1;
        // One that fails to load is skipped, so it cannot block the cycle.
        for (std::size_t step = 0; step < count; ++step) {
            const std::string& next = config.enabled[(first + step) % count];
            if (!prepareInputMethod(next))
                continue;
            instance->setCurrentInputMethod(&context, next, true);
            const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
            (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 1);
            recordSharedSwitch(context);
            return;
        }
    }

    EngineInputContext& contextFor(const ClientContextKey& key) {
        auto found = contexts.find(key);
        if (found != contexts.end())
            return *found->second;
        for (auto iterator = contexts.begin(); iterator != contexts.end();) {
            if (iterator->first.processId == key.processId &&
                iterator->first.contextId == key.contextId &&
                iterator->first.connectionId != key.connectionId) {
                iterator = eraseContext(iterator);
            } else {
                ++iterator;
            }
        }
        auto context = std::make_unique<EngineInputContext>(instance->inputContextManager(),
                                                            programForProcess(key.processId));
        auto* result = context.get();
        contexts.emplace(key, std::move(context));
        return *result;
    }

    decltype(contexts)::iterator eraseContext(decltype(contexts)::iterator iterator) {
        auto* context = iterator->second.get();
        try {
            context->reset();
            if (context->hasFocus())
                context->focusOut();
        } catch (...) {
        }
        if (focused == context)
            focused = nullptr;
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(iterator->first);
        fcitx5_engine_core_ledger_forget(ledger.get(), &ledgerKey);
        return contexts.erase(iterator);
    }

    void applyFcitxPageSize() {
        if (!config.candidatePageSize)
            return;
        RawConfig raw;
        instance->globalConfig().save(raw);
        raw.setValueByPath("Behavior/DefaultPageSize", std::to_string(*config.candidatePageSize));
        instance->globalConfig().load(raw, true);
        for (const std::string& id : config.enabled)
            applyPageSizeTo(id);
    }

    // Pinyin, shuangpin and the tables page with their own PageSize option and
    // ignore DefaultPageSize, so the Settings value goes to each input method
    // that has one. One that is not loaded gets it when it loads.
    void applyPageSizeTo(const std::string& id) {
        if (!config.candidatePageSize)
            return;
        const auto* entry = instance->inputMethodManager().entry(id);
        if (!entry || !entry->isConfigurable())
            return;
        auto* engine =
            static_cast<InputMethodEngine*>(instance->addonManager().lookupAddon(entry->addon()));
        if (!engine)
            return;
        const auto* configuration = engine->getConfigForInputMethod(*entry);
        if (!configuration)
            return;
        // The input methods accept 3 to 10 candidates per page and fall back
        // to their default outside that range.
        const std::string pageSize = std::to_string(std::clamp(*config.candidatePageSize, 3, 10));
        RawConfig current;
        configuration->save(current);
        // Pinyin keeps PageSize at the top level, the tables in [Table].
        for (const char* path : {"PageSize", "Table/PageSize"}) {
            const auto* value = current.valueByPath(path);
            if (!value)
                continue;
            if (*value != pageSize) {
                RawConfig update;
                // Tables take the [Table] section itself.
                update.setValueByPath("PageSize", pageSize);
                engine->setConfigForInputMethod(*entry, update);
            }
            break;
        }
    }

    void dispatchPendingEvents() {
        if (instance)
            instance->eventDispatcher().dispatchPending();
    }

    RuntimeResult collectResult(const ClientContextKey& key, EngineInputContext& context,
                                bool handled) {
        dispatchPendingEvents();
        RuntimeResult output;
        output.handled = handled;
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
        int popupAllowed = 0;
        if (fcitx5_engine_core_popup_allowed(ledger.get(), &ledgerKey, &popupAllowed))
            output.popupAllowed = popupAllowed != 0;
        output.contentLocaleUtf8 =
            contentLocaleToString(fcitx5_engine_core_content_locale_for_input_method(
                instance ? instance->inputMethod(&context).c_str() : ""));
        output.commitUtf8 = context.takeCommit();
        if (!output.commitUtf8.empty()) {
            lastCommit = std::chrono::steady_clock::now();
            userDataUnsaved = true;
        }
        auto [preedit, caretOffset] = readPreedit(context);
        output.preeditUtf8 = std::move(preedit);
        output.preeditCaretUtf8 = caretOffset;
        if (const auto operation = context.takeDeleteSurroundingText()) {
            output.deleteSurroundingText = true;
            output.deleteSurroundingOffset = operation->offset;
            output.deleteSurroundingSize = operation->size;
        }
        if (const auto operation = context.takeForwardKey()) {
            output.forwardKey = true;
            output.forwardKeySym = operation->sym;
            output.forwardKeyStates = operation->states;
            output.forwardKeyCode = operation->code;
            output.forwardKeyRelease = operation->release;
        }
        const auto candidateList = context.inputPanel().candidateList();
        const bool hasCandidates = candidateList && !candidateList->empty();
        std::uint64_t composition = 0;
        std::uint64_t revision = 0;
        // An empty preedit terminates the typing composition.  Fcitx may
        // briefly retain its old candidate list while processing Backspace,
        // but that stale list must not keep the Rust/TSF composition alive.
        (void)fcitx5_engine_core_ledger_end_result(
            ledger.get(), &ledgerKey, !output.preeditUtf8.empty() ? 1 : 0, &composition, &revision);
        if (hasCandidates) {
            const int fcitxPageSize = std::clamp(candidateList->size(), 0, kMaximumCandidateViews);
            // Rime exposes a BulkCandidateList whose totalSize() and
            // globalCursorIndex() are -1. Outside scroll mode it is read as an
            // ordinary pageable list, so the UI gets page-local candidates
            // plus a valid selection; in scroll mode its candidates are
            // counted ahead (bulkCandidateCount) so the grid can expand.
            const int reportedTotal = bulkCandidateCount(*candidateList, config.scrollMode);
            const bool realBulk = reportedTotal >= 0;
            const int pageSize = realBulk
                                     ? std::clamp(config.candidatePageSize.value_or(fcitxPageSize),
                                                  1, kMaximumCandidateViews)
                                     : fcitxPageSize;
            output.candidatePageSize = static_cast<std::uint32_t>(pageSize);
            const int size =
                realBulk ? std::clamp(reportedTotal, 0, kMaximumCandidateViews) : fcitxPageSize;
            output.candidateBulk = realBulk;
            output.candidateEnd = !realBulk || (reportedTotal >= 0 && size >= reportedTotal);
            int cursor = candidateList->cursorIndex();
            if (const auto* bulkCursor = candidateList->toBulkCursor()) {
                const int global = bulkCursor->globalCursorIndex();
                if (global >= 0)
                    cursor = global;
            }
            std::uint32_t overrideValue = 0;
            if (fcitx5_engine_core_selected_override(ledger.get(), &ledgerKey, &overrideValue)) {
                cursor = static_cast<int>(overrideValue);
            }
            if (cursor >= 0 && cursor < size)
                output.selectedCandidate = static_cast<std::uint32_t>(cursor);
            int page = 0;
            bool pagesFollow = false;
            if (const auto* pageable = candidateList->toPageable(); pageable) {
                page = (std::max)(0, pageable->currentPage());
                // A page-local list tells the candidate window which way it can turn: a page
                // above zero means earlier pages exist, a total above the count means later
                // ones do. Rime reports no page number, only whether one precedes.
                if (!realBulk) {
                    if (pageable->hasPrev())
                        page = (std::max)(page, 1);
                    pagesFollow = pageable->hasNext();
                }
                output.candidatePage = static_cast<std::uint32_t>(page);
            }
            const int dimension = (std::max)(1, pageSize);
            output.candidates.reserve(static_cast<std::size_t>(size));
            for (int index = 0; index < size; ++index) {
                const auto& word = candidateAt(*candidateList, realBulk, index);
                std::string label;
                if (!realBulk) {
                    label = candidateList->label(index).toString();
                } else if (config.scrollMode) {
                    std::uint32_t scrollOffset = 0;
                    if (fcitx5_engine_core_scroll_label_offset(
                            config.vertical ? 1 : 0,
                            static_cast<std::uint32_t>((std::max)(0, cursor)),
                            static_cast<std::uint32_t>(index),
                            static_cast<std::uint32_t>(dimension), static_cast<std::uint32_t>(size),
                            &scrollOffset)) {
                        label = std::to_string(scrollOffset + 1U);
                    }
                } else if (index >= page * dimension && index < (page + 1) * dimension) {
                    label = std::to_string(index - page * dimension + 1);
                }
                output.candidates.push_back(CandidateView{
                    (composition << 8U) | static_cast<std::uint64_t>(index + 1), std::move(label),
                    word.text().toString(), word.comment().toString()});
            }
            output.candidateTotal = static_cast<std::uint32_t>(size + (pagesFollow ? 1 : 0));
            if (realBulk)
                output.candidateTotal = static_cast<std::uint32_t>(reportedTotal);
            // An empty preedit terminates the typing session. Do not expose
            // the stale Fcitx candidate list as a prediction popup: Backspace
            // must close the real candidate window immediately.
            output.candidateVisibility = output.preeditUtf8.empty() ? 0U : 1U;
        }
        output.compositionId = composition;
        output.revision = revision;
        FcitxEngineCaretC caretC{};
        if (fcitx5_engine_core_caret(ledger.get(), &ledgerKey, &caretC))
            output.caret = fromLedgerCaret(caretC);
        // E5-2: the canonical snapshot payload budgets are Rust-validated;
        // fail closed if the snapshot exceeds the wire limits.
        FcitxEngineSnapshotC snapshot{};
        snapshot.handled = output.handled ? 1U : 0U;
        snapshot.commitUtf8Len = output.commitUtf8.size();
        snapshot.preeditUtf8Len = output.preeditUtf8.size();
        snapshot.preeditCaretUtf8 = output.preeditCaretUtf8;
        snapshot.compositionId = output.compositionId;
        snapshot.revision = output.revision;
        snapshot.candidateCount = static_cast<std::uint32_t>(output.candidates.size());
        std::size_t labelMax = 0;
        std::size_t textMax = 0;
        std::size_t commentMax = 0;
        for (const auto& candidate : output.candidates) {
            labelMax = (std::max)(labelMax, candidate.labelUtf8.size());
            textMax = (std::max)(textMax, candidate.textUtf8.size());
            commentMax = (std::max)(commentMax, candidate.commentUtf8.size());
        }
        snapshot.candidateLabelLenMax = labelMax;
        snapshot.candidateTextLenMax = textMax;
        snapshot.candidateCommentLenMax = commentMax;
        snapshot.contentLocaleUtf8Len = output.contentLocaleUtf8.size();
        snapshot.selectedCandidate = output.selectedCandidate;
        snapshot.candidatePage = output.candidatePage;
        snapshot.candidateTotal = output.candidateTotal;
        snapshot.candidateVisibility = output.candidateVisibility;
        snapshot.candidatePageSize = output.candidatePageSize;
        snapshot.candidateBulk = output.candidateBulk ? 1U : 0U;
        snapshot.candidateEnd = output.candidateEnd ? 1U : 0U;
        snapshot.deleteSurroundingText = output.deleteSurroundingText ? 1U : 0U;
        snapshot.deleteSurroundingOffset = output.deleteSurroundingOffset;
        snapshot.deleteSurroundingSize = output.deleteSurroundingSize;
        snapshot.forwardKey = output.forwardKey ? 1U : 0U;
        snapshot.forwardKeySym = output.forwardKeySym;
        snapshot.forwardKeyStates = output.forwardKeyStates;
        snapshot.forwardKeyCode = output.forwardKeyCode;
        snapshot.forwardKeyRelease = output.forwardKeyRelease ? 1U : 0U;
        snapshot.caretValid = output.caret.valid ? 1U : 0U;
        snapshot.popupAllowed = output.popupAllowed ? 1U : 0U;
        if (fcitx5_engine_core_validate_snapshot(&snapshot) == 0) {
            throw std::invalid_argument("invalid engine snapshot");
        }
        return output;
    }
};

FcitxRuntime::FcitxRuntime() : impl_(std::make_unique<Impl>()) {}
FcitxRuntime::~FcitxRuntime() = default;

bool FcitxRuntime::initialize(bool safeMode) {
    try {
        if (!setupEnvironment())
            return false;
        impl_->config = readEngineConfig();
        impl_->safeMode = safeMode;
        applyMessageLocale(impl_->config.uiLanguage);
        std::string enabledAddons;
        std::vector<std::string> arguments;
        if (safeMode) {
            enabledAddons = "windowskeyboard,pinyin,punctuation";
        } else {
            // Do not let the set of installed optional addons decide the
            // product startup surface. A clean Windows profile defaults to
            // pinyin-only, so normal startup explicitly enables the adapter
            // and addons needed by the configured input methods/tests instead
            // of loading every bundled on-demand addon (for example Rime,
            // table, or spell) before the first TSF client can type.
            enabledAddons = startupAddonList(impl_->config, packageAddonNames());
        }
        arguments = {"fcitx5-engine", "--disable=all", "--enable=" + enabledAddons};
        std::vector<char*> argv;
        argv.reserve(arguments.size());
        for (auto& argument : arguments)
            argv.push_back(argument.data());
        impl_->instance = std::make_unique<Instance>(static_cast<int>(argv.size()), argv.data());
        impl_->instance->addonManager().registerDefaultLoader(nullptr);
        impl_->instance->initialize();
        removeOutdatedRimeDictionaries();
        impl_->ensureInputMethods();
        impl_->applyFcitxPageSize();
        const auto& group = impl_->instance->inputMethodManager().currentGroup();
        const std::string selected = group.defaultInputMethod();
        if (selected.empty() || !impl_->instance->inputMethodManager().entry(selected))
            return false;
        if (!impl_->instance->inputMethodEngine(selected))
            return false;
        // Activate the default engine before accepting TSF traffic.
        // This is an internal context initialization only: no synthetic text key
        // is sent. Addons that need deeper preload must expose an explicit,
        // side-effect-free preload hook; generic warmup must not learn,
        // commit, mutate history, or consume what looks like a real user key.
        impl_->warmupContext =
            std::make_unique<EngineInputContext>(impl_->instance->inputContextManager());
        impl_->warmupContext->focusIn();
        impl_->instance->setCurrentInputMethod(impl_->warmupContext.get(), selected, true);
        impl_->dispatchPendingEvents();
        if (!warmupHasNoUserState(*impl_->warmupContext))
            return false;
        impl_->focused = impl_->warmupContext.get();
        return true;
    } catch (...) {
        impl_->instance.reset();
        return false;
    }
}

::fcitx::EventLoop& FcitxRuntime::eventLoop() { return impl_->instance->eventLoop(); }

RuntimeResult FcitxRuntime::processKey(const ClientContextKey& key,
                                       const FcitxKeyRequestC& request) {
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
    if (fcitx5_engine_core_ledger_begin_key(
            impl_->ledger.get(), &ledgerKey, request.metadata.revision,
            request.metadata.compositionId) != FCITX_ENGINE_CORE_OK) {
        throw std::invalid_argument("stale input context state");
    }
    auto& context = impl_->contextFor(key);
    (void)fcitx5_engine_core_set_popup_allowed(impl_->ledger.get(), &ledgerKey,
                                               request.popupAllowed ? 1 : 0);
    if (impl_->focused != &context) {
        if (impl_->focused && impl_->focused->hasFocus())
            impl_->focused->focusOut();
        context.focusIn();
        impl_->focused = &context;
        impl_->dispatchPendingEvents();
    }
    // E3 event-shape consolidation: the unified Event→Action decision is
    // Rust-owned (`fcitx5_engine_core_handle_key_event`); the adapter only
    // flattens Fcitx facts and executes the returned decision.
    KeyEvent event(&context, keyFromRequest(request),
                   (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_RELEASE) != 0);
    const KeySym keySym = event.key().sym();
    const auto& group = impl_->instance->inputMethodManager().currentGroup();
    const std::string requestIm =
        request.inputMethod.data
            ? std::string(reinterpret_cast<const char*>(request.inputMethod.data),
                          request.inputMethod.len)
            : std::string{};
    const std::string& defaultIm = group.defaultInputMethod();
    const bool hasRequestIm = !requestIm.empty();
    const bool requestImValid =
        hasRequestIm && impl_->instance->inputMethodManager().entry(requestIm) != nullptr;
    const bool defaultImValid = impl_->instance->inputMethodManager().entry(defaultIm) != nullptr;
    const std::string& currentIm = impl_->instance->inputMethod(&context);
    int inputMethodOverridden = 0;
    const bool hasImOverride = fcitx5_engine_core_input_method_overridden(
                                   impl_->ledger.get(), &ledgerKey, &inputMethodOverridden) != 0;
    FcitxEngineKeyEventC keyEvent{};
    keyEvent.keySym = static_cast<std::uint32_t>(keySym);
    keyEvent.keyFlags = request.keyFlags;
    keyEvent.isRelease = event.isRelease() ? 1U : 0U;
    keyEvent.hotkeyToggle =
        impl_->config.hotkeyToggle ? impl_->config.hotkeyToggle->c_str() : nullptr;
    keyEvent.hotkeyNext = impl_->config.hotkeyNext ? impl_->config.hotkeyNext->c_str() : nullptr;
    keyEvent.surroundingTextValid = request.surroundingTextValid ? 1U : 0U;
    keyEvent.currentSurroundingValid = context.hasSurroundingText() ? 1U : 0U;
    keyEvent.hasRequestIm = hasRequestIm ? 1U : 0U;
    keyEvent.requestImValid = requestImValid ? 1U : 0U;
    keyEvent.defaultImValid = defaultImValid ? 1U : 0U;
    keyEvent.defaultImNonempty = !defaultIm.empty() ? 1U : 0U;
    keyEvent.currentEqRequest = hasRequestIm && currentIm == requestIm ? 1U : 0U;
    keyEvent.currentEqDefault = currentIm == defaultIm ? 1U : 0U;
    keyEvent.imOverridden =
        (hasImOverride && inputMethodOverridden != 0) || impl_->sharesSwitch(context) ? 1U : 0U;
    if (const auto list = context.inputPanel().candidateList(); list && !list->empty()) {
        const int bulkCount = bulkCandidateCount(*list, impl_->config.scrollMode);
        const auto* bulkCursor = list->toBulkCursor();
        auto* pageable = list->toPageable();
        keyEvent.hasCandidates = 1U;
        keyEvent.view.count = bulkCount >= 0 ? bulkCount : list->size();
        keyEvent.view.listSize = static_cast<std::int32_t>(list->size());
        keyEvent.view.cursor = static_cast<std::int32_t>(list->cursorIndex());
        keyEvent.view.bulkCursor =
            bulkCursor ? static_cast<std::int32_t>(bulkCursor->globalCursorIndex()) : -1;
        keyEvent.view.hasBulkCursor = bulkCursor ? 1U : 0U;
        keyEvent.view.hasBulk = bulkCount >= 0 ? 1U : 0U;
        keyEvent.view.pageable = pageable ? 1U : 0U;
        keyEvent.view.hasPrev = pageable && pageable->hasPrev() ? 1U : 0U;
        keyEvent.view.hasNext = pageable && pageable->hasNext() ? 1U : 0U;
        keyEvent.config.scrollMode = impl_->config.scrollMode ? 1U : 0U;
        keyEvent.config.vertical = impl_->config.vertical ? 1U : 0U;
        keyEvent.config.candidatePageSize =
            impl_->config.candidatePageSize
                ? static_cast<std::int32_t>(*impl_->config.candidatePageSize)
                : -1;
        std::uint32_t overrideValue = 0;
        if (fcitx5_engine_core_selected_override(impl_->ledger.get(), &ledgerKey, &overrideValue)) {
            keyEvent.hasOverride = 1U;
            keyEvent.overrideValue = overrideValue;
        }
    }
    FcitxEngineKeyDecisionC decision{};
    if (fcitx5_engine_core_handle_key_event(&keyEvent, &decision) != FCITX_ENGINE_CORE_OK) {
        // Fail closed: forward the key to Fcitx without any product action.
        context.keyEvent(event);
        const FcitxEngineCaretC failCaret = toLedgerCaret(request.caret);
        (void)fcitx5_engine_core_set_caret(impl_->ledger.get(), &ledgerKey, &failCaret);
        return impl_->collectResult(key, context, event.accepted());
    }
    // Execute the surrounding-text action.
    if (context.applySurroundingText(request, decision)) {
        context.updateSurroundingText();
    }
    // Execute the input-method selection.
    if (decision.imSelection != FCITX_ENGINE_CORE_IM_SELECTION_NONE) {
        const std::string& target =
            decision.imSelection == FCITX_ENGINE_CORE_IM_SELECTION_REQUEST ? requestIm : defaultIm;
        if (impl_->prepareInputMethod(target))
            impl_->instance->setCurrentInputMethod(&context, target, true);
        impl_->dispatchPendingEvents();
    }
    // Main path: input-method switch hotkey.
    if (decision.imSwitch == FCITX_ENGINE_CORE_IM_ACTION_TOGGLE) {
        if (!impl_->schemaTakesShiftTap(context, event))
            impl_->toggleInputMethod(impl_->config, key, context);
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    if (decision.imSwitch == FCITX_ENGINE_CORE_IM_ACTION_NEXT) {
        impl_->nextInputMethod(impl_->config, key, context);
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    // Main path: candidate navigation.
    if (decision.candidateConsume) {
        const auto list = context.inputPanel().candidateList();
        if (list) {
            const bool bulk = bulkCandidateCount(*list, impl_->config.scrollMode) >= 0;
            auto* pageable = list->toPageable();
            const auto selectCandidate = [&](std::uint32_t index) {
                candidateAt(*list, bulk, static_cast<int>(index)).select(&context);
            };
            switch (decision.candidateAction) {
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_SELECT_AND_CLEAR:
                selectCandidate(decision.candidateValue);
                (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_SET_OVERRIDE:
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_NEXT_AND_SET_OVERRIDE:
                if (pageable) {
                    pageable->next();
                }
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_PREV_AND_SET_OVERRIDE:
                if (pageable) {
                    pageable->prev();
                }
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            default:
                break;
            }
        }
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    // Forward the key to Fcitx.
    if (decision.clearOverride) {
        (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
    }
    context.keyEvent(event);
    const FcitxEngineCaretC caretC = toLedgerCaret(request.caret);
    (void)fcitx5_engine_core_set_caret(impl_->ledger.get(), &ledgerKey, &caretC);
    return impl_->collectResult(key, context, event.accepted());
}

RuntimeResult FcitxRuntime::selectCandidate(std::uint32_t targetProcessId,
                                            const FcitxCandidateSelectRequestC& request) {
    const auto found =
        std::find_if(impl_->contexts.begin(), impl_->contexts.end(), [&](const auto& item) {
            return item.first.processId == targetProcessId &&
                   item.first.contextId == request.metadata.contextId;
        });
    if (found == impl_->contexts.end()) {
        throw std::invalid_argument("stale candidate selection state");
    }
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(found->first);
    if (fcitx5_engine_core_ledger_select_candidate(
            impl_->ledger.get(), &ledgerKey, request.metadata.revision,
            request.metadata.compositionId, request.candidateId) != FCITX_ENGINE_CORE_OK) {
        throw std::invalid_argument("stale candidate selection state");
    }
    auto& context = *found->second;
    const auto candidateList = context.inputPanel().candidateList();
    const std::uint64_t encodedIndex = request.candidateId & 0xffU;
    if (!candidateList || encodedIndex == 0)
        throw std::invalid_argument("candidate selection is unavailable");
    if (encodedIndex == kPreviousPageCandidate || encodedIndex == kNextPageCandidate) {
        // The candidate window's page arrows: turn the list instead of choosing from it.
        auto* pageable = candidateList->toPageable();
        const bool forward = encodedIndex == kNextPageCandidate;
        if (!pageable || !(forward ? pageable->hasNext() : pageable->hasPrev()))
            throw std::invalid_argument("candidate page is unavailable");
        if (forward) {
            pageable->next();
        } else {
            pageable->prev();
        }
    } else {
        const std::size_t index = static_cast<std::size_t>(encodedIndex - 1U);
        // Indices are global when collectResult published the bulk list and
        // page-local otherwise; bulkCandidateCount decides both the same way.
        const int bulkCount = bulkCandidateCount(*candidateList, impl_->config.scrollMode);
        const int count = bulkCount >= 0 ? bulkCount : candidateList->size();
        if (index >= static_cast<std::size_t>(std::clamp(count, 0, kMaximumCandidateViews))) {
            throw std::invalid_argument("candidate selection index is invalid");
        }
        candidateAt(*candidateList, bulkCount >= 0, static_cast<int>(index)).select(&context);
    }
    (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
    RuntimeResult output = impl_->collectResult(found->first, context, true);
    output.ownerConnectionId = found->first.connectionId;
    // E5-3 (083): the pending snapshot store is Rust-owned; the flat
    // projection is marshaled without any serialization format crossing the
    // FFI edge. The record vector lives in this scope so the flat projection's
    // candidate pointers stay valid for the duration of the put call.
    std::vector<Fcitx5EngineSnapshotRecordC> flatRecords;
    const Fcitx5EngineSnapshotFlatC flat = toFlatC(flatRecords, output);
    (void)fcitx5_engine_core_snapshot_store_put_flat(impl_->ledger.get(), &ledgerKey,
                                                     output.revision, &flat);
    return output;
}

RuntimeResult FcitxRuntime::takePendingState(const ClientContextKey& key,
                                             const FcitxStateRequestC& request) {
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
    const auto* flat = fcitx5_engine_core_snapshot_store_take_flat(impl_->ledger.get(), &ledgerKey,
                                                                   request.metadata.revision);
    if (flat == nullptr)
        throw std::invalid_argument("pending state is unavailable");
    return fromFlatC(*flat);
}

std::vector<InputMethodInfo> FcitxRuntime::inputMethods() const {
    std::vector<InputMethodInfo> output;
    if (!impl_->instance)
        return output;
    const auto& manager = impl_->instance->inputMethodManager();
    const auto& group = manager.currentGroup();
    output.reserve(group.inputMethodList().size());
    for (const auto& item : group.inputMethodList()) {
        const auto* entry = manager.entry(item.name());
        if (!entry || entry->uniqueName() == "keyboard-us")
            continue;
        output.push_back(InputMethodInfo{entry->uniqueName(), entry->name(), entry->nativeName(),
                                         entry->uniqueName() == group.defaultInputMethod()});
    }
    return output;
}

InputMethodStatus FcitxRuntime::currentInputMethod() const {
    if (!impl_->instance)
        return {};
    return inputMethodStatusFor(*impl_->instance,
                                impl_->focused ? impl_->focused : impl_->warmupContext.get());
}

InputMethodStatus FcitxRuntime::inputMethodAction(const ClientContextKey& key, bool toggle) {
    if (!impl_->instance)
        return {};
    auto& context = impl_->contextFor(key);
    if (toggle) {
        impl_->toggleInputMethod(impl_->config, key, context);
        impl_->dispatchPendingEvents();
    }
    return inputMethodStatusFor(*impl_->instance, &context);
}

std::string FcitxRuntime::statusArea(const ClientContextKey& key, std::uint32_t activate) {
    if (!impl_->instance)
        return {};
    auto& context = impl_->contextFor(key);
    // A context's status area is filled while it has focus and cleared when
    // it loses it.
    if (impl_->focused != &context) {
        if (impl_->focused && impl_->focused->hasFocus())
            impl_->focused->focusOut();
        context.focusIn();
        impl_->focused = &context;
        impl_->dispatchPendingEvents();
    }
    if (activate != 0) {
        // Only an action this context offers may run: the pipe also admits
        // sandboxed apps, which must not reach other registered actions.
        const auto offered = statusAreaEntries(context, {});
        const bool listed =
            std::any_of(offered.begin(), offered.end(), [activate](const auto& entry) {
                return !entry.separator && entry.id == static_cast<int>(activate);
            });
        if (listed) {
            if (auto* action = impl_->instance->userInterfaceManager().lookupActionById(
                    static_cast<int>(activate))) {
                action->activate(&context);
                impl_->dispatchPendingEvents();
            }
        }
    }
    return statusAreaPayload(*impl_->instance, context, impl_->config.modeHint, impl_->safeMode);
}

std::filesystem::path FcitxRuntime::configDirectory() { return engineConfigPath().parent_path(); }

void FcitxRuntime::reloadConfigIfChanged() {
    if (!impl_->instance)
        return;
    const auto stamp = configStamp();
    if (!stamp || stamp == impl_->configReadStamp)
        return;
    EngineConfig next = readEngineConfig();
    impl_->dropUnavailableInputMethods(next);
    const bool groupChanged = next.enabled != impl_->config.enabled ||
                              next.defaultInputMethod != impl_->config.defaultInputMethod;
    const bool pageSizeChanged = next.candidatePageSize != impl_->config.candidatePageSize;
    EngineConfig previous = std::exchange(impl_->config, std::move(next));
    try {
        if (groupChanged)
            impl_->applyInputMethodGroup();
        if (pageSizeChanged)
            impl_->applyFcitxPageSize();
    } catch (...) {
        // Retry at the next heartbeat instead of keeping a half-applied file.
        impl_->config = std::move(previous);
        throw;
    }
    impl_->configReadStamp = stamp;
}

void FcitxRuntime::saveUserDataWhenIdle() {
    constexpr auto kQuietTime = std::chrono::seconds(10);
    if (!impl_->instance || !impl_->userDataUnsaved ||
        std::chrono::steady_clock::now() - impl_->lastCommit < kQuietTime)
        return;
    impl_->userDataUnsaved = false;
    impl_->instance->save();
}

void FcitxRuntime::releaseIdleInputMethods() {
    if (impl_->instance)
        impl_->releaseIdleInputMethods();
}

void FcitxRuntime::setInputMethodIdleTime(std::chrono::milliseconds time) {
    impl_->inputMethodIdleTime = time;
}

std::optional<std::string> FcitxRuntime::configGet(std::string_view uri) {
    if (!impl_->instance)
        return std::nullopt;
    return fcitxConfigGet(*impl_->instance, uri);
}

bool FcitxRuntime::configSet(std::string_view uri, std::string_view value) {
    if (!impl_->instance)
        return false;
    const bool saved = fcitxConfigSet(*impl_->instance, uri, value);
    // Reloading the global configuration resets the page size that
    // config.toml overrides.
    impl_->applyFcitxPageSize();
    impl_->dispatchPendingEvents();
    return saved;
}

bool FcitxRuntime::setDefaultInputMethod(std::string_view id) {
    if (!impl_->instance || id.empty() || id == "keyboard-us")
        return false;
    auto& manager = impl_->instance->inputMethodManager();
    InputMethodGroup group = manager.currentGroup();
    if (!manager.entry(std::string(id)))
        return false;
    auto& items = group.inputMethodList();
    const bool present = std::any_of(items.begin(), items.end(),
                                     [&](const auto& item) { return item.name() == id; });
    if (!present)
        items.emplace_back(std::string(id));
    const auto keyboard = std::find_if(
        items.begin(), items.end(), [](const auto& item) { return item.name() == "keyboard-us"; });
    if (!manager.entry("keyboard-us"))
        return false;
    if (keyboard == items.end())
        items.insert(items.begin(), InputMethodGroupItem("keyboard-us"));
    else if (keyboard != items.begin())
        std::rotate(items.begin(), keyboard, std::next(keyboard));
    group.setDefaultInputMethod(std::string(id));
    manager.setGroup(std::move(group));
    manager.save();
    return manager.currentGroup().defaultInputMethod() == id;
}

void FcitxRuntime::forgetConnection(std::uint64_t connectionId) {
    for (auto iterator = impl_->contexts.begin(); iterator != impl_->contexts.end();) {
        if (iterator->first.connectionId == connectionId) {
            iterator = impl_->eraseContext(iterator);
        } else {
            ++iterator;
        }
    }
}

} // namespace fcitx::windows::engine
