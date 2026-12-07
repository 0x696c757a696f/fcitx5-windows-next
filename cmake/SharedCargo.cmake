# Detects huacnlee/cargo (https://huacnlee.github.io/cargo/), the Cargo fork
# that tools/prepare-rust.ps1 installs for local builds.
#
# The fork keeps intermediate build units in CARGO_HOME/targets, shared by
# every worktree of the repository and trimmed automatically, and always
# writes final artifacts to <workspace>/target. It ignores CARGO_TARGET_DIR
# (with a warning), so callers must look for artifacts in <workspace>/target
# and leave CARGO_TARGET_DIR unset.
#
# The check reads the executable instead of running it: rustup proxies need
# RUSTUP_HOME and a resolvable toolchain before they answer `cargo -V`.
function(fcitx_detect_shared_cargo cargo_executable out_var)
  set(_is_fork OFF)
  if(cargo_executable AND EXISTS "${cargo_executable}")
    file(STRINGS "${cargo_executable}" _marker REGEX "huacnlee/cargo" LIMIT_COUNT 1)
    if(_marker)
      set(_is_fork ON)
    endif()
  endif()
  set(${out_var} ${_is_fork} PARENT_SCOPE)
endfunction()

# Environment entries (for `cmake -E env`) that every cargo call needs with
# the fork: CARGO_TARGET_DIR unset (the fork warns on each call otherwise),
# self-update off (it would replace the pinned binary), and RUSTC pointing at
# the pinned toolchain, because unlike the rustup proxy the fork does not put
# the toolchain on PATH.
function(fcitx_shared_cargo_env rustup_home repository_root out_var)
  set(_env "--unset=CARGO_TARGET_DIR" "CARGO_FORK_AUTO_UPDATE=0")
  file(STRINGS "${repository_root}/rust-toolchain.toml" _channel
       REGEX "^channel *= *\"[^\"]+\"" LIMIT_COUNT 1)
  string(REGEX REPLACE "^channel *= *\"([^\"]+)\".*" "\\1" _channel "${_channel}")
  set(_rustc "${rustup_home}/toolchains/${_channel}-x86_64-pc-windows-msvc/bin/rustc.exe")
  if(_channel AND EXISTS "${_rustc}")
    list(APPEND _env "RUSTC=${_rustc}")
  endif()
  set(${out_var} "${_env}" PARENT_SCOPE)
endfunction()
