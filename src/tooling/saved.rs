//! Saved machines: disk checkpoints (`snapshots`), what a saved machine needs from its
//! environment (`dependencies`), coordinated promised systems (`peers`) and their shared
//! recovery limits (`recovery`).
pub mod dependencies;
pub mod peers;
mod recovery;
pub mod snapshots;
