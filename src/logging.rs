//! Routes diagnostics to stderr and separate per-run game and engine log files.

use std::{
    backtrace::{Backtrace, BacktraceStatus},
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    panic,
    path::Path,
    process,
    sync::Arc,
};

use bevy::{
    log::{
        tracing_subscriber::{
            filter::{filter_fn, Directive, EnvFilter},
            fmt,
            layer::Layer,
        },
        BoxedFmtLayer, Level, LogPlugin,
    },
    prelude::*,
    render::renderer::RenderAdapterInfo,
};
use directories::ProjectDirs;
use time::{format_description::well_known::Rfc3339, macros::format_description, OffsetDateTime};

// Keep in sync with the Bevy version in Cargo.toml.
const BEVY_VERSION: &str = "0.20.1";
const DEFAULT_LEVEL: Level = Level::WARN;
const DEFAULT_TARGET_FILTER: &str = "trader=info";

/// Configures Bevy logging with Trader's default filters and file outputs.
pub fn plugin() -> LogPlugin {
    LogPlugin {
        level: DEFAULT_LEVEL,
        filter: DEFAULT_TARGET_FILTER.into(),
        fmt_layer: configure_outputs,
        ..default()
    }
}

/// Sets up output routing and records renderer and panic diagnostics in the engine log.
fn configure_outputs(app: &mut App) -> Option<BoxedFmtLayer> {
    let logs = match open_logs() {
        Ok(logs) => logs,
        Err(error) => {
            let _ = writeln!(io::stderr(), "Could not set up file logging: {error}");
            return None;
        }
    };

    app.insert_resource(EngineLog(Arc::clone(&logs.engine)))
        .add_systems(PreStartup, record_renderer);
    record_panics(Arc::clone(&logs.engine));

    let layers: Vec<BoxedFmtLayer> = vec![
        fmt::layer().with_writer(io::stderr).boxed(),
        fmt::layer()
            .with_ansi(false)
            .with_writer(logs.trader)
            .with_filter(filter_fn(|metadata| is_trader_target(metadata.target())))
            .boxed(),
        fmt::layer()
            .with_ansi(false)
            .with_writer(logs.engine)
            .with_filter(filter_fn(|metadata| !is_trader_target(metadata.target())))
            .boxed(),
    ];
    Some(Box::new(layers))
}

fn is_trader_target(target: &str) -> bool {
    target == "trader" || target.starts_with("trader::")
}

struct LogFiles {
    trader: File,
    engine: Arc<File>,
}

fn open_logs() -> io::Result<LogFiles> {
    let project = ProjectDirs::from("", "", "Space Trader").ok_or_else(|| {
        io::Error::other("could not find the per-user application data directory")
    })?;
    let directory = project.data_local_dir().join("logs");
    let started = OffsetDateTime::now_utc();

    create_logs(&directory, started)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", directory.display())))
}

/// Creates a matched pair of files with a unique run ID and writes their startup headers.
fn create_logs(directory: &Path, started: OffsetDateTime) -> io::Result<LogFiles> {
    let timestamp = started
        .format(format_description!(
            "[year][month][day]T[hour][minute][second].[subsecond digits:3]Z"
        ))
        .map_err(io::Error::other)?;
    let base_id = format!("{timestamp}-p{}", process::id());
    fs::create_dir_all(directory)?;

    for suffix in 0..=u32::MAX {
        let run_id = if suffix == 0 {
            base_id.clone()
        } else {
            format!("{base_id}-{suffix}")
        };
        let trader_path = directory.join(format!("trader-{run_id}.log"));
        let engine_path = directory.join(format!("engine-{run_id}.log"));
        let mut trader = match new_log(&trader_path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let mut engine = match new_log(&engine_path) {
            Ok(file) => file,
            Err(error) => {
                // Release only the empty file reserved by this attempt.
                drop(trader);
                fs::remove_file(trader_path)?;
                if error.kind() == io::ErrorKind::AlreadyExists {
                    continue;
                }
                return Err(error);
            }
        };

        let started = started.format(&Rfc3339).map_err(io::Error::other)?;
        let build = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };
        let filter = effective_filter();
        let summary = format!(
            "Run: {run_id}\nStarted: {started}\nSpace Trader: {} ({build})\nFilter: {filter}",
            env!("CARGO_PKG_VERSION")
        );
        writeln!(trader, "{summary}\nFile: {}\n", trader_path.display())?;
        writeln!(
            engine,
            "{summary}\nFile: {}\nBevy: {BEVY_VERSION}\nSystem: {} ({})\n",
            engine_path.display(),
            env::consts::OS,
            env::consts::ARCH,
        )?;
        return Ok(LogFiles {
            trader,
            engine: Arc::new(engine),
        });
    }
    Err(io::Error::other("ran out of log file suffixes"))
}

fn new_log(path: &Path) -> io::Result<File> {
    OpenOptions::new().append(true).create_new(true).open(path)
}

fn effective_filter() -> EnvFilter {
    // Match LogPlugin: environment directives override individual settings; if
    // any directive is malformed, Bevy falls back to the configured defaults.
    let defaults =
        EnvFilter::builder().parse_lossy(format!("{DEFAULT_LEVEL},{DEFAULT_TARGET_FILTER}"));
    let value = env::var(EnvFilter::DEFAULT_ENV).unwrap_or_default();
    value
        .split(',')
        .filter(|directive| !directive.is_empty())
        .try_fold(defaults.clone(), |filter, directive| {
            directive
                .parse::<Directive>()
                .map(|directive| filter.add_directive(directive))
        })
        .unwrap_or(defaults)
}

#[derive(Resource)]
struct EngineLog(Arc<File>);

fn record_renderer(log: Res<EngineLog>, adapter: Option<Res<RenderAdapterInfo>>) {
    let renderer = match adapter {
        Some(adapter) => format!(
            "Renderer: {} ({:?}); driver: {:?}; driver info: {:?}",
            adapter.name, adapter.backend, adapter.driver, adapter.driver_info
        ),
        None => "Renderer: no adapter information available".into(),
    };
    write_engine_diagnostic(&log.0, &renderer);
}

fn record_panics(engine: Arc<File>) {
    let previous_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        let backtrace = Backtrace::capture();
        let message = if backtrace.status() == BacktraceStatus::Captured {
            format!("{panic_info}\n{backtrace}")
        } else {
            panic_info.to_string()
        };
        write_engine_diagnostic(&engine, &message);
        previous_hook(panic_info);
    }));
}

// Startup metadata and panic reports should survive even with RUST_LOG=off.
fn write_engine_diagnostic(mut engine: &File, message: &str) {
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "unknown time".into());
    let line = format!("{timestamp} {message}\n");
    if let Err(error) = engine.write_all(line.as_bytes()) {
        let _ = writeln!(io::stderr(), "Could not write engine diagnostic: {error}");
    }
}
