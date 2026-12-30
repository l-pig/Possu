//! Only compiled-in adapters may start a native screen tool. JSON and Wasm
//! packages never supply a handler, executable path or process arguments.
use possu_core::commands::Command;
pub struct Tool {
    pub command: Command,
    run: fn(),
}
#[cfg(feature = "capture")]
const TOOLS: &[Tool] = &[
    Tool {
        command: Command::Ruler,
        run: crate::run_ruler,
    },
    Tool {
        command: Command::Screenshot,
        run: crate::run_capture,
    },
    Tool {
        command: Command::Recordings,
        run: crate::run_recordings,
    },
    Tool {
        command: Command::Sampler,
        run: crate::run_sampler,
    },
];
#[cfg(not(feature = "capture"))]
const TOOLS: &[Tool] = &[];
pub fn resolve(command: Command) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.command == command)
}
impl Tool {
    pub fn run(&self) {
        (self.run)()
    }
    pub fn launch(&self) -> std::io::Result<()> {
        self.spawn().map(drop)
    }
    pub fn spawn(&self) -> std::io::Result<std::process::Child> {
        let flag = self
            .command
            .argument()
            .ok_or(std::io::ErrorKind::Unsupported)?;
        std::process::Command::new(std::env::current_exe()?)
            .arg(flag)
            .spawn()
    }
}
#[test]
fn native_adapters_match_the_build() {
    for c in Command::ALL {
        assert_eq!(
            resolve(c).is_some(),
            cfg!(feature = "capture") && c.argument().is_some()
        );
    }
}
