//! Assemble the release's own Linux test fixtures without relying on an installed source tree.
use std::fmt::Write;
use std::path::PathBuf;

pub fn script() -> String {
    let mut script = String::from(include_str!("research-self-test.sh"));
    let sdk = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| {
            path.join("AgentOS-Discovery-Lab")
                .join("research-025")
                .join("assets")
                .join("frida-gum-devkit-17.5.1-linux-x86_64.tar.xz")
        });
    let sdk_path = sdk.as_deref().and_then(|p| p.to_str()).unwrap_or("");
    // wslpath receives one literal, even if a Windows profile contains a quote.
    writeln!(
        script,
        "\nsdk_windows='{}'",
        sdk_path.replace('\'', "'\\''")
    )
    .unwrap();
    macro_rules! fixture {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!("../../../pilot/checks/research-025/", $name)),
            )
        };
    }
    let sources = [
        ("ebpf-array.c", include_str!("ebpf-array.c")),
        fixture!("probe-target.h"),
        fixture!("probe-target.c"),
        fixture!("probe-observer.c"),
        fixture!("probe-fixture.c"),
        fixture!("preload-target.c"),
        fixture!("preload-library.c"),
        fixture!("preload-fixture.c"),
        fixture!("gum-fixture.c"),
        fixture!("check-frida-gum.sh"),
        fixture!("check-ld-preload.sh"),
        fixture!("check-uprobes.sh"),
    ];
    for (name, source) in sources {
        writeln!(
            script,
            "cat > '{name}' <<'AGENTOS_FIXTURE_EOF'\n{source}\nAGENTOS_FIXTURE_EOF"
        )
        .unwrap();
    }
    // From this point, no test or compiler may consume the script's input stream.
    script.push_str("run_suite </dev/null\n");
    script.replace("\r\n", "\n")
}
