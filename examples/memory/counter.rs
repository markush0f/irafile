use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Counter;
#[global_allocator]
static ALLOC: Counter = Counter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);

fn record(bytes: usize) {
    CALLS.fetch_add(1, Relaxed);
    let live = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: Se delegan las operaciones a System sin cambiar punteros ni
// alineaciones. Los contadores son atómicos y no asignan memoria.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: El llamante proporciona un layout válido para GlobalAlloc.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: System recibió la reserva original con el mismo layout.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: Se conservan el puntero, layout y tamaño del contrato original.
        let new = unsafe { System.realloc(ptr, layout, size) };
        if !new.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
            record(size);
        }
        new
    }
}

// Este ejemplo se ejecuta en un solo hilo, sin E/S durante la muestra.
pub(super) fn measure<T>(label: &str, mut work: impl FnMut() -> T) {
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    CALLS.store(0, Relaxed);
    let output = black_box(work());
    let calls = CALLS.load(Relaxed);
    let peak = PEAK.load(Relaxed) - base;
    let retained = LIVE.load(Relaxed) - base;
    drop(output);
    assert_eq!(LIVE.load(Relaxed), base);
    println!("{label}: {calls} calls, {retained} B retained, {peak} B peak");
}
