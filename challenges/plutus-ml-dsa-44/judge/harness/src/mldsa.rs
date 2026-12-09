//! STUB (Task 2 replaces): the ML-DSA-44 test-case generator.

pub const PK_LEN: usize = 1312;
pub const SIG_LEN: usize = 2420;

/// STUB: a signing key (Task 2 gives it `generate` and `sign`).
pub struct Key {
    pub pk: Vec<u8>,
}

impl Key {
    pub fn sign(&self, _msg: &[u8]) -> Vec<u8> {
        todo!("Task 2")
    }
}
