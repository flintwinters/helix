//! The node-keyed hasher behind evaluator memo tables.
/// Multiplicative hasher for small integer keys (node ids, depths). Lookups on these keys
/// run once per evaluated node; SipHash dominated them. Iteration order is never
/// observable: every consumer sorts (see snapshot and inspection).
#[derive(Default, Clone, Copy)]
pub(crate) struct NodeHasher(u64);
impl std::hash::Hasher for NodeHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte as u64);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}
pub(crate) type NodeHash = std::hash::BuildHasherDefault<NodeHasher>;
