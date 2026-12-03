/// Logs stage names, timings, ids and errors only. Never log frames, OCR text, prompts,
/// answers or the API key — callers are responsible for keeping fields to that list.
pub fn init() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,screen_assistant_lib=debug"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}
