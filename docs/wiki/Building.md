# Building

## Requirements

- Windows with the Visual Studio 2022 C++ x86/x64 tools and ATL (`Microsoft.VisualStudio.Component.VC.ATL`)
- CMake 3.29 or newer
- PowerShell 7

The repository bootstrap manages the pinned Rust and supporting toolchains; you do not install them yourself.

## Commands

```powershell
./tools/build.ps1 bootstrap                      # fetch and prepare the toolchains and the Fcitx sources
./tools/build.ps1 dev  -Architecture x64         # build
./tools/build.ps1 test -Architecture x64         # build and run the tests
```

For a quicker Release loop add `-FastRelease` (skips LTO):

```powershell
./tools/build.ps1 dev -Architecture x64 -Configuration Release -FastRelease
```

Produce local packages shaped like a release (x64, x86, ARM64):

```powershell
./tools/build.ps1 package -Architecture all -Configuration Release
```

Local packages have not gone through the protected signing and publication flow and are for testing only.

## Repository layout

| Path | Contents |
| :-- | :-- |
| `rust/` | Windows-side product logic, one crate per component |
| `native-engine/`, `src/` | The C++ adapter that faces Fcitx |
| `resources/` | Icons, built-in themes, default configuration |
| `locales/` | Interface text in 8 languages |
| `tools/` | Bootstrap, build, test, package and release scripts |
| `docs/` | Contracts, requirements, verification records and these wiki pages |

## Contributing a change

- Read [AGENTS.md](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/AGENTS.md) first: code style, performance and power rules, and the interface guidelines.
- Rust must pass `cargo fmt` and `cargo clippy -D warnings`; C++ must pass `tools/check-cpp-format.ps1`.
- Every `.rs` file starts with `#![forbid(unsafe_code)]`; a file that really needs `unsafe` is listed as an exception.
- A change to interface text must touch every language file under `locales/`; their keys must match.
- A pull request runs Core (build and tests on three architectures) and Preview Package (acceptance against the real engine, footprint budgets, the installer).

## Documentation and the wiki

The wiki pages live in `docs/wiki` and are copied to the GitHub wiki after a merge to `main`. English and Chinese pages mirror each other; change both.
