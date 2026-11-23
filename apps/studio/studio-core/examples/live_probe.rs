//! Manual smoke for the Studio IPC worker (needs a live `abusd`).
//!
//! ```powershell
//! .\target\debug\examples\live_probe.exe [--socket <endpoint>] [--secs 25]
//! ```
//! Prints every `StudioMsg` for the duration: expect `Connecting → Live`,
//! `AppsListed` (bootstrap + one per 5 s refresh), `AppInspected`,
//! `EventBatch` for any emitted topics, and `AppsListed` without the app
//! after it disconnects. No window, no GUI.

use studio_core::ipc::spawn_worker;

fn arg(name: &str, default: &str) -> String {
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == name {
            return it.next().unwrap_or_else(|| default.into());
        }
    }
    default.into()
}

fn main() {
    let endpoint = arg("--socket", &studio_core::framing::default_ipc_endpoint());
    let secs: u64 = arg("--secs", "25").parse().unwrap_or(25);
    let wake: studio_core::ipc::WakeFn = std::sync::Arc::new(|| {});
    let handle = spawn_worker(endpoint.clone(), wake);
    println!("probing {endpoint} for {secs}s …");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut rx = handle.msg_rx;
    while std::time::Instant::now() < deadline {
        match rx.try_recv() {
            Ok(msg) => println!("{msg:?}"),
            Err(_) => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
    println!("\ndone");
}
