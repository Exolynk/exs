//! Shared execution-resource limits for native ExS runners.

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
use std::time::Duration;

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
use exs_abi::BoundaryLimits;

/// Identifies the resource exhausted by one runner execution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LimitKind {
    /// The WebAssembly linear memory grew beyond its configured byte limit.
    Memory,
    /// The submitted WebAssembly module exceeded its configured input-size limit.
    Module,
    /// The native WebAssembly engine consumed all configured fuel.
    Fuel,
    /// The root execution exceeded its wall-clock deadline.
    Timeout,
    /// The runtime attempted to create more language tasks than allowed.
    Tasks,
    /// The execution started more host calls than allowed.
    HostCalls,
    /// The execution held more unresolved host calls than allowed.
    PendingHostCalls,
    /// The execution retained more ready synchronous host responses than allowed.
    ReadyResponses,
    /// The execution retained more host-owned response bytes than allowed.
    HostOwnedBytes,
    /// The native WebAssembly call stack exceeded its configured byte limit.
    WasmStack,
    /// A main input or a host request or response exceeded its payload limit.
    Payload,
    /// The final result exceeded its payload limit.
    Result,
    /// A boundary value exceeded its recursive nesting limit.
    Nesting,
    /// A collection of a boundary value exceeded its configured entry limit.
    CollectionEntries,
}

impl std::fmt::Display for LimitKind {
    /// Formats one stable resource category for diagnostics.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Memory => "memory",
            Self::Module => "module",
            Self::Fuel => "fuel",
            Self::Timeout => "timeout",
            Self::Tasks => "tasks",
            Self::HostCalls => "host calls",
            Self::PendingHostCalls => "pending host calls",
            Self::ReadyResponses => "ready host responses",
            Self::HostOwnedBytes => "host-owned bytes",
            Self::WasmStack => "WebAssembly stack",
            Self::Payload => "payload",
            Self::Result => "result",
            Self::Nesting => "nesting",
            Self::CollectionEntries => "collection entries",
        };
        formatter.write_str(name)
    }
}

/// Template for the host-resource limits of one execution.
///
/// `ExecutionLimits::preset` of the server runner turns a level into limits, which can then be changed one by one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ProtectionLevel {
    /// Allows the broadest resource headroom for trusted, ABI-compatible guests.
    Low,
    /// Balances compatibility and resource protection for general-purpose guest execution.
    #[default]
    Standard,
    /// Uses tighter host-resource budgets for untrusted multi-tenant execution.
    High,
}

/// Memory, time and host-resource limits of one server execution.
///
/// Start from [`ExecutionLimits::preset`] or [`Default::default`] and override single limits with
/// the `with_*` methods. Every value applies to one execution; none of them changes the engine,
/// so runners with different limits can share one [`crate::SharedModuleCache`].
///
/// The payload, result and host-owned byte limits follow the memory limit until they are set
/// explicitly: [`ExecutionLimits::with_max_memory_bytes`] also scales them.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionLimits {
    /// Template the defaults of every limit not set explicitly come from.
    protection: ProtectionLevel,
    /// Maximum linear-memory bytes available to the Wasm instance.
    max_memory_bytes: usize,
    /// Maximum submitted WebAssembly module bytes accepted before compilation.
    max_module_bytes: usize,
    /// Maximum deterministic Wasmtime fuel units available to the root execution.
    max_fuel: u64,
    /// Maximum wall-clock time allowed for the root execution.
    timeout: Duration,
    /// Maximum number of elements retained by one Wasm function table.
    max_table_elements: usize,
    /// Maximum number of concurrently active language tasks, including the root task.
    max_tasks: usize,
    /// Maximum number of host calls started over the complete root execution.
    max_host_calls: usize,
    /// Maximum number of host calls that may await completion concurrently.
    max_pending_host_calls: usize,
    /// Maximum synchronous host responses retained before the runtime copies them.
    max_ready_responses: usize,
    /// Explicit maximum of host-owned response bytes; derived from memory when unset.
    max_host_owned_bytes: Option<usize>,
    /// Explicit maximum payload of inputs, requests and responses; derived from memory when unset.
    max_payload_bytes: Option<usize>,
    /// Explicit maximum payload of the final result; derived from memory when unset.
    max_result_bytes: Option<usize>,
    /// Maximum recursive boundary value depth, including the root value.
    max_nesting: usize,
    /// Maximum direct entries in one collection of a boundary value.
    max_collection_entries: usize,
}

/// Default linear-memory bytes of one execution.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
const DEFAULT_MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;

/// Default fuel of one execution.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
const DEFAULT_MAX_FUEL: u64 = 10_000_000;

/// Default wall-clock time of one execution.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default maximum of submitted module bytes.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
const DEFAULT_MAX_MODULE_BYTES: usize = 4 * 1024 * 1024;

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
impl ExecutionLimits {
    /// Returns the limits of `protection` with 16 MiB of memory, 10 million fuel and 10 seconds.
    ///
    /// | Limit | Low | Standard | High |
    /// |---|---|---|---|
    /// | module bytes | 4 MiB | 4 MiB | 4 MiB |
    /// | table elements | 65,536 | 16,384 | 4,096 |
    /// | tasks | 4,096 | 1,024 | 128 |
    /// | host calls | 100,000 | 10,000 | 1,000 |
    /// | pending host calls | 512 | 128 | 32 |
    /// | ready responses | 512 | 128 | 32 |
    /// | host-owned bytes | memory / 2 | memory / 4 | memory / 8 |
    /// | payload and result bytes | memory / 4 | memory / 8 | memory / 16 |
    /// | nesting | 128 | 64 | 32 |
    /// | collection entries | 65,536 | 65,536 | 16,384 |
    #[must_use]
    pub const fn preset(protection: ProtectionLevel) -> Self {
        let (
            max_table_elements,
            max_tasks,
            max_host_calls,
            max_pending_host_calls,
            max_ready_responses,
            max_nesting,
            max_collection_entries,
        ) = match protection {
            ProtectionLevel::Low => (65_536, 4_096, 100_000, 512, 512, 128, 65_536),
            ProtectionLevel::Standard => (16_384, 1_024, 10_000, 128, 128, 64, 65_536),
            ProtectionLevel::High => (4_096, 128, 1_000, 32, 32, 32, 16_384),
        };
        Self {
            protection,
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
            max_module_bytes: DEFAULT_MAX_MODULE_BYTES,
            max_fuel: DEFAULT_MAX_FUEL,
            timeout: DEFAULT_TIMEOUT,
            max_table_elements,
            max_tasks,
            max_host_calls,
            max_pending_host_calls,
            max_ready_responses,
            max_host_owned_bytes: None,
            max_payload_bytes: None,
            max_result_bytes: None,
            max_nesting,
            max_collection_entries,
        }
    }

    /// Returns the protection level the defaults of these limits come from.
    #[must_use]
    pub const fn protection(&self) -> ProtectionLevel {
        self.protection
    }

    /// Sets the linear-memory bytes of one execution.
    #[must_use]
    pub const fn with_max_memory_bytes(mut self, max_memory_bytes: usize) -> Self {
        self.max_memory_bytes = max_memory_bytes;
        self
    }

    /// Returns the linear-memory bytes of one execution.
    #[must_use]
    pub const fn max_memory_bytes(&self) -> usize {
        self.max_memory_bytes
    }

    /// Sets the bytes a submitted module may have before it is compiled.
    #[must_use]
    pub const fn with_max_module_bytes(mut self, max_module_bytes: usize) -> Self {
        self.max_module_bytes = max_module_bytes;
        self
    }

    /// Returns the bytes a submitted module may have before it is compiled.
    #[must_use]
    pub const fn max_module_bytes(&self) -> usize {
        self.max_module_bytes
    }

    /// Sets the Wasmtime fuel available to one execution.
    #[must_use]
    pub const fn with_max_fuel(mut self, max_fuel: u64) -> Self {
        self.max_fuel = max_fuel;
        self
    }

    /// Returns the Wasmtime fuel available to one execution.
    #[must_use]
    pub const fn max_fuel(&self) -> u64 {
        self.max_fuel
    }

    /// Sets the wall-clock time one execution may take.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Returns the wall-clock time one execution may take.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Sets the elements one Wasm function table may hold.
    #[must_use]
    pub const fn with_max_table_elements(mut self, max_table_elements: usize) -> Self {
        self.max_table_elements = max_table_elements;
        self
    }

    /// Returns the elements one Wasm function table may hold.
    #[must_use]
    pub const fn max_table_elements(&self) -> usize {
        self.max_table_elements
    }

    /// Sets the language tasks that may be active at once, including the root task.
    #[must_use]
    pub const fn with_max_tasks(mut self, max_tasks: usize) -> Self {
        self.max_tasks = max_tasks;
        self
    }

    /// Returns the language tasks that may be active at once, including the root task.
    #[must_use]
    pub const fn max_tasks(&self) -> usize {
        self.max_tasks
    }

    /// Sets the host calls one execution may start in total.
    #[must_use]
    pub const fn with_max_host_calls(mut self, max_host_calls: usize) -> Self {
        self.max_host_calls = max_host_calls;
        self
    }

    /// Returns the host calls one execution may start in total.
    #[must_use]
    pub const fn max_host_calls(&self) -> usize {
        self.max_host_calls
    }

    /// Sets the host calls that may await completion at once.
    #[must_use]
    pub const fn with_max_pending_host_calls(mut self, max_pending_host_calls: usize) -> Self {
        self.max_pending_host_calls = max_pending_host_calls;
        self
    }

    /// Returns the host calls that may await completion at once.
    #[must_use]
    pub const fn max_pending_host_calls(&self) -> usize {
        self.max_pending_host_calls
    }

    /// Sets the synchronous host responses retained before the module copies them.
    #[must_use]
    pub const fn with_max_ready_responses(mut self, max_ready_responses: usize) -> Self {
        self.max_ready_responses = max_ready_responses;
        self
    }

    /// Returns the synchronous host responses retained before the module copies them.
    #[must_use]
    pub const fn max_ready_responses(&self) -> usize {
        self.max_ready_responses
    }

    /// Sets the total bytes of retained synchronous host responses, which then no longer
    /// follow the memory limit.
    #[must_use]
    pub const fn with_max_host_owned_bytes(mut self, max_host_owned_bytes: usize) -> Self {
        self.max_host_owned_bytes = Some(max_host_owned_bytes);
        self
    }

    /// Returns the total bytes of retained synchronous host responses.
    #[must_use]
    pub const fn max_host_owned_bytes(&self) -> usize {
        match self.max_host_owned_bytes {
            Some(bytes) => bytes,
            None => self.max_memory_bytes / self.host_owned_divisor(),
        }
    }

    /// Sets the payload bytes of a main input and of every host request or response, which then
    /// no longer follow the memory limit.
    #[must_use]
    pub const fn with_max_payload_bytes(mut self, max_payload_bytes: usize) -> Self {
        self.max_payload_bytes = Some(max_payload_bytes);
        self
    }

    /// Returns the payload bytes of a main input and of every host request or response.
    #[must_use]
    pub const fn max_payload_bytes(&self) -> usize {
        match self.max_payload_bytes {
            Some(bytes) => bytes,
            None => self.max_memory_bytes / self.payload_divisor(),
        }
    }

    /// Sets the payload bytes of the final result, which then no longer follow the memory limit.
    #[must_use]
    pub const fn with_max_result_bytes(mut self, max_result_bytes: usize) -> Self {
        self.max_result_bytes = Some(max_result_bytes);
        self
    }

    /// Returns the payload bytes of the final result.
    #[must_use]
    pub const fn max_result_bytes(&self) -> usize {
        match self.max_result_bytes {
            Some(bytes) => bytes,
            None => self.max_memory_bytes / self.payload_divisor(),
        }
    }

    /// Sets the recursive depth of a boundary value, including the root value.
    #[must_use]
    pub const fn with_max_nesting(mut self, max_nesting: usize) -> Self {
        self.max_nesting = max_nesting;
        self
    }

    /// Returns the recursive depth of a boundary value, including the root value.
    #[must_use]
    pub const fn max_nesting(&self) -> usize {
        self.max_nesting
    }

    /// Sets the direct entries of one collection in a boundary value.
    #[must_use]
    pub const fn with_max_collection_entries(mut self, max_collection_entries: usize) -> Self {
        self.max_collection_entries = max_collection_entries;
        self
    }

    /// Returns the direct entries of one collection in a boundary value.
    #[must_use]
    pub const fn max_collection_entries(&self) -> usize {
        self.max_collection_entries
    }

    /// Returns the share of memory the host-owned bytes default to, as a divisor.
    const fn host_owned_divisor(&self) -> usize {
        match self.protection {
            ProtectionLevel::Low => 2,
            ProtectionLevel::Standard => 4,
            ProtectionLevel::High => 8,
        }
    }

    /// Returns the share of memory the payload and result bytes default to, as a divisor.
    const fn payload_divisor(&self) -> usize {
        match self.protection {
            ProtectionLevel::Low => 4,
            ProtectionLevel::Standard => 8,
            ProtectionLevel::High => 16,
        }
    }

    /// Returns the boundary value limits of these limits.
    #[must_use]
    pub(crate) const fn boundary_limits(&self) -> BoundaryLimits {
        BoundaryLimits {
            max_payload_bytes: self.max_payload_bytes(),
            max_nesting: self.max_nesting,
            max_collection_entries: self.max_collection_entries,
        }
    }
}

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
impl Default for ExecutionLimits {
    /// Returns the [`ProtectionLevel::Standard`] preset.
    fn default() -> Self {
        Self::preset(ProtectionLevel::Standard)
    }
}

#[cfg(all(test, feature = "server", not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// Derives the memory-dependent limits from the memory limit and the preset.
    #[test]
    fn derives_byte_limits_from_memory() {
        let limits = ExecutionLimits::preset(ProtectionLevel::High).with_max_memory_bytes(64 << 20);
        assert_eq!(limits.max_payload_bytes(), 4 << 20);
        assert_eq!(limits.max_result_bytes(), 4 << 20);
        assert_eq!(limits.max_host_owned_bytes(), 8 << 20);
        assert_eq!(limits.max_host_calls(), 1_000);
        assert_eq!(limits.protection(), ProtectionLevel::High);
    }

    /// Keeps explicitly set byte limits when the memory limit changes afterwards.
    #[test]
    fn keeps_explicit_byte_limits() {
        let limits = ExecutionLimits::default()
            .with_max_payload_bytes(1_000)
            .with_max_memory_bytes(64 << 20);
        assert_eq!(limits.max_payload_bytes(), 1_000);
        assert_eq!(limits.max_result_bytes(), 8 << 20);
        assert_eq!(limits.boundary_limits().max_payload_bytes, 1_000);
    }

    /// Returns the documented standard preset by default.
    #[test]
    fn defaults_to_the_standard_preset() {
        let limits = ExecutionLimits::default();
        assert_eq!(limits, ExecutionLimits::preset(ProtectionLevel::Standard));
        assert_eq!(limits.max_memory_bytes(), 16 << 20);
        assert_eq!(limits.max_fuel(), 10_000_000);
        assert_eq!(limits.timeout(), Duration::from_secs(10));
        assert_eq!(limits.max_module_bytes(), 4 << 20);
        assert_eq!(limits.max_host_calls(), 10_000);
        assert_eq!(limits.max_host_owned_bytes(), 4 << 20);
    }
}
