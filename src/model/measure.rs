//! Memoized resource size of value trees.
use std::sync::Arc;

/// Resource size of a value tree: produced units, graph-node count and container height.
/// Containers memoize it so charging a finished value does not re-walk shared contents;
/// every mutation path clears the memo.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Measure {
    pub(crate) units: usize,
    pub(crate) nodes: usize,
    pub(crate) height: usize,
    /// Contains a function or machine, which annotations summarize instead of copying.
    pub(crate) opaque: bool,
}
/// Shared by clones of one container (they have identical contents, so one computation
/// serves all references); a mutating handle replaces it with a fresh cell.
#[derive(Clone, Debug, Default)]
pub(crate) struct Measured(Arc<std::sync::OnceLock<Measure>>);
impl Measured {
    /// The memoized measure, computed by `measure` on first use.
    pub(crate) fn get_or_init(&self, measure: impl FnOnce() -> Measure) -> Measure {
        *self.0.get_or_init(measure)
    }
}
