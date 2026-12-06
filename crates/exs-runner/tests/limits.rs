//! Native Wasmtime and generic runner resource-policy integration tests.

mod support;

use std::time::Duration;
use std::{sync::mpsc, thread};

use exs_abi::ExsValue;
use exs_runner::{
    ExecutionCancellation, ExecutionLimits, ExecutionOptions, LimitKind, ProtectionLevel,
    RunnerError, ServerRunner, ServerRunnerConfig, SharedModuleCache,
};
use support::{block_on, compile_source, runner_test_module};

/// Creates a runner with one explicit public execution policy.
fn runner(
    max_memory_bytes: usize,
    max_fuel: u64,
    timeout: Duration,
    protection: ProtectionLevel,
) -> ServerRunner {
    ServerRunner::new({
        let mut options = ServerRunnerConfig::default();
        options.limits = ExecutionLimits::preset(protection)
            .with_max_memory_bytes(max_memory_bytes)
            .with_max_fuel(max_fuel)
            .with_timeout(timeout);
        options
    })
}

/// Rejects a module whose initial linear memory exceeds the runner memory budget.
#[test]
fn rejects_wasm_memory_over_the_configured_limit() {
    let wasm = runner_test_module(2, "", "i32.const 0");
    let runner = runner(
        64 * 1024,
        10_000_000,
        Duration::from_secs(10),
        ProtectionLevel::Standard,
    );
    let result = block_on(runner.execute(wasm.as_bytes(), "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Memory))
    ));
}

/// Rejects an oversized module before native compilation begins.
#[test]
fn rejects_wasm_over_the_derived_module_size_limit() {
    let wasm = vec![0; 4 * 1024 * 1024 + 1];
    let runner = runner(
        16 * 1024 * 1024,
        10_000_000,
        Duration::from_secs(10),
        ProtectionLevel::High,
    );
    let result = block_on(runner.execute(&wasm, "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Module))
    ));
}

/// Rejects guest instruction execution once Wasmtime consumes the fuel budget.
#[test]
fn rejects_execution_after_the_configured_fuel_budget() {
    let compiled = compile_source("fn main() -> Int { ret 1; }");
    let runner = runner(
        16 * 1024 * 1024,
        1,
        Duration::from_secs(10),
        ProtectionLevel::Standard,
    );
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Fuel))
    ));
}

/// Interrupts an executing guest loop once the root execution reaches its deadline.
#[test]
fn rejects_guest_execution_after_the_configured_timeout() {
    let compiled = compile_source("fn main() { while true {} }");
    let runner = runner(
        16 * 1024 * 1024,
        u64::MAX,
        Duration::from_millis(10),
        ProtectionLevel::Standard,
    );
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Timeout))
    ));
}

/// Interrupts an active guest loop when the caller requests cancellation.
#[test]
fn cancels_an_active_guest_execution() {
    let compiled = compile_source(
        r#"
        fn main() {
            let started = Host::call("started");
            while started == None {}
        }
        "#,
    );
    let (started_sender, started_receiver) = mpsc::channel();
    let mut runner = runner(
        16 * 1024 * 1024,
        u64::MAX,
        Duration::from_secs(1),
        ProtectionLevel::Standard,
    );
    assert!(
        runner
            .registry_mut()
            .fn_sync_raw("started", move |_| {
                let _ = started_sender.send(());
                ExsValue::None
            })
            .is_ok()
    );
    let cancellation = ExecutionCancellation::new();
    let options = ExecutionOptions::with_cancellation(&cancellation);
    let execution = thread::spawn(move || {
        block_on(runner.execute_with(&compiled.wasm, "main", &[], &options))
            .map(|report| report.value)
    });
    started_receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("guest execution did not reach the synchronization host call");
    cancellation.cancel();
    let result = execution.join().expect("guest execution thread panicked");
    assert!(matches!(result, Err(RunnerError::Cancelled)));
}

/// Bounds a pending asynchronous host call by the public execution timeout.
#[test]
fn rejects_pending_host_call_after_the_configured_timeout() {
    let compiled = compile_source("fn main() { Host::call(\"wait\"); }");
    let mut runner = runner(
        16 * 1024 * 1024,
        10_000_000,
        Duration::from_millis(10),
        ProtectionLevel::Standard,
    );
    assert!(
        runner
            .registry_mut()
            .fn_async_raw("wait", |_| std::future::pending::<ExsValue>())
            .is_ok()
    );
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Timeout))
    ));
}

/// Rejects a table whose initial allocation exceeds the high-protection budget.
#[test]
fn rejects_wasm_table_over_the_derived_limit() {
    let wasm = runner_test_module(1, "(table 4097 funcref)", "i32.const 0");
    let runner = runner(
        16 * 1024 * 1024,
        10_000_000,
        Duration::from_secs(10),
        ProtectionLevel::High,
    );
    let result = block_on(runner.execute(wasm.as_bytes(), "main", &[]));
    assert!(result.is_err());
}

/// Rejects multiple linear memories to keep public memory accounting exact.
#[test]
fn rejects_wasm_with_multiple_memories() {
    let wasm = runner_test_module(1, "(memory 1)", "i32.const 0");
    let runner = ServerRunner::default();
    let result = block_on(runner.execute(wasm.as_bytes(), "main", &[]));
    assert!(result.is_err());
}

/// Runs ordinary ExS output under every supported protection profile.
#[test]
fn executes_compiled_exs_with_every_protection_level() {
    let compiled = compile_source("fn main() -> Int { ret 42; }");
    for protection in [
        ProtectionLevel::Low,
        ProtectionLevel::Standard,
        ProtectionLevel::High,
    ] {
        let runner = runner(
            16 * 1024 * 1024,
            10_000_000,
            Duration::from_secs(10),
            protection,
        );
        let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
        assert!(matches!(result, Ok(ExsValue::Int(42))));
    }
}

/// Keeps malformed Wasm modules on the technical runner-error path.
#[test]
fn reports_malformed_wasm_as_a_runner_error() {
    let runner = ServerRunner::default();
    let cancellation = ExecutionCancellation::new();
    assert!(
        block_on(runner.execute_with(
            &[0],
            "main",
            &[],
            &ExecutionOptions::with_cancellation(&cancellation)
        ))
        .map(|report| report.value)
        .is_err()
    );
}

/// Rejects a valid Wasm module that cannot participate in runner task metering.
#[test]
fn rejects_modules_missing_runner_task_metering_imports() {
    let runner = ServerRunner::default();
    let cancellation = ExecutionCancellation::new();
    let empty_wasm_module = [0, 97, 115, 109, 1, 0, 0, 0];
    let result = block_on(runner.execute_with(
        &empty_wasm_module,
        "main",
        &[],
        &ExecutionOptions::with_cancellation(&cancellation),
    ))
    .map(|report| report.value);
    assert!(matches!(result, Err(RunnerError::Abi(message)) if message.contains("task-metering")));
}

/// Yields to the executor while guest code runs, so a busy loop does not block the thread that
/// polls it, and still ends at the timeout.
#[test]
fn yields_to_the_executor_while_guest_code_runs() {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    let compiled = compile_source("fn main() { while true {} }");
    let runner = runner(
        16 * 1024 * 1024,
        u64::MAX,
        Duration::from_millis(200),
        ProtectionLevel::Standard,
    );
    let mut execution = pin!(runner.execute(&compiled.wasm, "main", &[]));
    let mut context = Context::from_waker(Waker::noop());
    let mut yields = 0_u32;
    let result = loop {
        match execution.as_mut().poll(&mut context) {
            Poll::Ready(result) => break result,
            Poll::Pending => yields += 1,
        }
    };
    assert!(yields > 1, "the busy loop never yielded");
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Timeout))
    ));
}

/// Times out many executions waiting on host futures at once, which the shared timer wakes
/// without a thread per execution.
#[test]
fn times_out_many_pending_executions_together() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};

    let compiled = compile_source("fn main() { Host::call(\"wait\"); }");
    let mut runner = runner(
        16 * 1024 * 1024,
        10_000_000,
        Duration::from_millis(50),
        ProtectionLevel::Standard,
    );
    assert!(
        runner
            .registry_mut()
            .fn_async_raw("wait", |_| std::future::pending::<ExsValue>())
            .is_ok()
    );
    let mut executions: Vec<Pin<Box<dyn Future<Output = _>>>> = (0..200)
        .map(|_| {
            Box::pin(runner.execute(&compiled.wasm, "main", &[]))
                as Pin<Box<dyn Future<Output = _>>>
        })
        .collect();
    let mut context = Context::from_waker(Waker::noop());
    let mut timeouts = 0;
    while !executions.is_empty() {
        executions.retain_mut(|execution| match execution.as_mut().poll(&mut context) {
            Poll::Ready(result) => {
                assert!(matches!(
                    result,
                    Err(RunnerError::LimitExceeded(LimitKind::Timeout))
                ));
                timeouts += 1;
                false
            }
            Poll::Pending => true,
        });
        thread::yield_now();
    }
    assert_eq!(timeouts, 200);
}

/// Timer that records every requested deadline and completes at once.
#[derive(Default)]
struct ImmediateTimer {
    /// Deadlines requested so far.
    deadlines: std::sync::Mutex<Vec<std::time::Instant>>,
}

impl exs_runner::RunnerTimer for ImmediateTimer {
    /// Records `deadline` and returns a completed future.
    fn sleep_until(
        &self,
        deadline: std::time::Instant,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        if let Ok(mut deadlines) = self.deadlines.lock() {
            deadlines.push(deadline);
        }
        Box::pin(std::future::ready(()))
    }
}

/// Creates a runner with a 10 second timeout that uses `timer`.
fn runner_with_timer(timer: std::sync::Arc<ImmediateTimer>) -> ServerRunner {
    ServerRunner::new({
        let mut options = ServerRunnerConfig::default();
        options.limits = ExecutionLimits::default().with_timeout(Duration::from_secs(10));
        options.timer = Some(timer);
        options
    })
}

/// Wakes `Host::sleep` with the configured timer, capped at the execution deadline.
#[test]
fn host_sleep_uses_the_configured_timer() {
    let compiled =
        compile_source("fn main() -> Int { Host::sleep(Duration::seconds(60)); ret 42; }");
    let timer = std::sync::Arc::new(ImmediateTimer::default());
    let runner = runner_with_timer(timer.clone());
    let started = std::time::Instant::now();
    let report = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(matches!(report, Ok(ExsValue::Int(42))));
    let deadlines = timer
        .deadlines
        .lock()
        .map(|d| d.clone())
        .unwrap_or_default();
    assert_eq!(deadlines.len(), 1);
    assert!(deadlines[0] <= started + Duration::from_secs(11));
}

/// Ends an execution waiting for a host operation when the configured timer signals the
/// deadline.
#[test]
fn configured_timer_signals_the_deadline_of_pending_host_calls() {
    let compiled = compile_source("fn main() { Host::call(\"wait\"); }");
    let timer = std::sync::Arc::new(ImmediateTimer::default());
    let mut runner = runner_with_timer(timer.clone());
    assert!(
        runner
            .registry_mut()
            .fn_async_raw("wait", |_| std::future::pending::<ExsValue>())
            .is_ok()
    );
    let started = std::time::Instant::now();
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(matches!(
        result,
        Err(RunnerError::LimitExceeded(LimitKind::Timeout))
    ));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(timer.deadlines.lock().map(|d| d.len()).unwrap_or(0), 1);
}

/// Collects garbage when the image of a result does not fit next to it.
#[test]
fn collects_garbage_to_make_room_for_a_result_image() {
    let compiled = compile_source(
        r#"
        fn main() -> String {
            let index = 0;
            while index < 20 {
                let garbage = "x".repeat(524288);
                index = index + 1;
            }
            ret "y".repeat(200000);
        }
        "#,
    );
    let runner = runner(
        3 * 1024 * 1024,
        u64::MAX,
        Duration::from_secs(20),
        ProtectionLevel::Standard,
    );
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(
        matches!(&result, Ok(ExsValue::String(text)) if text.len() == 200_000),
        "{:?}",
        result.map(|_| ())
    );
}

/// Reports the memory limit for a result whose image does not fit next to the live value.
#[test]
fn reports_the_memory_limit_when_a_result_image_does_not_fit() {
    let compiled = compile_source(r#"fn main() -> String { ret "x".repeat(3145728); }"#);
    let runner = runner(
        4 * 1024 * 1024,
        u64::MAX,
        Duration::from_secs(20),
        ProtectionLevel::Standard,
    );
    let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
    assert!(
        matches!(result, Err(RunnerError::LimitExceeded(LimitKind::Memory))),
        "{:?}",
        result.map(|_| ())
    );
}

/// Returns a runner whose `ping` host function answers every call with 1.
fn runner_with_ping(config: ServerRunnerConfig) -> ServerRunner {
    let mut runner = ServerRunner::new(config);
    assert!(
        runner
            .registry_mut()
            .fn_sync_raw("ping", |_: Vec<ExsValue>| ExsValue::Int(1))
            .is_ok()
    );
    runner
}

/// Stops an execution at an explicitly configured host-call limit.
#[test]
fn rejects_host_calls_over_an_explicit_limit() {
    let compiled = compile_source(
        "fn main() -> Int { let sum = 0; for i in 0..3 { sum = sum + Host::call(\"ping\"); } ret sum; }",
    );
    let execute = |max_host_calls| {
        let mut config = ServerRunnerConfig::default();
        config.limits = ExecutionLimits::default().with_max_host_calls(max_host_calls);
        block_on(runner_with_ping(config).execute(&compiled.wasm, "main", &[]))
    };
    assert!(matches!(execute(3), Ok(ExsValue::Int(3))));
    assert!(matches!(
        execute(2),
        Err(RunnerError::LimitExceeded(LimitKind::HostCalls))
    ));
}

/// Shares one module cache between runners with different execution limits.
#[test]
fn shares_the_module_cache_across_different_limits() {
    let cache = SharedModuleCache::new(&ServerRunnerConfig::default());
    for (value, limits) in [
        (
            41,
            ExecutionLimits::preset(ProtectionLevel::Low).with_max_fuel(1_000_000_000),
        ),
        (
            42,
            ExecutionLimits::preset(ProtectionLevel::High)
                .with_max_memory_bytes(64 << 20)
                .with_timeout(Duration::from_secs(30)),
        ),
    ] {
        let compiled = compile_source(&format!("fn main() -> Int {{ ret {value}; }}"));
        let mut config = ServerRunnerConfig::default();
        config.limits = limits;
        config.module_cache = Some(cache.clone());
        let runner = ServerRunner::new(config);
        let result = block_on(runner.execute(&compiled.wasm, "main", &[]));
        assert!(matches!(result, Ok(ExsValue::Int(found)) if found == value));
    }
    // Each runner compiled its module into the shared cache.
    assert_eq!(cache.len(), 2);
}
