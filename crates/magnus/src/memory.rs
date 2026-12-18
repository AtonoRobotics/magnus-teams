//! Giving freed memory back to the system after the few jobs that read the
//! whole log at once: the start and the daily backup. glibc's allocator
//! keeps what such a job frees for itself, so each backup raised the
//! server's memory by gigabytes for good (2026-12-11 to 12-14: about 5 GB a
//! day, until the fourth backup ran the machine out of memory).

/// Return the memory this process has freed to the system.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim only releases free pages of glibc's own heaps; it
    // takes no pointer and is safe to call from any thread at any time.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;

    const FREED_BYTES: usize = 512 << 20;
    const BLOCK_BYTES: usize = 512;
    const MUST_RETURN_BYTES: u64 = 256 << 20;

    /// Small blocks freed below one still in use stay with the allocator
    /// (as the backup's did) until they are given back.
    #[test]
    fn freed_memory_goes_back_to_the_system() {
        let blocks: Vec<Vec<u8>> = (0..FREED_BYTES / BLOCK_BYTES).map(|i| vec![(i % 251) as u8; BLOCK_BYTES]).collect();
        let pin = vec![1u8; BLOCK_BYTES];
        drop(blocks);
        let held = resident_bytes().expect("resident memory");
        give_back();
        let after = resident_bytes().expect("resident memory");
        assert!(after + MUST_RETURN_BYTES < held, "{held} bytes resident before, {after} after: the freed memory stayed");
        assert_eq!(pin[0], 1);
    }
}

/// This process's resident memory in bytes, where the system says.
pub fn resident_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?;
    Some(kb * 1024)
}
