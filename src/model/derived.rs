//! An opaque memo slot for one value derived from its owner, typed by its single reader.
use std::any::{Any, TypeId};
use std::sync::OnceLock;

/// A graph's memo of pure functions of its nodes. Its contents are typed by `graph/derived.rs`,
/// which alone fills and reads it, so the model need not depend on the graph algorithms.
/// Lazily built; reset by every mutation. Clones start empty; equality and debug output
/// ignore it.
#[derive(Default)]
pub(crate) struct Derived(OnceLock<(TypeId, Box<dyn Any + Send + Sync>)>);

impl Derived {
    pub(crate) fn reset(&mut self) {
        self.0.take();
    }

    /// The memo, built by `init` on first use. Every reader asks for the same type `T`.
    pub(crate) fn get_or_init<T: Any + Send + Sync>(&self, init: impl FnOnce() -> T) -> &T {
        let (stored, memo) = self.0.get_or_init(|| (TypeId::of::<T>(), Box::new(init())));
        assert!(*stored == TypeId::of::<T>(), "one memo type per graph");
        // SAFETY: `stored` is the `TypeId` of the boxed value, recorded when it was created and
        // checked just above, so the box holds a `T`. This is `downcast_ref` without its
        // dynamic `type_id` call, which measured about 3% of instructions on call-heavy
        // speed workloads because every graph query reads the memo.
        unsafe { &*(memo.as_ref() as *const (dyn Any + Send + Sync) as *const T) }
    }
}
impl Clone for Derived {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl PartialEq for Derived {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for Derived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Derived")
    }
}
