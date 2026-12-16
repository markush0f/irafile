#[path = "../../benches/common/counter.rs"]
mod shared;

pub(super) fn measure<T>(label: &str, work: impl FnMut() -> T) {
    let (calls, retained, peak) = shared::profile(work);
    println!("{label}: {calls} calls, {retained} B retained, {peak} B peak");
}
