//! Execution measurements are observations, not program authority or CPU costs.
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Metrics {
    pub steps: usize,
    pub value_work: usize,
    pub peak_depth: usize,
    pub named_calls: usize,
    pub closure_calls: usize,
    pub native_callbacks: usize,
    pub elapsed_ns: u64,
}
#[derive(Debug)]
pub struct MeasuredRun<E> {
    pub result: Result<Vec<String>, E>,
    pub metrics: Metrics,
}
