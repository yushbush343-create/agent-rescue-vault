#![forbid(unsafe_code)]

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod demo;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod tls_demo_cli;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod private_preflight_cli;

fn private_plan_path(args: &[std::ffi::OsString]) -> Option<&std::path::Path> {
    if args.len() != 3 || args[0] != "review-private" || args[1] != "--plan" || args[2].is_empty() {
        return None;
    }
    Some(std::path::Path::new(&args[2]))
}

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|value| value == "review-private") {
        let Some(path) = private_plan_path(&args) else {
            eprintln!(
                "usage: rescue-relay review-private --plan PATH (offline catalog-mock review only)"
            );
            return std::process::ExitCode::FAILURE;
        };
        #[cfg(all(
            feature = "provider-openai-host",
            any(target_os = "linux", target_os = "macos")
        ))]
        {
            return match private_preflight_cli::run(path, &mut std::io::stdout().lock()) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        #[cfg(not(all(
            feature = "provider-openai-host",
            any(target_os = "linux", target_os = "macos")
        )))]
        {
            let _ = path;
            eprintln!(
                "Private relay review unavailable; requires Linux/macOS with --features provider-openai-host"
            );
            return std::process::ExitCode::FAILURE;
        }
    }
    if args.first().is_some_and(|value| {
        value == "demo-tls" || value == "demo-pairing-tls" || value == "demo-provisioning-tls"
    }) {
        if args.len() != 7
            || args[1] != "--test-ca-der"
            || args[3] != "--test-cert-der"
            || args[5] != "--test-key-der"
        {
            eprintln!(
                "usage: rescue-relay demo-tls|demo-pairing-tls|demo-provisioning-tls --test-ca-der PATH --test-cert-der PATH --test-key-der PATH (synthetic TLS fixtures only)"
            );
            return std::process::ExitCode::FAILURE;
        }
        #[cfg(all(
            feature = "provider-openai-host",
            any(target_os = "linux", target_os = "macos")
        ))]
        {
            use std::path::Path;
            return match tls_demo_cli::run(
                Path::new(&args[2]),
                Path::new(&args[4]),
                Path::new(&args[6]),
                if args[0] == "demo-provisioning-tls" {
                    tls_demo_cli::DemoKind::Provisioning
                } else if args[0] == "demo-pairing-tls" {
                    tls_demo_cli::DemoKind::Pairing
                } else {
                    tls_demo_cli::DemoKind::Mock
                },
            ) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        #[cfg(not(all(
            feature = "provider-openai-host",
            any(target_os = "linux", target_os = "macos")
        )))]
        {
            eprintln!("Local TLS mock demo not enabled");
            return std::process::ExitCode::FAILURE;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::private_plan_path;
    use std::ffi::OsString;

    #[test]
    fn review_command_requires_only_explicit_plan_path() {
        let parse = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            private_plan_path(&parse(&["review-private", "--plan", "review.json"])),
            Some(std::path::Path::new("review.json"))
        );
        for args in [
            vec!["review-private"],
            vec!["review-private", "--plan", ""],
            vec!["review-private", "--plan"],
            vec!["review-private", "review.json"],
            vec!["review-private", "--plan", "review.json", "--run"],
            vec!["run-private", "--plan", "review.json"],
            vec!["review-private", "--token", "not accepted"],
        ] {
            assert!(private_plan_path(&parse(&args)).is_none());
        }
    }
}
