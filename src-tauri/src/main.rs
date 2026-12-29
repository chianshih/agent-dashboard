mod agents;
mod cost;
mod git;
mod history;
mod management;
mod models;
mod notes;
mod overview;
mod room;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{ipc::Channel, Manager, State};

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn ChildKiller + Send + Sync>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

type Sessions = Arc<Mutex<HashMap<u32, Session>>>;

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        ..Default::default()
    }
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// Linux appends " (deleted)" to /proc/self/exe when a rebuild replaces
// the running binary. Child CLIs need the installed path, even after a rebuild.
fn dashboard_executable() -> Result<PathBuf, String> {
    use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
    let exe = std::env::current_exe().map_err(error)?;
    let bytes = exe.as_os_str().as_bytes();
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(
        bytes.strip_suffix(b" (deleted)").unwrap_or(bytes),
    ));
    if !path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
        return Err("Dashboard executable unavailable. Finish rebuilding and reopen Main.".into());
    }
    Ok(path.to_owned())
}

const SOCKET: &str = "claude-dashboard";

fn session_name(key: &str) -> Result<String, String> {
    let id = uuid::Uuid::parse_str(key).map_err(error)?;
    Ok(format!("dashboard-{id}"))
}

fn tmux() -> std::process::Command {
    let mut cmd = std::process::Command::new("tmux");
    cmd.env_remove("TMUX").args(["-L", SOCKET]);
    cmd
}

#[tauri::command]
fn running() -> Result<Vec<String>, String> {
    let result = tmux()
        .env("LC_ALL", "C.UTF-8")
        .args(["list-sessions", "-F", "#{session_name}"])
        .output()
        .map_err(error)?;
    parse_sessions(
        result.status.success(),
        &String::from_utf8_lossy(&result.stdout),
        &String::from_utf8_lossy(&result.stderr),
    )
}

fn parse_sessions(success: bool, stdout: &str, stderr: &str) -> Result<Vec<String>, String> {
    if !success {
        let message = stderr.trim();
        // A fresh workspace has no socket. A stopped server can leave one behind.
        if message.starts_with("no server running on ")
            || (message.starts_with("error connecting to ")
                && message.ends_with("(No such file or directory)"))
        {
            return Ok(Vec::new());
        }
        return Err(format!("Could not list tmux sessions: {message}"));
    }
    Ok(stdout
        .lines()
        .filter_map(|line| line.strip_prefix("dashboard-").map(String::from))
        .collect())
}

#[tauri::command]
fn end_session(key: String) -> Result<(), String> {
    let target = session_name(&key)?;
    let result = tmux()
        .args(["kill-session", "-t", &target])
        .output()
        .map_err(error)?;
    if !result.status.success() && running()?.contains(&key) {
        return Err(String::from_utf8_lossy(&result.stderr).to_string());
    }
    Ok(())
}

#[tauri::command]
fn notify_waiting(status: String, name: Option<String>) {
    let text = match status.as_str() {
        "Completed" => "A turn finished.",
        "Report" => "A scheduled project report is ready.",
        "ScheduleError" => "A scheduled check stopped. Review project activity.",
        "Decision" => "Main Agent needs a project decision.",
        "Error" | "Failed" => "A session encountered an error.",
        "Permission" => "A session needs approval.",
        _ => "A session needs your input.",
    };
    let title = name
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect::<String>()
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Agent Dashboard".into());
    std::thread::spawn(move || {
        let _ = std::process::Command::new("notify-send")
            .args(["--", &title, text])
            .status();
    });
}

#[derive(Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Claude,
    Codex,
}

#[derive(serde::Deserialize)]
struct Launch {
    #[serde(rename = "roomProject")]
    room_project: Option<u64>,
    #[serde(rename = "workerProject")]
    worker_project: Option<u64>,
    agent: Option<agents::Agent>,
    #[serde(default)]
    memory: bool,
    provider: Option<Provider>,
    key: String,
    mode: String,
    id: u32,
    path: PathBuf,
    rows: u16,
    cols: u16,
}

#[tauri::command]
fn start(
    launch: Launch,
    output: Channel<Vec<u8>>,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    let Launch {
        room_project,
        worker_project,
        agent,
        memory,
        provider,
        key,
        mode,
        id,
        path,
        rows,
        cols,
    } = launch;
    if !path.is_absolute() || !path.is_dir() {
        return Err("Enter an existing absolute directory path.".into());
    }
    let mut map = sessions.lock().map_err(error)?;
    if map.contains_key(&id) {
        return Err("Session already open".into());
    }
    let pair = native_pty_system()
        .openpty(size(rows, cols))
        .map_err(error)?;
    let mut reader = pair.master.try_clone_reader().map_err(error)?;
    let writer = pair.master.take_writer().map_err(error)?;
    let mut cwd = path.clone();
    let mut cmd = if mode == "shell" {
        let shell = std::env::var_os("SHELL")
            .filter(|p| std::path::Path::new(p).is_absolute())
            .unwrap_or_else(|| "/bin/bash".into());
        let mut cmd = CommandBuilder::new(shell);
        cmd.arg("-i");
        cmd
    } else {
        let target = session_name(&key)?;
        let mut cmd = CommandBuilder::new("tmux");
        cmd.env_remove("TMUX");
        cmd.args(["-L", SOCKET, "-T", "RGB", "-f", "/dev/null"]);
        if mode == "attach" {
            cmd.args(["attach-session", "-t", &target]);
        } else {
            cmd.args(["new-session", "-A", "-s", &target, "--"]);
            let provider = provider.unwrap_or(Provider::Claude);
            let agent = agent.filter(|_| mode == "new");
            let arguments = agent
                .as_ref()
                .map(|a| a.arguments(provider, &path))
                .transpose()?;
            if let Some(project) = worker_project {
                let (directory, cli) = room::chat::launch(project, &path, &key)?;
                cwd = directory;
                cmd.args(cli);
            } else if let Some(a) = agent.filter(|a| a.relay) {
                cmd.arg(crate::dashboard_executable()?);
                cmd.args([
                    "--handoff",
                    &serde_json::to_string(&a).map_err(error)?,
                    &key,
                ]);
            } else {
                let cli_mode = if room_project.is_some() && provider == Provider::Claude {
                    if history::has_transcript(&key) {
                        "resume"
                    } else {
                        "new"
                    }
                } else {
                    mode.as_str()
                };
                match (provider, cli_mode) {
                    (Provider::Claude, "new") => cmd.args(["claude", "--session-id", &key]),
                    (Provider::Claude, "resume") => cmd.args(["claude", "--resume", &key]),
                    (Provider::Codex, "new") => cmd.args(["codex", "--cd", "."]),
                    (Provider::Codex, "resume") => cmd.args(["codex", "resume"]),
                    _ => return Err("Unknown launch mode".into()),
                }
                if let Some(project) = room_project {
                    cmd.args(room::main_arguments(
                        project,
                        &path,
                        &key,
                        provider,
                        cli_mode == "resume",
                    )?);
                } else {
                    cmd.args(room::progress::tab_arguments(&path, provider)?);
                    if let Some(root) = management::notes_root(&path, memory)? {
                        cmd.args(notes::arguments(provider, &root)?);
                    }
                }
                if let Some(args) = arguments {
                    cmd.args(args);
                }
            }
            cmd.args([
                ";",
                "set-option",
                "status",
                "off",
                ";",
                "set-option",
                "mouse",
                "on",
            ]);
        }
        cmd
    };
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    // The dashboard launcher may disable colors for its own logs.
    cmd.env_remove("NO_COLOR");
    cmd.env_remove("TERM_PROGRAM");
    cmd.env_remove("TERM_PROGRAM_VERSION");
    cmd.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(cmd).map_err(error)?;
    map.insert(
        id,
        Session {
            master: pair.master,
            writer,
            child: child.clone_killer(),
        },
    );
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    let sessions = sessions.inner().clone();
    std::thread::spawn(move || {
        let mut bytes = [0; 8192];
        loop {
            match reader.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => {
                    if output.send(bytes[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let session = sessions.lock().unwrap().remove(&id);
        drop(session);
        let _ = output.send(Vec::new());
    });
    Ok(())
}

#[tauri::command]
fn input(id: u32, data: String, sessions: State<'_, Sessions>) -> Result<(), String> {
    let mut map = sessions.lock().map_err(error)?;
    let session = map.get_mut(&id).ok_or("Session ended")?;
    session.writer.write_all(data.as_bytes()).map_err(error)
}

#[tauri::command]
fn resize(id: u32, rows: u16, cols: u16, sessions: State<'_, Sessions>) -> Result<(), String> {
    let map = sessions.lock().map_err(error)?;
    map.get(&id)
        .ok_or("Session ended")?
        .master
        .resize(size(rows, cols))
        .map_err(error)
}

#[tauri::command]
fn stop(id: u32, sessions: State<'_, Sessions>) {
    let session = sessions.lock().unwrap().remove(&id);
    drop(session);
}

#[tauri::command]
async fn choose_project(window: tauri::WebviewWindow) -> Result<Option<PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;

    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose a project folder")
        .blocking_pick_folder()
        .map(|folder| folder.into_path().map_err(error))
        .transpose()
}

#[cfg(target_os = "linux")]
fn desktop_environment(id: &str) {
    // GNOME launches desktop entries without sourcing the interactive shell.
    if let (Some(home), Some(path)) = (std::env::var_os("HOME"), std::env::var_os("PATH")) {
        let bin = PathBuf::from(home).join(".local/bin");
        let mut dirs: Vec<_> = std::env::split_paths(&path).collect();
        if !dirs.contains(&bin) {
            dirs.push(bin);
            if let Ok(path) = std::env::join_paths(dirs) {
                std::env::set_var("PATH", path);
            }
        }
    }
    gtk::glib::set_prgname(Some(id));
    gtk::glib::set_application_name("Agent Dashboard");
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    if matches!(mode.as_deref(), Some("--dashboard-room-mcp" | "--project-memory" | "--room-run")) {
        let mut invoke = || -> Result<(), String> {
            let root = PathBuf::from(args.next().ok_or("Missing data directory")?);
            let project: u64 = args
                .next()
                .ok_or("Missing project")?
                .parse()
                .map_err(error)?;
            let credential = args.next().ok_or("Missing session ID")?;
            if mode.as_deref() != Some("--room-run") {
                room::serve(&root, project, &credential)
            } else {
                room::run(&root, project, &credential)
            }
        };
        if let Err(e) = (invoke)() {
            eprintln!("Project room: {e}");
            std::process::exit(1);
        }
        return;
    }
    if mode.as_deref() == Some("--dashboard-mcp") {
        eprintln!("This Main integration has been replaced by project Main sessions.");
        return;
    }
    if mode.as_deref() == Some("--notes-hook") {
        notes::hook();
        return;
    }
    if mode.as_deref() == Some("--handoff") {
        if let Err(e) = agents::handoff(
            &args.next().unwrap_or_default(),
            &args.next().unwrap_or_default(),
        ) {
            eprintln!("Handoff stopped: {e}\nPress Enter to close.");
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(1);
        }
        return;
    }
    match mode.as_deref() {
        Some("-V" | "--version") => {
            println!("Agent Dashboard {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("-h" | "--help") => {
            println!("Usage: agent-dashboard [--version | --help]\nOpen Agent Dashboard or focus its existing window.");
            return;
        }
        _ => {}
    }
    let context = tauri::generate_context!();
    #[cfg(target_os = "linux")]
    let main_window = Arc::new(std::sync::OnceLock::<tauri::WebviewWindow>::new());
    // Keep activation separate from Tao's GTK application. Tao maps each
    // activation to Init, which would run Tauri's window setup a second time.
    #[cfg(target_os = "linux")]
    let _launcher = {
        use gtk::{gio, prelude::ApplicationExt};
        let id = &context.config().identifier;
        desktop_environment(id);
        let launcher = gio::Application::new(Some(id), gio::ApplicationFlags::empty());
        if let Err(e) = launcher.register(None::<&gio::Cancellable>) {
            eprintln!("Desktop activation unavailable: {e}");
        } else if launcher.is_remote() {
            launcher.activate();
            if let Some(bus) = launcher.dbus_connection() {
                let _ = bus.flush_sync(None::<&gio::Cancellable>);
            }
            return;
        }
        let slot = main_window.clone();
        launcher.connect_activate(move |_| {
            if let Some(main) = slot.get() {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
        });
        launcher
    };
    tauri::Builder::default()
        .setup(move |app| {
            #[cfg(target_os = "linux")]
            if let Some(main) = app.get_webview_window("main") {
                let _ = main_window.set(main);
            }
            management::start();
            room::recover();
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .manage(Sessions::default())
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window.state::<Sessions>().lock().unwrap().clear();
            }
        })
        .invoke_handler(tauri::generate_handler![
            management::manage_projects,
            room::project_room,
            room::project_workers,
            room::room_worker_default,
            models::agent_models,
            cost::daily_cost,
            history::history,
            history::activity,
            git::git_status,
            git::git_diff,
            git::git_branch,
            git::git_show,
            git::git_stage,
            git::git_commit,
            overview::overview,
            history::session_titles,
            history::last_request,
            running,
            end_session,
            notify_waiting,
            choose_project,
            start,
            input,
            resize,
            stop
        ])
        .run(context)
        .expect("Unable to start dashboard");
}

#[cfg(test)]
mod session_tests {
    use super::parse_sessions;

    #[test]
    fn absent_server_is_an_empty_workspace() {
        for message in [
            "error connecting to /tmp/socket (No such file or directory)\n",
            "no server running on /tmp/socket",
        ] {
            assert!(parse_sessions(false, "", message).unwrap().is_empty());
        }
    }

    #[test]
    fn inaccessible_server_is_an_error() {
        let message = "error connecting to /tmp/socket (Operation not permitted)";
        assert!(parse_sessions(false, "", message)
            .unwrap_err()
            .contains(message));
    }

    #[test]
    fn only_dashboard_sessions_are_listed() {
        assert_eq!(
            parse_sessions(true, "other\ndashboard-abc\n", "").unwrap(),
            ["abc"]
        );
    }
}
