//! The configuration of a server runner.

use std::fmt;
use std::sync::Arc;

use crate::module_cache::DEFAULT_MODULE_CACHE_CAPACITY;
use crate::{CompilerStrategy, ExecutionLimits, RunnerTimer, SharedModuleCache};

/// Default native Wasm call-stack bytes of the engine.
pub(crate) const DEFAULT_MAX_WASM_STACK_BYTES: usize = 1024 * 1024;

/// The execution limits and engine settings of one server runner.
///
/// [`ServerRunnerConfig::limits`] applies to every execution of the runner. The other fields
/// configure the engine: runners whose engine settings match share one [`SharedModuleCache`],
/// whatever their limits.
///
/// Every field has a default suited to untrusted ExS source; override the fields an
/// application needs on the value [`Default::default`] returns.
#[derive(Clone)]
#[non_exhaustive]
pub struct ServerRunnerConfig {
    /// Memory, fuel, time and host-resource limits of every execution.
    pub limits: ExecutionLimits,
    /// Code generator that compiles every executed module.
    pub compiler: CompilerStrategy,
    /// Native Wasm call-stack bytes the engine allows; deeper recursion fails with
    /// [`crate::LimitKind::WasmStack`]. Executions run on Wasmtime's 2 MiB async stack, which also
    /// holds the host frames, so keep this well below 2 MiB: at 2 MiB no room is left for host
    /// code, and above 2 MiB the engine cannot be created and every execution fails.
    pub max_wasm_stack_bytes: usize,
    /// Compiled modules a runner without a shared cache keeps for reuse; 0 disables caching.
    pub module_cache_capacity: usize,
    /// Cache of compiled modules shared with other runners, usually every runner of the
    /// application. Create it with [`SharedModuleCache::new`] from a configuration with the same
    /// compiler and Wasm stack size; a cache with other engine settings is ignored.
    pub module_cache: Option<SharedModuleCache>,
    /// Timer that wakes `Host::sleep` and executions at their deadline, usually the timer of
    /// the application's async runtime. Without one, the runner starts a single process-wide
    /// timer thread on first use.
    pub timer: Option<Arc<dyn RunnerTimer>>,
}

impl Default for ServerRunnerConfig {
    /// Returns the standard policy: [`ExecutionLimits::default`], Winch, a 1 MiB Wasm stack and a
    /// private cache of 16 modules.
    fn default() -> Self {
        Self {
            limits: ExecutionLimits::default(),
            compiler: CompilerStrategy::Winch,
            max_wasm_stack_bytes: DEFAULT_MAX_WASM_STACK_BYTES,
            module_cache_capacity: DEFAULT_MODULE_CACHE_CAPACITY,
            module_cache: None,
            timer: None,
        }
    }
}

impl fmt::Debug for ServerRunnerConfig {
    /// Formats every field; the timer shows only whether one is set.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerRunnerConfig")
            .field("limits", &self.limits)
            .field("compiler", &self.compiler)
            .field("max_wasm_stack_bytes", &self.max_wasm_stack_bytes)
            .field("module_cache_capacity", &self.module_cache_capacity)
            .field("module_cache", &self.module_cache)
            .field("timer", &self.timer.as_ref().map(|_| "RunnerTimer"))
            .finish()
    }
}

impl PartialEq for ServerRunnerConfig {
    /// Compares every field; timers and module caches are equal when both are unset or the
    /// same instance.
    fn eq(&self, other: &Self) -> bool {
        self.limits == other.limits
            && self.compiler == other.compiler
            && self.max_wasm_stack_bytes == other.max_wasm_stack_bytes
            && self.module_cache_capacity == other.module_cache_capacity
            && match (&self.module_cache, &other.module_cache) {
                (None, None) => true,
                (Some(left), Some(right)) => left.ptr_eq(right),
                _ => false,
            }
            && match (&self.timer, &other.timer) {
                (None, None) => true,
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                _ => false,
            }
    }
}

impl Eq for ServerRunnerConfig {}
