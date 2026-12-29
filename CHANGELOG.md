# Changelog

Notable changes to ExS. The [compatibility promise](COMPATIBILITY.md) starts with 0.2.0.

## 0.3.1 - 2026-12-29

### Changed

- **Runner:** the server runner uses Wasmtime 52 instead of 47. It accepts the same modules as before.

### Fixed

- The formatter removed the type annotations of `let` and `for` bindings. Since they decode host-boundary values, formatted code could fail where the original worked.

## 0.3.0 - 2026-12-06

### Added

- **Runner:** `ExecutionLimits` makes every limit of a server execution public: memory, fuel, wall-clock time, module size, table elements, tasks, host calls, pending host calls, retained host responses and their bytes, payload and result size, nesting and collection entries. `ExecutionLimits::preset(ProtectionLevel)` returns the values of one level, and `with_*` methods change single limits. Payload, result and retained host-response bytes follow the memory limit until they are set themselves.

### Changed

- **Runner (breaking):** `RunnerConfig` (`ServerRunnerConfig`) takes the limits in its new `limits` field. `max_memory_bytes`, `max_fuel`, `timeout` and `protection` are gone; replace them with `config.limits = ExecutionLimits::preset(level).with_max_memory_bytes(..).with_max_fuel(..).with_timeout(..)`. `ProtectionLevel` is now only the template for these limits.
- **Runner (breaking):** the Wasm stack size is an engine setting, `RunnerConfig::max_wasm_stack_bytes`, and is 1 MiB for every protection level. It used to be 2 MiB for `Low` and 512 KiB for `High`. Because the limits no longer change the engine, runners with different limits share one `SharedModuleCache`.

## 0.2.1 - 2026-11-20

### Changed

- **Boundary:** values cross between host and module faster and with less fuel. Host-side images are written without copying the values, and a name repeated in a value, such as an Object key, is stored once. The image format is unchanged, and modules of 0.2.0 read the new images. Wide Objects now take linear rather than quadratic memory and time: a 1,000-key Object fits in the default 16 MiB, and 4,000 keys are adopted in 4.4 ms instead of 156 ms.

### Fixed

- A `match` whose String or Bytes literal pattern appeared nowhere else in the program failed to compile with `E0999`.
- The formatter rewrote `//!` module comments as `// !` and removed blank lines between leading comments and a documented declaration.

## 0.2.0 - 2026-11-06

The first public release. From here on, scripts and compiled modules keep working across releases. Modules built before this version must be rebuilt from source.

### Added

- The `exs` crate is the single entry point for applications, with features for the compiler, the server and browser runners, serde, tooling, and each library.
- `exs::compile(source, options)` compiles every kind of project. `Sources` holds sources known up front, and `ModuleResolver` loads them on demand.
- `CompileError` lists each error's stable code, message, source identity, and byte range, also for imported files and libraries. Lexical and syntax errors are reported together.
- `ExecutionOptions` with `ExecutionCancellation`, and `Runner::execute_with`, which returns an `ExecutionReport` with the consumed fuel and times.
- `RunnerError::AbiMismatch` names the module's version and the versions the runner supports.
- In `exs-guest`: `host::sleep`, `Result<ExsValue, ExsError>` as an entry point's result so that `?` works, `DateTimeComponents`, and a `serde` feature with `decode`, `encode`, and `Bytes`.
- `exs --version`.
- `ABI.md`, which describes the contract between a module and a runner.
- `tests/compatibility`, which runs a script corpus through the current compiler and through modules frozen by each release.
- A test that the committed core template matches its sources, and CI checks for the public API, the browser runner, the Rust guest, and the fuel comparison.

### Changed

- **Boundary:** every value crosses as an image, for all modules, and runners no longer read a module's heap. A module grows by about 10 KB, returning a large list costs more fuel and time, and normal scripts are unaffected.
- **Language:** a script's own type, enum, or trait takes the place of a prelude type of the same name, except for `Range`, `IteratorStep`, `HostStream`, and `Iterator`.
- **Language:** `async`, `await`, `loop`, `return`, `struct`, and `yield` are reserved for future use (`E0011`). A script using one of them as a name has to rename it.
- **Runner:** `BrowserRunner` has the same methods as the server runner, and `exs::Runner` names either one.
- **`exs-guest`:** host operations return `Result<_, ExsError>`, `in_timezone` borrows its `DateTime`, and `from_components_in_timezone` takes `DateTimeComponents`. `HostStream` is no longer `Copy`, and `DateTime` is `#[non_exhaustive]`.
- **`exs-libs`:** `library` returns a `Source`, and `add_to` adds the libraries to `Sources`.
- `ExsValue`, `ExsError`, `RunnerError`, and other public types are `#[non_exhaustive]`. Build `ExsError` values with `ExsError::new`, `recoverable`, or `fatal`, and configure from `Default` values.

### Fixed

- `DateTime::ordinal` returned one too few for every date from March onward. Recompile a script to get the fix; see [what a bug fix means for stored modules](COMPATIBILITY.md#what-a-bug-fix-means-for-stored-modules).
- A compiler produced different module bytes for the same input, depending on hash order.

### Removed

- `exs-guest`: the `no-std` feature. Turning off the default `std` feature gives `no_std`. The re-export `exs_guest::Vec` and the public macro internals are gone too.
- `exs-autocomplete`: the `birei` feature. The adapter moved to the playground example.
- The ABI constants for reading a module's heap directly.
