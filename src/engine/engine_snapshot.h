#pragma once

#include "engine_core_ffi.h"
#include "fcitx_runtime.h"

#include <string>
#include <vector>

namespace fcitx::windows::engine {

// Flat ABI projection of RuntimeResult. The Rust ledger owns the
// authoritative snapshot form; no serialization format crosses the FFI edge
// (the previous hand-rolled C++ blob codec was deleted).
//
// The result points into `result` and `records`, which must outlive it.
Fcitx5EngineSnapshotFlatC toFlatC(std::vector<Fcitx5EngineSnapshotRecordC>& records,
                                  const RuntimeResult& result) noexcept;
RuntimeResult fromFlatC(const Fcitx5EngineSnapshotFlatC& flat);

// The language tag for a Rust content locale code; empty when it has none.
std::string contentLocaleToString(int locale);

} // namespace fcitx::windows::engine
