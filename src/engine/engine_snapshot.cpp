#include "engine_snapshot.h"

#include <string>
#include <utility>

namespace fcitx::windows::engine {

namespace {

Fcitx5EngineSnapshotRecordC toRecordC(const CandidateView& candidate) noexcept {
    const auto label = reinterpret_cast<const std::uint8_t*>(candidate.labelUtf8.data());
    const auto text = reinterpret_cast<const std::uint8_t*>(candidate.textUtf8.data());
    const auto comment = reinterpret_cast<const std::uint8_t*>(candidate.commentUtf8.data());
    return Fcitx5EngineSnapshotRecordC{
        candidate.id,
        label,
        candidate.labelUtf8.size(),
        text,
        candidate.textUtf8.size(),
        comment,
        candidate.commentUtf8.size(),
    };
}

} // namespace

Fcitx5EngineSnapshotFlatC toFlatC(std::vector<Fcitx5EngineSnapshotRecordC>& records,
                                  const RuntimeResult& result) noexcept {
    records.clear();
    records.reserve(result.candidates.size());
    for (const auto& candidate : result.candidates) {
        records.push_back(toRecordC(candidate));
    }
    const auto view = [](const std::string& text) {
        return std::pair<const std::uint8_t*, std::size_t>{
            reinterpret_cast<const std::uint8_t*>(text.data()), text.size()};
    };
    const auto commit = view(result.commitUtf8);
    const auto preedit = view(result.preeditUtf8);
    const auto contentLocale = view(result.contentLocaleUtf8);
    return Fcitx5EngineSnapshotFlatC{
        result.handled ? std::uint8_t{1U} : std::uint8_t{0U},
        result.preeditCaretUtf8,
        result.compositionId,
        result.revision,
        result.selectedCandidate,
        result.candidatePage,
        result.candidateTotal,
        result.candidateVisibility,
        result.candidatePageSize,
        result.candidateBulk ? std::uint8_t{1U} : std::uint8_t{0U},
        result.candidateEnd ? std::uint8_t{1U} : std::uint8_t{0U},
        result.deleteSurroundingText ? std::uint8_t{1U} : std::uint8_t{0U},
        result.deleteSurroundingOffset,
        result.deleteSurroundingSize,
        result.forwardKey ? std::uint8_t{1U} : std::uint8_t{0U},
        result.forwardKeySym,
        result.forwardKeyStates,
        result.forwardKeyCode,
        result.forwardKeyRelease ? std::uint8_t{1U} : std::uint8_t{0U},
        result.caret.valid ? std::uint8_t{1U} : std::uint8_t{0U},
        result.caret.left,
        result.caret.top,
        result.caret.right,
        result.caret.bottom,
        result.caret.dpi,
        result.popupAllowed ? std::uint8_t{1U} : std::uint8_t{0U},
        commit.first,
        commit.second,
        preedit.first,
        preedit.second,
        contentLocale.first,
        contentLocale.second,
        records.data(),
        records.size(),
    };
}

RuntimeResult fromFlatC(const Fcitx5EngineSnapshotFlatC& flat) {
    RuntimeResult output;
    output.handled = flat.handled != 0;
    output.commitUtf8.assign(reinterpret_cast<const char*>(flat.commit), flat.commitLen);
    output.preeditUtf8.assign(reinterpret_cast<const char*>(flat.preedit), flat.preeditLen);
    output.preeditCaretUtf8 = flat.preeditCaretUtf8;
    output.compositionId = flat.compositionId;
    output.revision = flat.revision;
    output.selectedCandidate = flat.selectedCandidate;
    output.candidatePage = flat.candidatePage;
    output.candidateTotal = flat.candidateTotal;
    output.candidateVisibility = flat.candidateVisibility;
    output.candidatePageSize = flat.candidatePageSize;
    output.candidateBulk = flat.candidateBulk != 0;
    output.candidateEnd = flat.candidateEnd != 0;
    output.deleteSurroundingText = flat.deleteSurroundingText != 0;
    output.deleteSurroundingOffset = flat.deleteSurroundingOffset;
    output.deleteSurroundingSize = flat.deleteSurroundingSize;
    output.forwardKey = flat.forwardKey != 0;
    output.forwardKeySym = flat.forwardKeySym;
    output.forwardKeyStates = flat.forwardKeyStates;
    output.forwardKeyCode = flat.forwardKeyCode;
    output.forwardKeyRelease = flat.forwardKeyRelease != 0;
    output.caret = FcitxCaretRectC{flat.caretValid != 0, flat.caretLeft,   flat.caretTop,
                                   flat.caretRight,      flat.caretBottom, flat.caretDpi};
    output.popupAllowed = flat.popupAllowed != 0;
    output.contentLocaleUtf8.assign(reinterpret_cast<const char*>(flat.contentLocale),
                                    flat.contentLocaleLen);
    output.candidates.reserve(flat.candidateCount);
    for (std::size_t index = 0; index < flat.candidateCount; ++index) {
        const auto& record = flat.candidates[index];
        const auto view = [](const std::uint8_t* data, std::size_t length) {
            if (length == 0)
                return std::string{};
            return std::string(reinterpret_cast<const char*>(data), length);
        };
        output.candidates.push_back(CandidateView{record.id, view(record.label, record.labelLen),
                                                  view(record.text, record.textLen),
                                                  view(record.comment, record.commentLen)});
    }
    return output;
}

// E5-1: snapshot/status canonicalization is Rust-owned. The adapter maps the
// Rust content-locale code back to the display string and fetches the
// canonical short label through the C ABI.
std::string contentLocaleToString(int locale) {
    switch (locale) {
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_ZH_CN:
        return "zh-CN";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_JA_JP:
        return "ja-JP";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_KO_KR:
        return "ko-KR";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_EN_US:
        return "en-US";
    default:
        return {};
    }
}

} // namespace fcitx::windows::engine
