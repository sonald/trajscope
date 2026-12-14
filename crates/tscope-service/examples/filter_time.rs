//! How long the session list's filter takes in process: `cargo run --release -p tscope-service
//! --example filter_time -- <index dir>` (prints milliseconds and counts only).
fn main() -> anyhow::Result<()> {
    let data = std::path::PathBuf::from(std::env::args().nth(1).expect("index dir"));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
    for f in [tscope_service::filter::Filter::default(), tscope_service::filter::Filter::everything()] {
        let t = std::time::Instant::now();
        let (c, kept) = tscope_service::filter::apply(&data, &f, now)?;
        println!("{} ms: {} projects, {} kept", t.elapsed().as_millis(), c.projects.len(), kept.len());
    }
    Ok(())
}
