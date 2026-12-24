cmake_minimum_required(VERSION 3.29)

project(
  fcitx5-windows-next
  VERSION 0.1.0
  DESCRIPTION "Native Fcitx5 platform frontend for Windows"
  LANGUAGES C CXX)

if(POLICY CMP0141)
  cmake_policy(SET CMP0141 NEW)
endif()
set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT
    "$<$<CONFIG:Debug,RelWithDebInfo>:Embedded>")
set(CMAKE_CXX_SCAN_FOR_MODULES OFF)

include(CTest)

set(FCITX_WTL_INCLUDE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/wtl-10.1.0/lib/native/include"
    CACHE PATH "Path to the pinned WTL 10.1.0 headers")
if(NOT EXISTS "${FCITX_WTL_INCLUDE_DIR}/atlapp.h")
  message(FATAL_ERROR
          "Pinned WTL headers are missing. Run tools/prepare-wtl.ps1.")
endif()

set(FCITX_NLOHMANN_JSON_INCLUDE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/nlohmann-json-3.12.0"
    CACHE PATH "Path to the pinned nlohmann/json 3.12.0 header")
if(NOT EXISTS "${FCITX_NLOHMANN_JSON_INCLUDE_DIR}/nlohmann/json.hpp")
  message(FATAL_ERROR
          "Pinned nlohmann/json header is missing. Run tools/prepare-package-dependencies.ps1.")
endif()

set(FCITX_MINIZ_SOURCE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/miniz-3.1.2"
    CACHE PATH "Path to the pinned miniz 3.1.2 sources")
if(NOT EXISTS "${FCITX_MINIZ_SOURCE_DIR}/miniz.c" OR
   NOT EXISTS "${FCITX_MINIZ_SOURCE_DIR}/miniz.h")
  message(FATAL_ERROR
          "Pinned miniz sources are missing. Run tools/prepare-package-dependencies.ps1.")
endif()

set(FCITX_TOMLPLUSPLUS_INCLUDE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/third_party/tomlplusplus/include"
    CACHE PATH "Path to the pinned tomlplusplus headers")

set(FCITX_MLDSA_NATIVE_SOURCE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/mldsa-native-2.0.0/mldsa-native-2.0.0"
    CACHE PATH "Path to the pinned mldsa-native 2.0.0 sources")
if(NOT EXISTS "${FCITX_MLDSA_NATIVE_SOURCE_DIR}/mldsa/mldsa_native.c" OR
   NOT EXISTS "${FCITX_MLDSA_NATIVE_SOURCE_DIR}/mldsa/mldsa_native.h")
  message(FATAL_ERROR
          "Pinned mldsa-native sources are missing. Run tools/prepare-package-dependencies.ps1.")
endif()

set(FCITX_BLAKE3_SOURCE_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/blake3-1.8.7/BLAKE3-1.8.7/c"
    CACHE PATH "Path to the pinned BLAKE3 1.8.7 C sources")
if(NOT EXISTS "${FCITX_BLAKE3_SOURCE_DIR}/blake3.c" OR
   NOT EXISTS "${FCITX_BLAKE3_SOURCE_DIR}/blake3.h")
  message(FATAL_ERROR
          "Pinned BLAKE3 sources are missing. Run tools/prepare-package-dependencies.ps1.")
endif()

option(FCITX_WARNINGS_AS_ERRORS "Treat project warnings as errors" ON)
option(FCITX_ENABLE_MSVC_ANALYZE "Run MSVC static analysis" OFF)
option(FCITX_BUILD_BENCHMARKS "Build repeatable microbenchmarks" ON)
option(FCITX_BUILD_FUZZERS "Build security-boundary fuzz harnesses" ON)
option(FCITX_DEVELOPMENT_PEER_EXCEPTION
       "Allow explicitly marked same-user/session peers in development builds" OFF)
set(FCITX_TARGET_ARCH
    ""
    CACHE STRING "Windows target architecture: x64, x86, or arm64")
set_property(CACHE FCITX_TARGET_ARCH PROPERTY STRINGS "" x64 x86 arm64)
set(FCITX_EFFECTIVE_TARGET_ARCH "${FCITX_TARGET_ARCH}")
if(NOT FCITX_EFFECTIVE_TARGET_ARCH)
  set(FCITX_CMAKE_PLATFORM "${CMAKE_VS_PLATFORM_NAME}")
  if(NOT FCITX_CMAKE_PLATFORM)
    set(FCITX_CMAKE_PLATFORM "${CMAKE_GENERATOR_PLATFORM}")
  endif()
  if(FCITX_CMAKE_PLATFORM MATCHES "^[Ww]in32$" OR CMAKE_SIZEOF_VOID_P EQUAL 4)
    set(FCITX_EFFECTIVE_TARGET_ARCH "x86")
  elseif(FCITX_CMAKE_PLATFORM MATCHES "^[Aa][Rr][Mm]64$" OR
         CMAKE_SYSTEM_PROCESSOR MATCHES "^(ARM64|AARCH64|arm64|aarch64)$")
    set(FCITX_EFFECTIVE_TARGET_ARCH "arm64")
  else()
    set(FCITX_EFFECTIVE_TARGET_ARCH "x64")
  endif()
endif()
message(STATUS "Fcitx Windows target architecture: ${FCITX_EFFECTIVE_TARGET_ARCH}")
if(FCITX_EFFECTIVE_TARGET_ARCH STREQUAL "x86")
  set(FCITX_RUST_TARGET "i686-pc-windows-msvc")
elseif(FCITX_EFFECTIVE_TARGET_ARCH STREQUAL "arm64")
  set(FCITX_RUST_TARGET "aarch64-pc-windows-msvc")
else()
  set(FCITX_RUST_TARGET "x86_64-pc-windows-msvc")
endif()

set(FCITX_COMPILER_IS_CLANG_CL OFF)
set(FCITX_COMPILER_IS_MSVC_CL OFF)
if(MSVC AND CMAKE_CXX_COMPILER_ID STREQUAL "Clang")
  set(FCITX_COMPILER_IS_CLANG_CL ON)
  message(STATUS "Default Windows toolchain: clang-cl / Ninja / lld-link")
elseif(MSVC AND CMAKE_CXX_COMPILER_ID STREQUAL "MSVC")
  set(FCITX_COMPILER_IS_MSVC_CL ON)
  message(STATUS "Windows toolchain: MSVC cl.exe compatibility path")
endif()

find_program(
  FCITX_CARGO_EXECUTABLE cargo
  PATHS "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/rust/cargo-home/bin"
  NO_DEFAULT_PATH)
find_program(FCITX_CARGO_EXECUTABLE cargo REQUIRED)
find_program(
  FCITX_SCCACHE_EXECUTABLE sccache
  PATHS
    "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/fast/sccache-0.21.0/sccache-v0.21.0-x86_64-pc-windows-msvc"
  NO_DEFAULT_PATH)
find_program(FCITX_SCCACHE_EXECUTABLE sccache)
find_program(FCITX_PWSH_EXECUTABLE pwsh powershell REQUIRED)
file(TO_CMAKE_PATH "${FCITX_PWSH_EXECUTABLE}" FCITX_PWSH_COMMAND)
set(FCITX_RUSTUP_HOME "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/rust/rustup-home" CACHE PATH
    "Pinned Rustup home")
set(FCITX_CARGO_HOME "${CMAKE_CURRENT_SOURCE_DIR}/out/toolchains/rust/cargo-home" CACHE PATH
    "Pinned Cargo home")
include("${CMAKE_CURRENT_SOURCE_DIR}/cmake/SharedCargo.cmake")
fcitx_detect_shared_cargo("${FCITX_CARGO_EXECUTABLE}" FCITX_CARGO_IS_SHARED_FORK)
if(FCITX_CARGO_IS_SHARED_FORK)
  # huacnlee/cargo always writes final artifacts to <workspace>/target.
  set(FCITX_CARGO_TARGET_DIR "${CMAKE_CURRENT_SOURCE_DIR}/target" CACHE PATH
      "Worktree-local Cargo target directory" FORCE)
  message(STATUS "Cargo: huacnlee/cargo (shared build directory, artifacts in ./target)")
else()
  if(DEFINED ENV{FCITX_CARGO_TARGET_DIR} AND NOT "$ENV{FCITX_CARGO_TARGET_DIR}" STREQUAL "")
    set(_fcitx_default_cargo_target_dir "$ENV{FCITX_CARGO_TARGET_DIR}")
  else()
    set(_fcitx_default_cargo_target_dir "${CMAKE_CURRENT_SOURCE_DIR}/out/cargo-target")
  endif()
  if(FCITX_CARGO_TARGET_DIR STREQUAL "${CMAKE_CURRENT_SOURCE_DIR}/target")
    # Left behind by an earlier configure with huacnlee/cargo.
    set(FCITX_CARGO_TARGET_DIR "${_fcitx_default_cargo_target_dir}" CACHE PATH
        "Worktree-local Cargo target directory" FORCE)
  endif()
  set(FCITX_CARGO_TARGET_DIR "${_fcitx_default_cargo_target_dir}" CACHE PATH
      "Worktree-local Cargo target directory")
  unset(_fcitx_default_cargo_target_dir)
endif()
set(FCITX_RUST_BUILD_ENV)
if("$ENV{GITHUB_ACTIONS}" STREQUAL "true" AND
   NOT "$ENV{ACTIONS_RUNTIME_TOKEN}" STREQUAL "" AND
   (NOT "$ENV{ACTIONS_CACHE_URL}" STREQUAL "" OR
    NOT "$ENV{ACTIONS_RESULTS_URL}" STREQUAL ""))
  list(APPEND FCITX_RUST_BUILD_ENV "SCCACHE_GHA_ENABLED=true")
elseif(NOT "$ENV{SCCACHE_DIR}" STREQUAL "")
  list(APPEND FCITX_RUST_BUILD_ENV "--unset=SCCACHE_GHA_ENABLED")
else()
  list(APPEND FCITX_RUST_BUILD_ENV "--unset=SCCACHE_GHA_ENABLED")
endif()
list(APPEND FCITX_RUST_BUILD_ENV
     "RUSTUP_HOME=${FCITX_RUSTUP_HOME}"
     "CARGO_HOME=${FCITX_CARGO_HOME}")
if(FCITX_CARGO_IS_SHARED_FORK)
  # The helper scripts fall back to <repo>/target when CARGO_TARGET_DIR is unset.
  fcitx_shared_cargo_env("${FCITX_RUSTUP_HOME}" "${CMAKE_CURRENT_SOURCE_DIR}" _fcitx_shared_cargo_env)
  list(APPEND FCITX_RUST_BUILD_ENV ${_fcitx_shared_cargo_env})
  unset(_fcitx_shared_cargo_env)
else()
  list(APPEND FCITX_RUST_BUILD_ENV "CARGO_TARGET_DIR=${FCITX_CARGO_TARGET_DIR}")
endif()
if(NOT "$ENV{RUSTC_WRAPPER}" STREQUAL "")
  list(APPEND FCITX_RUST_BUILD_ENV "RUSTC_WRAPPER=$ENV{RUSTC_WRAPPER}")
elseif(FCITX_SCCACHE_EXECUTABLE)
  list(APPEND FCITX_RUST_BUILD_ENV "RUSTC_WRAPPER=${FCITX_SCCACHE_EXECUTABLE}")
endif()
if(NOT "$ENV{SCCACHE_DIR}" STREQUAL "")
  list(APPEND FCITX_RUST_BUILD_ENV "SCCACHE_DIR=$ENV{SCCACHE_DIR}")
endif()
set(FCITX_RELEASE_CHANNEL "stable" CACHE STRING "Release identity: stable, beta, or nightly")
set_property(CACHE FCITX_RELEASE_CHANNEL PROPERTY STRINGS stable beta nightly)
if(FCITX_RELEASE_CHANNEL STREQUAL "stable")
  set(FCITX_RELEASE_CHANNEL_INDEX 0)
  set(FCITX_RELEASE_DATA_DIRECTORY "Fcitx5")
elseif(FCITX_RELEASE_CHANNEL STREQUAL "beta")
  set(FCITX_RELEASE_CHANNEL_INDEX 1)
  set(FCITX_RELEASE_DATA_DIRECTORY "Fcitx5-Beta")
elseif(FCITX_RELEASE_CHANNEL STREQUAL "nightly")
  set(FCITX_RELEASE_CHANNEL_INDEX 2)
  set(FCITX_RELEASE_DATA_DIRECTORY "Fcitx5-Nightly")
else()
  message(FATAL_ERROR "FCITX_RELEASE_CHANNEL must be stable, beta, or nightly")
endif()

# The version every binary reports. Package builds pass the release version, so
# Control reads the plugin repository published with its own release instead of
# the one of the project() placeholder version.
set(FCITX_PRODUCT_VERSION "${PROJECT_VERSION}" CACHE STRING
    "Release version baked into every binary")
if(NOT FCITX_PRODUCT_VERSION MATCHES "^[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9A-Za-z.]+)?$")
  message(FATAL_ERROR "FCITX_PRODUCT_VERSION must look like 1.2.3 or 1.2.3-beta.1")
endif()
list(APPEND FCITX_RUST_BUILD_ENV
     "FCITX_WINDOWS_VERSION=${FCITX_PRODUCT_VERSION}"
     "FCITX_RELEASE_CHANNEL_NAME=${FCITX_RELEASE_CHANNEL}")

list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/cmake")
include(CompilerOptions)

set(FCITX_APP_RESOURCE_FILES
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/app.rc"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/resource.h"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/icons/fcitx5.ico"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/build-support/windows_resource.rs")

configure_file(
  cmake/version.h.in
  "${CMAKE_CURRENT_BINARY_DIR}/generated/fcitx5_windows/version.h"
  @ONLY)
configure_file(
  cmake/release_identity.h.in
  "${CMAKE_CURRENT_BINARY_DIR}/generated/fcitx5_windows/release_identity.h"
  @ONLY)

add_library(fcitx5_release_identity INTERFACE)
add_library(fcitx5::release_identity ALIAS fcitx5_release_identity)
target_include_directories(
  fcitx5_release_identity
  INTERFACE "$<BUILD_INTERFACE:${CMAKE_CURRENT_BINARY_DIR}/generated>")

# The Rust libraries linked into the C++ programs follow the configuration:
# the engine runs their code on every key, and unoptimized it costs several
# times more.
set(FCITX_RUST_STATICLIB_DIRECTORY "$<IF:$<CONFIG:Debug>,debug,release>")
set(FCITX_RUST_STATICLIB_PROFILE "$<IF:$<CONFIG:Debug>,dev,release>")
set(FCITX_RUST_WINDOWS_COMMON_STATICLIB
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/${FCITX_RUST_STATICLIB_DIRECTORY}/fcitx5_windows_common_core.lib")
add_custom_command(
  OUTPUT "${FCITX_RUST_WINDOWS_COMMON_STATICLIB}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-windows-common-core --lib --target
    "${FCITX_RUST_TARGET}" --profile "${FCITX_RUST_STATICLIB_PROFILE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/abi_types.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/file_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/process_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/system_appearance.rs"
    # Rebuild when the configured version or channel changes.
    "${CMAKE_CURRENT_BINARY_DIR}/generated/fcitx5_windows/version.h"
    "${CMAKE_CURRENT_BINARY_DIR}/generated/fcitx5_windows/release_identity.h"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-windows-common-core staticlib")
add_custom_target(fcitx5_windows_common_rustlib
                  DEPENDS "${FCITX_RUST_WINDOWS_COMMON_STATICLIB}")
add_library(fcitx5_windows_common STATIC IMPORTED GLOBAL)
add_library(fcitx5::windows_common ALIAS fcitx5_windows_common)
set_target_properties(
  fcitx5_windows_common
  PROPERTIES IMPORTED_LOCATION
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/release/fcitx5_windows_common_core.lib"
             IMPORTED_LOCATION_DEBUG
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5_windows_common_core.lib")
add_dependencies(fcitx5_windows_common fcitx5_windows_common_rustlib)
target_include_directories(
  fcitx5_windows_common
  INTERFACE "$<BUILD_INTERFACE:${CMAKE_CURRENT_BINARY_DIR}/generated>")
target_link_libraries(fcitx5_windows_common INTERFACE ws2_32 userenv ntdll synchronization bcrypt advapi32 shell32 ole32 gdi32)

set(FCITX_RUST_LAUNCHER_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5-launcher.exe")
set(FCITX_LAUNCHER_OUTPUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>")
set(FCITX_LAUNCHER_SHIPPING_EXE "${FCITX_LAUNCHER_OUTPUT_DIR}/fcitx5-launcher.exe")
add_custom_target(
  fcitx5_launcher ALL
  BYPRODUCTS "${FCITX_LAUNCHER_SHIPPING_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_RELEASE_DATA_DIRECTORY=${FCITX_RELEASE_DATA_DIRECTORY}"
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-launcher-core --bin
    fcitx5-launcher --target "${FCITX_RUST_TARGET}" --profile
    "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${FCITX_LAUNCHER_OUTPUT_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${FCITX_RUST_LAUNCHER_EXE}" "${FCITX_LAUNCHER_SHIPPING_EXE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/build.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/src/snapshot.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/src/machine.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/src/processes.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/launcher-core/src/main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/build-support/windows_resource.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/launcher.rc"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/resource.h"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/icons/fcitx5.ico"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/icons/fcitx5-paused.ico"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/icons/fcitx5-error.ico"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-launcher.exe")

set(FCITX_RUST_CONFIG_CORE_STATICLIB
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/${FCITX_RUST_STATICLIB_DIRECTORY}/fcitx5_config_core.lib")
add_custom_command(
  OUTPUT "${FCITX_RUST_CONFIG_CORE_STATICLIB}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-config-core --lib --target
    "${FCITX_RUST_TARGET}" --profile "${FCITX_RUST_STATICLIB_PROFILE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/config_core.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/settings.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/commands.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/file_store.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/overrides.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/validation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/config_snapshot_abi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/lib.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-config-core staticlib")
add_custom_target(fcitx5_config_core_rustlib
                  DEPENDS "${FCITX_RUST_CONFIG_CORE_STATICLIB}")
add_library(fcitx5_config_core_rust STATIC IMPORTED GLOBAL)
set_target_properties(
  fcitx5_config_core_rust
  PROPERTIES IMPORTED_LOCATION
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/release/fcitx5_config_core.lib"
             IMPORTED_LOCATION_DEBUG
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5_config_core.lib")
add_dependencies(fcitx5_config_core_rust fcitx5_config_core_rustlib)
target_link_libraries(fcitx5_config_core_rust
                      INTERFACE advapi32 bcrypt ntdll userenv ws2_32 synchronization)

set(FCITX_RUST_PROTOCOL_CORE_STATICLIB
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/${FCITX_RUST_STATICLIB_DIRECTORY}/fcitx5_protocol_core.lib")
add_custom_command(
  OUTPUT "${FCITX_RUST_PROTOCOL_CORE_STATICLIB}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-protocol-core --lib --target
    "${FCITX_RUST_TARGET}" --profile "${FCITX_RUST_STATICLIB_PROFILE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/capi/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/capi/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/capi_tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/tests/control.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-protocol-core staticlib")
add_custom_target(fcitx5_protocol_core_rustlib
                  DEPENDS "${FCITX_RUST_PROTOCOL_CORE_STATICLIB}")
add_library(fcitx5_protocol_core_rust STATIC IMPORTED GLOBAL)
set_target_properties(
  fcitx5_protocol_core_rust
  PROPERTIES IMPORTED_LOCATION
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/release/fcitx5_protocol_core.lib"
             IMPORTED_LOCATION_DEBUG
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5_protocol_core.lib")
add_dependencies(fcitx5_protocol_core_rust fcitx5_protocol_core_rustlib)
target_link_libraries(fcitx5_protocol_core_rust INTERFACE ws2_32 userenv ntdll synchronization)

# E2 side-by-side: Engine context/composition/revision ledger is Rust
# authoritative in `fcitx5-engine-core`; `src/engine/fcitx_runtime.cpp` is not
# cut over yet (see docs/engine-boundary.md migration order).
set(FCITX_RUST_ENGINE_CORE_STATICLIB
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/${FCITX_RUST_STATICLIB_DIRECTORY}/fcitx5_engine_core.lib")
add_custom_command(
  OUTPUT "${FCITX_RUST_ENGINE_CORE_STATICLIB}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-engine-core --lib --target
    "${FCITX_RUST_TARGET}" --profile "${FCITX_RUST_STATICLIB_PROFILE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi/session.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi/decisions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi/context_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi_tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/capi_tests/session_and_snapshot.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/tests/navigation_tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/tests/handle_tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/engine-core/src/tests/snapshot_tests.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-engine-core staticlib")
add_custom_target(fcitx5_engine_core_rustlib
                  DEPENDS "${FCITX_RUST_ENGINE_CORE_STATICLIB}")
add_library(fcitx5_engine_core_rust STATIC IMPORTED GLOBAL)
set_target_properties(
  fcitx5_engine_core_rust
  PROPERTIES IMPORTED_LOCATION
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/release/fcitx5_engine_core.lib"
             IMPORTED_LOCATION_DEBUG
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5_engine_core.lib")
add_dependencies(fcitx5_engine_core_rust fcitx5_engine_core_rustlib)
target_link_libraries(fcitx5_engine_core_rust INTERFACE ws2_32 userenv ntdll synchronization)

set(FCITX_RUST_TSF_DLL
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5_tsf.dll")
add_custom_target(
  fcitx5_tsf_rustdll
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-tsf --lib --target
    "${FCITX_RUST_TARGET}" --profile "$<IF:$<CONFIG:Debug>,dev,release>"
  BYPRODUCTS "${FCITX_RUST_TSF_DLL}"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-tsf DLL")

add_library(
  fcitx5_platform STATIC
  src/platform/runtime_identity.cpp
  src/platform/pipe_security.cpp)
add_library(fcitx5::platform ALIAS fcitx5_platform)
target_compile_features(fcitx5_platform PUBLIC cxx_std_20)
target_include_directories(fcitx5_platform PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/src/platform")
target_link_libraries(fcitx5_platform PUBLIC fcitx5::release_identity fcitx5::windows_common
                                            advapi32 user32)
fcitx_apply_project_options(fcitx5_platform)

add_library(fcitx5_ipc_client STATIC src/ipc/peer_verification.cpp)
add_library(fcitx5::ipc_client ALIAS fcitx5_ipc_client)
target_compile_features(fcitx5_ipc_client PUBLIC cxx_std_20)
target_include_directories(fcitx5_ipc_client PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/src/ipc")
# The Rust `fcitx5-protocol-core` C ABI is the wire codec. Consumers that only
# include peer_verification.h still need the flat `protocol_ffi.h` header and the
# imported codec library, so both are exposed PUBLIC here after the C++ DTO
# bridge was deleted.
target_include_directories(fcitx5_ipc_client PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/protocol")
target_link_libraries(fcitx5_ipc_client PUBLIC fcitx5_protocol_core_rust fcitx5::platform)
if(FCITX_DEVELOPMENT_PEER_EXCEPTION)
  target_compile_definitions(fcitx5_ipc_client PRIVATE FCITX_DEVELOPMENT_PEER_EXCEPTION=1)
endif()
fcitx_apply_project_options(fcitx5_ipc_client)

set(FCITX_RUST_MOCK_ENGINE_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5-mock-engine.exe")
set(FCITX_MOCK_ENGINE_OUTPUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>")
set(FCITX_MOCK_ENGINE_EXE "${FCITX_MOCK_ENGINE_OUTPUT_DIR}/fcitx5-mock-engine.exe")
add_custom_target(
  fcitx5_mock_engine ALL
  BYPRODUCTS "${FCITX_MOCK_ENGINE_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-mock-engine-core --bin
    fcitx5-mock-engine --target "${FCITX_RUST_TARGET}" --profile
    "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${FCITX_MOCK_ENGINE_OUTPUT_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${FCITX_RUST_MOCK_ENGINE_EXE}" "${FCITX_MOCK_ENGINE_EXE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/mock-engine-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/mock-engine-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/mock-engine-core/src/main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/abi_types.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/file_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/process_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/system_appearance.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-mock-engine.exe fixture")

# Rust real-Fcitx engine E2E harness (replaces the deleted C++
# fcitx5_engine_integration_test). Built on demand by tools/test-fcitx.ps1,
# which passes the staged real fcitx5-engine.exe path.
set(FCITX_RUST_ENGINE_E2E_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/engine_e2e.exe")
set(FCITX_ENGINE_E2E_OUTPUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>")
set(FCITX_ENGINE_E2E_EXE "${FCITX_ENGINE_E2E_OUTPUT_DIR}/engine_e2e.exe")
add_custom_target(
  fcitx5_engine_e2e
  BYPRODUCTS "${FCITX_ENGINE_E2E_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-ipc-client --bin
    engine_e2e --target "${FCITX_RUST_TARGET}" --profile
    "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${FCITX_ENGINE_E2E_OUTPUT_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${FCITX_RUST_ENGINE_E2E_EXE}" "${FCITX_ENGINE_E2E_EXE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/bin/engine_e2e.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/bin/engine_e2e/process.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/bin/engine_e2e/rime.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/bin/engine_e2e/typing.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/ipc-client/src/bin/engine_e2e/profiles.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/abi_types.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/file_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/process_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/system_appearance.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-engine-e2e harness")

set(FCITX_RUST_CONTROL_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5-control.exe")
set(FCITX_CONTROL_OUTPUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>")
set(FCITX_CONTROL_EXE "${FCITX_CONTROL_OUTPUT_DIR}/fcitx5-control.exe")
add_custom_target(
  fcitx5_control ALL
  BYPRODUCTS "${FCITX_CONTROL_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-control-core --bin
    fcitx5-control --target "${FCITX_RUST_TARGET}" --profile
    "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${FCITX_CONTROL_OUTPUT_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${FCITX_RUST_CONTROL_EXE}" "${FCITX_CONTROL_EXE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/packages.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/startup.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/themes.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/report_json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/theme_files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/main.rs"
    ${FCITX_APP_RESOURCE_FILES}
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/process-execution-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/abi_types.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/file_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/process_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/system_appearance.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-control.exe")

set(FCITX_RUST_CONFIG_SHIPPING_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5-config.exe")
set(FCITX_CONFIG_APP_OUTPUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>")
set(FCITX_CONFIG_SHIPPING_EXE "${FCITX_CONFIG_APP_OUTPUT_DIR}/fcitx5-config.exe")
set(FCITX_CONFIG_RUST_LINEAGE_SOURCE_EXE
    "${FCITX_CONFIG_APP_OUTPUT_DIR}/fcitx5-config-rust-lineage-source.exe")
add_custom_target(
  fcitx5_config_shipping
  BYPRODUCTS "${FCITX_CONFIG_SHIPPING_EXE}"
              "${FCITX_CONFIG_RUST_LINEAGE_SOURCE_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-config-app --bin
    fcitx5-config --target "${FCITX_RUST_TARGET}" --profile
    "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND
    "${CMAKE_COMMAND}" -E make_directory "${FCITX_CONFIG_APP_OUTPUT_DIR}"
  COMMAND
    "${CMAKE_COMMAND}" -E copy_if_different
    "${FCITX_RUST_CONFIG_SHIPPING_EXE}"
    "${FCITX_CONFIG_RUST_LINEAGE_SOURCE_EXE}"
  COMMAND
    "${CMAKE_COMMAND}" -E copy_if_different
    "${FCITX_CONFIG_RUST_LINEAGE_SOURCE_EXE}"
    "${FCITX_CONFIG_SHIPPING_EXE}"
  COMMAND ${CMAKE_COMMAND} -E copy_directory
          "${CMAKE_CURRENT_SOURCE_DIR}/locales"
          "${FCITX_CONFIG_APP_OUTPUT_DIR}/locales"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/settings_language.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/candidate_layout_options.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/appearance_page.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/appearance_preview.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/config_cli.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/input_methods_page.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/plugin_control.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/plugins_page.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-app/src/bin/fcitx5_config.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/config-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/config.toml"
    ${FCITX_APP_RESOURCE_FILES}
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/packages.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/startup.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/themes.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/report_json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/control-core/src/theme_files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust shipping fcitx5-config.exe")
# Serialize the cargo invocations sharing the CMake target directory: the
# candidate UI rustbin build (which pulls config-core through candidate-core)
# must not relink shared artifacts after fcitx5-config.exe was copied for the
# shipping-lineage byte-identical check.
add_dependencies(fcitx5_config_shipping fcitx5_ui_rustbin)
add_custom_target(fcitx5_config_app ALL DEPENDS fcitx5_config_shipping)

# 082: fcitx5-ui.exe is the Rust candidate-UI host binary. The C++ shell
# (src/ui/ui_host.cpp) was deleted; the exe is built by cargo from
# rust/candidate-core/src/bin/fcitx5_ui.rs.
set(FCITX_RUST_UI_EXE
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/$<IF:$<CONFIG:Debug>,debug,release>/fcitx5-ui.exe")
set(FCITX_UI_EXE "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-ui.exe")
set(FCITX_UI_RESOURCE_DIR "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/resources")
add_custom_target(
  fcitx5_ui_rustbin
  ALL
  BYPRODUCTS "${FCITX_UI_EXE}"
  COMMAND "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
          "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-candidate-core --bin
          fcitx5-ui --target "${FCITX_RUST_TARGET}" --profile
          "$<IF:$<CONFIG:Debug>,dev,release>"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
          "${FCITX_RUST_UI_EXE}" "${FCITX_UI_EXE}"
  COMMAND "${CMAKE_COMMAND}" -E copy_directory
          "${CMAKE_CURRENT_SOURCE_DIR}/resources" "${FCITX_UI_RESOURCE_DIR}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/src/bin/fcitx5_ui.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/src/bin/fcitx5_ui/host.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/src/bin/fcitx5_ui/self_tests.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/src/bin/fcitx5_ui/self_tests/candidate_ux.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/candidate-core/src/bin/fcitx5_ui/visual_config.rs"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-ui.exe candidate-UI host binary")

add_custom_target(
  fcitx5_tsf
  ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-tsf.dll"
  COMMAND
    "${CMAKE_COMMAND}" -DFCFW_COPY_FROM=${FCITX_RUST_TSF_DLL}
    -DFCFW_COPY_TO=${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-tsf.dll
    -DATTEMPTS=8 -DDELAY_SECONDS=1 -P
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/copy-with-retry.cmake"
  DEPENDS
    fcitx5_tsf_rustdll
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/tsf.rc"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows/resource.h"
    "${CMAKE_CURRENT_SOURCE_DIR}/resources/icons/fcitx5-tsf.ico"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/build-support/windows_resource.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/build.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/candidate_dispatch.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/engine_client.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/ui_elements.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/service_lifecycle.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/service_composition.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/service_events.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/behavior_report.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/dll_exports.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/edit_sessions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/key_classify.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/tsf/src/registration.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/abi_types.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/capi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/file_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/process_identity.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/system_appearance.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/copy-with-retry.cmake"
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust shipping fcitx5-tsf.dll")
set(FCITX_SHIPPING_TSF_DLL "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-tsf.dll")

add_custom_target(
  fcitx5_register
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-register.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-register-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>" -Version "${FCITX_PRODUCT_VERSION}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/register-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/register-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/register-core/src/main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-register-cli.ps1"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-register CLI")

add_custom_target(
  fcitx5_bootstrap
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-bootstrap.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-bootstrap-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>" -Version "${FCITX_PRODUCT_VERSION}"
    -Profile "$<IF:$<CONFIG:Debug>,dev,release>"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/build.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/bootstrap_main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-bootstrap-cli.ps1"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-bootstrap CLI")

add_custom_target(
  fcitx5_release_pqc_signer ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-release-pqc-signer.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-release-pqc-signer --bin
    fcitx5-release-pqc-signer --target "${FCITX_RUST_TARGET}"
  COMMAND
    "${CMAKE_COMMAND}" -E copy_if_different
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5-release-pqc-signer.exe"
    "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-release-pqc-signer.exe"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/release-pqc-signer/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/release-pqc-signer/build.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/release-pqc-signer/src/main.rs"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust release-only PQC signer")

add_custom_target(
  fcitx5_package ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-package.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-package-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>"
  DEPENDS ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-package CLI")

set(FCITX_RUST_PACKAGE_CORE_STATICLIB
    "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/${FCITX_RUST_STATICLIB_DIRECTORY}/fcitx5_package_core.lib")
add_custom_command(
  OUTPUT "${FCITX_RUST_PACKAGE_CORE_STATICLIB}"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --lib --target
    "${FCITX_RUST_TARGET}" --profile "${FCITX_RUST_STATICLIB_PROFILE}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/build.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/c/miniz_archive.c"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-package-core staticlib")
add_custom_target(fcitx5_package_core_rustlib
                  DEPENDS "${FCITX_RUST_PACKAGE_CORE_STATICLIB}")
add_library(fcitx5_package_core_rust STATIC IMPORTED GLOBAL)
set_target_properties(
  fcitx5_package_core_rust
  PROPERTIES IMPORTED_LOCATION
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/release/fcitx5_package_core.lib"
             IMPORTED_LOCATION_DEBUG
             "${FCITX_CARGO_TARGET_DIR}/${FCITX_RUST_TARGET}/debug/fcitx5_package_core.lib")
add_dependencies(fcitx5_package_core_rust fcitx5_package_core_rustlib)
target_link_libraries(fcitx5_package_core_rust INTERFACE ws2_32 userenv ntdll synchronization)

add_custom_target(
  fcitx5_downloader ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-downloader.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-downloader-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>" -Version "${FCITX_PRODUCT_VERSION}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/downloader_main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-downloader-cli.ps1"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-downloader CLI")

add_custom_target(
  fcitx5_deployer ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-deployer.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-deployer-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>" -Version "${FCITX_PRODUCT_VERSION}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/deployer_main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-deployer-cli.ps1"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-deployer CLI")

add_custom_target(
  fcitx5_provider ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-provider.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-provider-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>"
  DEPENDS ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-provider CLI")

add_custom_target(
  fcitx5_updater ALL
  BYPRODUCTS "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-updater.exe"
  COMMAND
    "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
    "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
    "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
    "${FCITX_PWSH_COMMAND}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-updater-cli.ps1"
    -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
    -OutputDirectory "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>" -Version "${FCITX_PRODUCT_VERSION}"
  DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/Cargo.toml"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lib.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/digest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/manifest.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/json.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/tsf_dll.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/update/runtime_generation.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/archive.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/install_state/transitions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/keyring_signature.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/payload_staging.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repository_index.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/provider_process_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/repair_ffi.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/miniz_archive_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/win32_fs_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/rsa_verify_adapter.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/catalog.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transport.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/transactions.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/executor.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/lifecycle_facade/files.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/app_update.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/data_pack.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/rust/package-core/src/updater_main.rs"
    "${CMAKE_CURRENT_SOURCE_DIR}/tools/build-rust-updater-cli.ps1"
    ${FCITX_APP_RESOURCE_FILES}
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
  COMMENT "Building Rust fcitx5-updater CLI")

if(BUILD_TESTING)
  # Real-engine E2E is opt-in: it needs a staged runtime and performs the
  # complete x64/x86 fixture/lifecycle run through tools/test-fcitx.ps1.
  # Never register it for ordinary CTest runs without an explicit stage.
  if(DEFINED ENV{FCITX_E2E_STAGE_ROOT} AND NOT
     "$ENV{FCITX_E2E_STAGE_ROOT}" STREQUAL "")
    add_test(
      NAME engine-e2e
      COMMAND "${FCITX_PWSH_EXECUTABLE}" -NoLogo -NoProfile
              -ExecutionPolicy Bypass
              -File "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-fcitx.ps1"
              -Configuration "$<CONFIG>"
              -StageRoot "$ENV{FCITX_E2E_STAGE_ROOT}")
    set_tests_properties(engine-e2e PROPERTIES
      WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
      TIMEOUT 1800
      LABELS "real-host;engine;e2e"
      RUN_SERIAL TRUE)
  endif()

  add_executable(fcitx5_release_identity_test tests/unit/release_identity_test.cpp)
  target_link_libraries(
    fcitx5_release_identity_test PRIVATE fcitx5::windows_common fcitx5::release_identity ole32)
  fcitx_apply_project_options(fcitx5_release_identity_test)
  fcitx_apply_binary_hardening(fcitx5_release_identity_test)
  add_test(NAME release-identity-contract COMMAND fcitx5_release_identity_test)

  add_executable(fcitx5_brand_resource_test tests/unit/brand_resource_test.cpp)
  target_include_directories(
    fcitx5_brand_resource_test PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/resources/windows")
  fcitx_apply_project_options(fcitx5_brand_resource_test)
  fcitx_apply_binary_hardening(fcitx5_brand_resource_test)
  add_dependencies(
    fcitx5_brand_resource_test
    fcitx5_launcher
    fcitx5_control
    fcitx5_config_shipping
    fcitx5_ui_rustbin
    fcitx5_tsf
    fcitx5_register
    fcitx5_bootstrap
    fcitx5_release_pqc_signer
    fcitx5_package
    fcitx5_downloader
    fcitx5_deployer
    fcitx5_provider
    fcitx5_updater)
  add_test(NAME brand-resource-contract
           COMMAND
             fcitx5_brand_resource_test "${CMAKE_CURRENT_SOURCE_DIR}"
             --launcher "${FCITX_LAUNCHER_SHIPPING_EXE}"
             --normal "${FCITX_CONTROL_EXE}"
             --normal "${FCITX_CONFIG_SHIPPING_EXE}"
             --normal "${FCITX_UI_EXE}"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-register.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-bootstrap.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-release-pqc-signer.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-package.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-downloader.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-deployer.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-provider.exe"
             --normal "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-updater.exe"
             --tsf "${FCITX_SHIPPING_TSF_DLL}")

  add_test(NAME release-plugin-source-contract
           COMMAND "${FCITX_PWSH_EXECUTABLE}"
                   -NoProfile -File
                   "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-release-plugin-artifacts.ps1")

  add_test(NAME signing-credential-policy
           COMMAND "${FCITX_PWSH_EXECUTABLE}"
                   -NoProfile -File
                   "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-signing-credential-policy.ps1")

  add_library(
    fcitx5_mldsa65_test_sign STATIC
    "${FCITX_MLDSA_NATIVE_SOURCE_DIR}/mldsa/mldsa_native.c")
  target_include_directories(
    fcitx5_mldsa65_test_sign
    SYSTEM PUBLIC "${FCITX_MLDSA_NATIVE_SOURCE_DIR}")
  target_include_directories(
    fcitx5_mldsa65_test_sign
    PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_compile_definitions(
    fcitx5_mldsa65_test_sign
    PRIVATE MLD_CONFIG_FILE=\"fcitx5_mldsa65_test_config.h\")
  if(MSVC)
    target_compile_options(fcitx5_mldsa65_test_sign PRIVATE /W3)
    if(FCITX_COMPILER_IS_MSVC_CL)
      target_compile_options(fcitx5_mldsa65_test_sign PRIVATE /sdl)
    endif()
  endif()

  add_executable(fcitx5_pqc_fixture_signer tests/support/pqc_fixture_signer.cpp)
  set_target_properties(fcitx5_pqc_fixture_signer PROPERTIES
                        OUTPUT_NAME "fcitx5-pqc-fixture-signer")
  target_include_directories(
    fcitx5_pqc_fixture_signer SYSTEM PRIVATE "${FCITX_MLDSA_NATIVE_SOURCE_DIR}")
  target_include_directories(
    fcitx5_pqc_fixture_signer PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_link_libraries(fcitx5_pqc_fixture_signer PRIVATE fcitx5_mldsa65_test_sign crypt32)
  fcitx_apply_project_options(fcitx5_pqc_fixture_signer)
  fcitx_apply_binary_hardening(fcitx5_pqc_fixture_signer)

  add_test(NAME launcher-version COMMAND "${FCITX_LAUNCHER_SHIPPING_EXE}" --version)
  add_test(NAME mock-engine-version COMMAND "${FCITX_MOCK_ENGINE_EXE}" --version)
  add_test(NAME control-version COMMAND "${FCITX_CONTROL_EXE}" --version)
  add_test(NAME control-schema COMMAND "${FCITX_CONTROL_EXE}" --schema)
  add_test(NAME control-startup-query COMMAND "${FCITX_CONTROL_EXE}" --get-startup)
  add_test(
    NAME register-version
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-register.exe" --version)
  add_executable(fcitx5_register_artifact_test tests/unit/register_artifact_test.cpp)
  add_dependencies(fcitx5_register_artifact_test fcitx5_register)
  fcitx_apply_project_options(fcitx5_register_artifact_test)
  fcitx_apply_binary_hardening(fcitx5_register_artifact_test)
  add_test(NAME register-artifact-validation
           COMMAND fcitx5_register_artifact_test
                   "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-register.exe")
  add_test(NAME package-version
           COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-package.exe" --version)
  add_test(
    NAME updater-version
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-updater.exe" --version)
  add_test(
    NAME downloader-version
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-downloader.exe" --version)
  add_test(
    NAME downloader-boundary-smoke
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-downloader.exe" --self-test)
  add_test(
    NAME deployer-version
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-deployer.exe" --version)
  add_test(
    NAME deployer-boundary-smoke
    COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-deployer.exe" --self-test)
  add_test(NAME provider-version
           COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-provider.exe" --version)
  add_test(NAME provider-boundary-smoke
           COMMAND "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-provider.exe" --self-test
                   --audit-self-pe)

  add_test(NAME control-config-roundtrip
           COMMAND "${FCITX_CONTROL_EXE}" --data-root
                   "${CMAKE_CURRENT_BINARY_DIR}/control-test-data"
                   --apply-config "${CMAKE_CURRENT_SOURCE_DIR}/resources/config.toml")
  add_test(NAME config-cli-validate-defaults
           COMMAND "${FCITX_CONFIG_SHIPPING_EXE}" --config
                   "${CMAKE_CURRENT_SOURCE_DIR}/resources/config.toml" validate)
  add_test(
    NAME rust-config-ui-preview-qa
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_CARGO_EXECUTABLE}" run --locked --manifest-path
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-config-qa --target
      "${FCITX_RUST_TARGET}" -- --config-exe
      "${FCITX_CONFIG_SHIPPING_EXE}"
      --candidate-ui-exe "${FCITX_UI_EXE}" --out
      "${CMAKE_CURRENT_BINARY_DIR}/rust-config-ui-preview-qa")
  set_tests_properties(rust-config-ui-preview-qa PROPERTIES TIMEOUT 60)
  add_test(
    NAME rust-config-core-transaction-contract
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-config-core --test
      transaction_contract --target "${FCITX_RUST_TARGET}")
  set_tests_properties(rust-config-core-transaction-contract PROPERTIES
                       WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
  add_test(
    NAME rust-config-core-cli-contract
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-config-app --test
      config_core_cli_contract --target "${FCITX_RUST_TARGET}")
  set_tests_properties(rust-config-core-cli-contract PROPERTIES
                       WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
  add_test(
    NAME config-rust-shipping-lineage
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_PWSH_EXECUTABLE}" -NoLogo -NoProfile -ExecutionPolicy Bypass
      -File "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-config-rust-shipping-lineage.ps1"
      -CargoTarget "${FCITX_RUST_TARGET}" -CargoProfile
      "$<IF:$<CONFIG:Debug>,dev,release>"
      -RustShippingSourceExe "${FCITX_CONFIG_RUST_LINEAGE_SOURCE_EXE}"
      -ShippingConfigExe "${FCITX_CONFIG_SHIPPING_EXE}" -OutputDirectory
      "${CMAKE_CURRENT_BINARY_DIR}/config-rust-shipping-lineage" -Report
      "${CMAKE_CURRENT_BINARY_DIR}/config-rust-shipping-lineage.json")
  set_tests_properties(config-rust-shipping-lineage
                       PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
                                  TIMEOUT 45)

  add_executable(fcitx5_engine_core_contract_test tests/unit/engine_core_contract_test.cpp)
  target_include_directories(fcitx5_engine_core_contract_test
                             PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/src/engine")
  target_link_libraries(fcitx5_engine_core_contract_test PRIVATE fcitx5_engine_core_rust)
  fcitx_apply_project_options(fcitx5_engine_core_contract_test)
  fcitx_apply_binary_hardening(fcitx5_engine_core_contract_test)
  add_test(NAME engine-core-contract COMMAND fcitx5_engine_core_contract_test)

  find_program(FCITX_CARGO_EXECUTABLE cargo)
  if(FCITX_CARGO_EXECUTABLE)
    find_program(FCITX_PWSH_EXECUTABLE pwsh powershell)
    add_custom_target(
      fcitx5_rust_package_core_test
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --lib --target
        "${FCITX_RUST_TARGET}"
      WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
      DEPENDS fcitx5_pqc_fixture_signer
      COMMENT "Running Rust package-core differential corpus")
    add_custom_target(
      fcitx5_rust_package_core_artifact_smoke
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" run --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --bin
        fcitx5-package-core --target "${FCITX_RUST_TARGET}" -- --self-check --audit-self-pe --trusted-keys
        "${CMAKE_CURRENT_SOURCE_DIR}/security/trusted-keys.template.json"
      WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
      COMMENT "Running Rust package-core artifact smoke")
    add_test(
      NAME rust-package-core-differential
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --lib --target
        "${FCITX_RUST_TARGET}")
    set_tests_properties(
      rust-package-core-differential PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    add_test(
      NAME rust-control-package-lifecycle
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX5_TASK077_CONTROL=${FCITX_CONTROL_EXE}"
        "FCITX5_TASK077_DOWNLOADER=${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/fcitx5-downloader.exe"
        "FCITX5_TASK077_SIGNER=$<TARGET_FILE:fcitx5_pqc_fixture_signer>"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-control-core --test
        task077_control_package_e2e --target "${FCITX_RUST_TARGET}" -- --ignored --exact
        task077_control_owns_signed_package_theme_and_repository_lifecycle)
    set_tests_properties(
      rust-control-package-lifecycle
      PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" TIMEOUT 90)
    add_test(
      NAME rust-package-core-fuzz-smoke
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --lib --target
        "${FCITX_RUST_TARGET}" fuzz_smoke_consumes_deterministic_random_package_bytes -- --exact)
    set_tests_properties(
      rust-package-core-fuzz-smoke PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    add_test(
      NAME rust-package-core-path-corpus-fuzz-smoke
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --lib --target
        "${FCITX_RUST_TARGET}" package_path_corpus_matches_frozen_cpp_policy -- --exact)
    set_tests_properties(
      rust-package-core-path-corpus-fuzz-smoke PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    add_test(
      NAME rust-package-core-updater-cli-contract
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --test
        updater_cli_contract --target "${FCITX_RUST_TARGET}")
    set_tests_properties(
      rust-package-core-updater-cli-contract PROPERTIES
      WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    add_test(
      NAME rust-package-core-artifact-smoke
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" run --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-package-core --bin
        fcitx5-package-core --target "${FCITX_RUST_TARGET}" -- --self-check --audit-self-pe --trusted-keys
        "${CMAKE_CURRENT_SOURCE_DIR}/security/trusted-keys.template.json")
    set_tests_properties(
      rust-package-core-artifact-smoke PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    if(FCITX_PWSH_EXECUTABLE)
      add_custom_target(
        fcitx5_rust_package_core_packaged_artifact_smoke
        COMMAND
          "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
          "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
          "${FCITX_PWSH_EXECUTABLE}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
          "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-rust-package-core-artifact.ps1"
          -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}"
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
        COMMENT "Running Rust package-core packaged artifact smoke")
      add_test(
        NAME rust-package-core-packaged-artifact-smoke
        COMMAND
          "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
          "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
          "${FCITX_PWSH_EXECUTABLE}" -NoLogo -NoProfile -ExecutionPolicy Bypass -File
          "${CMAKE_CURRENT_SOURCE_DIR}/tools/test-rust-package-core-artifact.ps1"
          -CargoExecutable "${FCITX_CARGO_EXECUTABLE}" -CargoTarget "${FCITX_RUST_TARGET}")
      set_tests_properties(
        rust-package-core-packaged-artifact-smoke PROPERTIES
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    endif()
    add_test(
      NAME rust-protocol-core-contract
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-protocol-core --lib --target
        "${FCITX_RUST_TARGET}")
    set_tests_properties(
      rust-protocol-core-contract PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    if(FCITX_BUILD_FUZZERS)
      add_test(
        NAME rust-protocol-fuzz-smoke
        COMMAND
          "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
          "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-protocol-core --lib --target
          "${FCITX_RUST_TARGET}" fuzz_smoke_consumes_deterministic_random_bytes -- --exact)
      set_tests_properties(
        rust-protocol-fuzz-smoke PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
      add_test(
        NAME rust-candidate-core-fuzz-smoke
        COMMAND
          "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
          "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-candidate-core --lib --target
          "${FCITX_RUST_TARGET}" fuzz_regression::candidate_text_layout_property_fuzz_smoke --
          --exact --nocapture)
      set_tests_properties(
        rust-candidate-core-fuzz-smoke PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    endif()
    add_test(
      NAME rust-candidate-core-unit
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-candidate-core --lib --bin fcitx5-ui
        --target "${FCITX_RUST_TARGET}")
    set_tests_properties(
      rust-candidate-core-unit PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    add_test(
      NAME rust-safety-policy
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-measurement-core --test
        rust_safety_policy --target "${FCITX_RUST_TARGET}")
    set_tests_properties(
      rust-safety-policy PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    # Every crate's unit and integration tests; the targeted tests above only cover a few.
    add_test(
      NAME rust-workspace-tests
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
        "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
        "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" --workspace --exclude fcitx5-ipc-client --lib
        --bins --tests --target "${FCITX_RUST_TARGET}" --no-fail-fast)
    set_tests_properties(
      rust-workspace-tests PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" TIMEOUT 3600)
    if(FCITX_RUST_TARGET STREQUAL "x86_64-pc-windows-msvc")
      add_test(
        NAME rust-clippy
        COMMAND
          "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
          "FCITX_MLDSA_NATIVE_SOURCE_DIR=${FCITX_MLDSA_NATIVE_SOURCE_DIR}"
          "FCITX_MINIZ_SOURCE_DIR=${FCITX_MINIZ_SOURCE_DIR}"
          "${FCITX_CARGO_EXECUTABLE}" clippy --locked --manifest-path
          "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" --workspace --all-targets --target
          "${FCITX_RUST_TARGET}" -- -D warnings)
      set_tests_properties(
        rust-clippy PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
    endif()
  else()
    message(STATUS "Cargo was not found; Rust R1 package-core tests are not registered.")
  endif()


  add_test(NAME candidate-ui-device-smoke
           COMMAND "${FCITX_UI_EXE}" --self-test --simulate-device-loss)
  add_test(NAME candidate-ui-safe-mode-smoke COMMAND "${FCITX_UI_EXE}" --self-test --safe-mode)
  add_test(NAME candidate-ui-interaction-contract
           COMMAND "${FCITX_UI_EXE}" --interaction-self-test)
  set_tests_properties(candidate-ui-interaction-contract PROPERTIES TIMEOUT 5)
  add_test(NAME candidate-ui-uiless-presentation-contract
           COMMAND "${FCITX_UI_EXE}" --uiless-presentation-self-test)
  set_tests_properties(candidate-ui-uiless-presentation-contract PROPERTIES TIMEOUT 5)
  add_test(NAME candidate-ui-scroll-expansion-contract
           COMMAND "${FCITX_UI_EXE}" --scroll-expansion-self-test)
  set_tests_properties(candidate-ui-scroll-expansion-contract PROPERTIES TIMEOUT 5)
  add_test(NAME candidate-ui-locale-contract
           COMMAND "${FCITX_UI_EXE}" --locale-self-test --safe-mode)
  set_tests_properties(candidate-ui-locale-contract PROPERTIES TIMEOUT 5)
  add_test(NAME candidate-ui-ux-contract
           COMMAND "${FCITX_UI_EXE}" --candidate-ux-self-test --safe-mode)
  # The matrix opens and tears down every supported layout at three DPI
  # scales. Keep the test bounded, but allow a low-resource host to finish
  # its real Win32/DWrite lifecycle without turning a passing contract into a
  # timing failure.
  set_tests_properties(candidate-ui-ux-contract PROPERTIES TIMEOUT 60)
  add_test(NAME candidate-ui-live-config-reflow
           COMMAND "${FCITX_UI_EXE}" --self-test --reload-test)

  add_executable(
    fcitx5_candidate_ui_config_integration_test
    tests/integration/candidate_ui_config_integration_test.cpp)
  add_dependencies(
    fcitx5_candidate_ui_config_integration_test fcitx5_ui_rustbin fcitx5_control)
  target_link_libraries(
    fcitx5_candidate_ui_config_integration_test PRIVATE user32)
  fcitx_apply_project_options(fcitx5_candidate_ui_config_integration_test)
  fcitx_apply_binary_hardening(fcitx5_candidate_ui_config_integration_test)
  add_test(
    NAME candidate-ui-live-presentation-contract
    COMMAND fcitx5_candidate_ui_config_integration_test
            "${FCITX_UI_EXE}" "${FCITX_CONTROL_EXE}"
            "${FCITX_UI_RESOURCE_DIR}")
  set_tests_properties(candidate-ui-live-presentation-contract PROPERTIES TIMEOUT 30)

  add_executable(fcitx5_runtime_identity_test tests/unit/runtime_identity_test.cpp)
  target_link_libraries(fcitx5_runtime_identity_test PRIVATE fcitx5::ipc_client)
  fcitx_apply_project_options(fcitx5_runtime_identity_test)
  fcitx_apply_binary_hardening(fcitx5_runtime_identity_test)
  add_test(NAME runtime-identity-contract COMMAND fcitx5_runtime_identity_test)

  add_test(
    NAME rust-ipc-client-wire
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "FCITX_MOCK_ENGINE_EXE=${FCITX_MOCK_ENGINE_EXE}"
      "FCITX_LAUNCHER_EXE=${FCITX_LAUNCHER_SHIPPING_EXE}"
      "FCITX_CRASH_ENGINE_EXE=$<TARGET_FILE:fcitx5_crash_engine_fixture>"
      "${FCITX_CARGO_EXECUTABLE}" test --locked
      --manifest-path "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-ipc-client
      --target "${FCITX_RUST_TARGET}" -- --test-threads=1)
  set_tests_properties(rust-ipc-client-wire PROPERTIES
                       WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" TIMEOUT 240)

  add_executable(fcitx5_crash_engine_fixture tests/fixtures/crashing_engine_main.cpp)
  set_target_properties(
    fcitx5_crash_engine_fixture PROPERTIES OUTPUT_NAME "fcitx5-crash-engine-fixture")
  fcitx_apply_project_options(fcitx5_crash_engine_fixture)
  fcitx_apply_binary_hardening(fcitx5_crash_engine_fixture)
  add_executable(fcitx5_tsf_module_test tests/unit/tsf_module_test.cpp)
  add_dependencies(fcitx5_tsf_module_test fcitx5_tsf)
  target_include_directories(fcitx5_tsf_module_test PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_link_libraries(fcitx5_tsf_module_test PRIVATE fcitx5::release_identity uuid ole32)
  fcitx_apply_project_options(fcitx5_tsf_module_test)
  fcitx_apply_binary_hardening(fcitx5_tsf_module_test)
  add_test(NAME tsf-module-activation
           COMMAND fcitx5_tsf_module_test "${FCITX_SHIPPING_TSF_DLL}")

  add_executable(fcitx5_rust_tsf_export_smoke
                 tests/unit/rust_tsf_export_smoke.cpp)
  add_dependencies(fcitx5_rust_tsf_export_smoke fcitx5_tsf_rustdll)
  fcitx_apply_project_options(fcitx5_rust_tsf_export_smoke)
  fcitx_apply_binary_hardening(fcitx5_rust_tsf_export_smoke)
  add_test(NAME rust-tsf-unit
           COMMAND
             "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
             "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
             "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-tsf --target
             "${FCITX_RUST_TARGET}")
  set_tests_properties(rust-tsf-unit PROPERTIES
                       WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
  add_test(NAME rust-launcher-unit
           COMMAND
             "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
             "${FCITX_CARGO_EXECUTABLE}" test --locked --manifest-path
             "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-launcher-core --target
             "${FCITX_RUST_TARGET}")
  set_tests_properties(rust-launcher-unit PROPERTIES
                       WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
  add_test(NAME rust-tsf-export-smoke
           COMMAND fcitx5_rust_tsf_export_smoke "${FCITX_RUST_TSF_DLL}")

  add_executable(fcitx5_rust_tsf_artifact_audit
                 tests/unit/rust_tsf_artifact_audit.cpp)
  add_dependencies(fcitx5_rust_tsf_artifact_audit fcitx5_tsf_rustdll)
  fcitx_apply_project_options(fcitx5_rust_tsf_artifact_audit)
  fcitx_apply_binary_hardening(fcitx5_rust_tsf_artifact_audit)
  add_test(NAME rust-tsf-artifact-audit
           COMMAND fcitx5_rust_tsf_artifact_audit "${FCITX_RUST_TSF_DLL}")

  add_executable(fcitx5_tsf_key_commit_test tests/integration/tsf_key_commit_test.cpp)
  add_dependencies(fcitx5_tsf_key_commit_test fcitx5_tsf)
  target_include_directories(fcitx5_tsf_key_commit_test PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_link_libraries(fcitx5_tsf_key_commit_test PRIVATE fcitx5::release_identity uuid ole32 oleaut32)
  fcitx_apply_project_options(fcitx5_tsf_key_commit_test)
  fcitx_apply_binary_hardening(fcitx5_tsf_key_commit_test)
  add_test(NAME tsf-key-commit-e2e
           COMMAND fcitx5_tsf_key_commit_test
                  "${FCITX_SHIPPING_TSF_DLL}"
                   "${FCITX_MOCK_ENGINE_EXE}"
                   "${CMAKE_CURRENT_SOURCE_DIR}/tests/fixtures/tsf_behavior_corpus.json")

  # Interactive desktop E2E. It is built with the test suite but intentionally
  # not registered with CTest because it requires installed TSF registration
  # and a foreground user desktop with Notepad.
  add_executable(fcitx5_tsf_notepad_e2e_test
                 tests/integration/tsf_notepad_e2e_test.cpp)
  add_dependencies(fcitx5_tsf_notepad_e2e_test fcitx5_tsf)
  target_include_directories(fcitx5_tsf_notepad_e2e_test
                             PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_link_libraries(fcitx5_tsf_notepad_e2e_test
                        PRIVATE fcitx5::release_identity ole32 user32)
  fcitx_apply_project_options(fcitx5_tsf_notepad_e2e_test)
  fcitx_apply_binary_hardening(fcitx5_tsf_notepad_e2e_test)
endif()

if(FCITX_BUILD_BENCHMARKS)
  add_executable(fcitx5_handle_leak_soak tests/perf/handle_leak_soak.cpp)
  target_include_directories(
    fcitx5_handle_leak_soak PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/support")
  target_link_libraries(fcitx5_handle_leak_soak PRIVATE fcitx5::release_identity uuid ole32 user32)
  fcitx_apply_project_options(fcitx5_handle_leak_soak)
  fcitx_apply_binary_hardening(fcitx5_handle_leak_soak)

  add_custom_target(
    fcitx5_rust_ipc_codec_bench
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-protocol-core --bin
      fcitx5-protocol-bench --target "${FCITX_RUST_TARGET}"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
    COMMENT "Building Rust fcitx5-protocol-bench")
  if(BUILD_TESTING)
    add_test(
      NAME rust-ipc-codec-bench
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "${FCITX_CARGO_EXECUTABLE}" run --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-protocol-core --bin
        fcitx5-protocol-bench --target "${FCITX_RUST_TARGET}")
    set_tests_properties(rust-ipc-codec-bench PROPERTIES
                         WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}")
  endif()

  add_custom_target(
    fcitx5_key_roundtrip_bench ALL
    COMMAND
      "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
      "${FCITX_CARGO_EXECUTABLE}" build --locked --manifest-path
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-measurement-core --bin
      fcitx5-key-roundtrip-bench --target "${FCITX_RUST_TARGET}" --profile
      "$<IF:$<CONFIG:Debug>,dev,release>"
    DEPENDS
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
      "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.lock"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/measurement-core/Cargo.toml"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/measurement-core/src/lib.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/measurement-core/src/key_roundtrip_bench.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/lib.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/validate.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/encode.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/protocol-core/src/decode.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/lib.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/security.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/kernel_objects.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_io.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/pipe_peer.rs"
      "${CMAKE_CURRENT_SOURCE_DIR}/rust/windows-common-core/src/responses.rs"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
    COMMENT "Building Safe Rust key roundtrip benchmark")
  if(BUILD_TESTING)
    add_test(
      NAME rust-key-roundtrip-bench
      COMMAND
        "${CMAKE_COMMAND}" -E env ${FCITX_RUST_BUILD_ENV}
        "${FCITX_CARGO_EXECUTABLE}" run --locked --manifest-path
        "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" -p fcitx5-measurement-core --bin
        fcitx5-key-roundtrip-bench --target "${FCITX_RUST_TARGET}" --profile
        "$<IF:$<CONFIG:Debug>,dev,release>" -- "${FCITX_MOCK_ENGINE_EXE}")
    set_tests_properties(rust-key-roundtrip-bench PROPERTIES
                         WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" TIMEOUT 30)
  endif()
endif()
