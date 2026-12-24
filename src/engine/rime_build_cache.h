#pragma once

namespace fcitx::windows::engine {

// Removes dictionaries that Rime compiled into the user's profile although the
// package carries them compiled and no longer has their source. Rime prefers
// the profile, so an old copy would hide the word list of every later version.
// Call before Rime loads.
void removeOutdatedRimeDictionaries();

} // namespace fcitx::windows::engine
