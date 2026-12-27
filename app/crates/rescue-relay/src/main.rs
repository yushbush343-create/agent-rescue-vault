#![forbid(unsafe_code)]

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod demo;

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args != ["demo"] {
        eprintln!("usage: rescue-relay demo (local mock only; no external provider request)");
        return std::process::ExitCode::FAILURE;
    }
    #[cfg(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    ))]
    {
        match demo::run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        }
    }
    #[cfg(not(all(
        feature = "provider-openai-host",
        any(target_os = "linux", target_os = "macos")
    )))]
    {
        eprintln!(
            "Local mock demo not enabled; requires Linux/macOS with --features provider-openai-host"
        );
        std::process::ExitCode::FAILURE
    }
}
