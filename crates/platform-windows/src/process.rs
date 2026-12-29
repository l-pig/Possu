use possu_core::process::{Counters, Memory};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{ProcessStatus::*, Threading::*},
};

pub fn memory() -> Option<Memory> {
    let mut mem = PROCESS_MEMORY_COUNTERS_EX2 {
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    let size = std::mem::size_of_val(&mem) as u32;
    // EX is a prefix of EX2. Older systems may reject the extended size
    // or leave the extra field untouched. Never substitute private commit.
    let read = |m: &mut PROCESS_MEMORY_COUNTERS_EX2, n| unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (m as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
            n,
        ) != 0
    };
    let extended = read(&mut mem, size);
    if !extended
        && !read(
            &mut mem,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    {
        return None;
    }
    Some(Memory {
        private_ws: (extended
            && mem.PrivateWorkingSetSize <= mem.WorkingSetSize
            && mem.PrivateWorkingSetSize != 0)
            .then_some(mem.PrivateWorkingSetSize as u64),
        total_ws: mem.WorkingSetSize as u64,
        peak_ws: mem.PeakWorkingSetSize as u64,
        commit: mem.PrivateUsage as u64,
    })
}
fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}
pub fn counters() -> Counters {
    let mut start = FILETIME::default();
    let mut end = FILETIME::default();
    let mut user = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut io = IO_COUNTERS::default();
    // These synchronous queries use the current process pseudo-handle.
    unsafe {
        let p = GetCurrentProcess();
        let ok = GetProcessTimes(p, &mut start, &mut end, &mut kernel, &mut user) != 0;
        Counters {
            at: Instant::now(),
            ticks: ok.then(|| ticks(kernel) + ticks(user)),
            uptime: ok.then(|| possu_core::time::elapsed(ticks(start))),
            io: (GetProcessIoCounters(p, &mut io) != 0)
                .then_some((io.ReadTransferCount, io.WriteTransferCount)),
            memory: memory(),
        }
    }
}

pub fn trim_working_set() {
    // SAFETY: the pseudo-handle refers to this process and needs no close.
    unsafe {
        K32EmptyWorkingSet(GetCurrentProcess());
    }
}
