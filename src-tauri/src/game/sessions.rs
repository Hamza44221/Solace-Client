use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

use serde::Serialize;

use super::LaunchPhase;

#[derive(Default)]
struct InstanceSession {
    phase: Option<LaunchPhase>,
    server: Option<(Instant, String)>,
}

type Sessions = Arc<Mutex<HashMap<String, InstanceSession>>>;

#[derive(Default)]
pub struct LaunchState {
    sessions: Sessions,
    // Versions, libraries, assets and managed Java are shared between profiles.
    pub(super) preparation: tokio::sync::Mutex<()>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveLaunch {
    instance_id: String,
    phase: LaunchPhase,
}

pub(super) struct InstancePermit {
    sessions: Sessions,
    instance_id: String,
}

impl LaunchState {
    pub(super) fn claim(&self, id: &str) -> Result<InstancePermit, String> {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.contains_key(id) {
            return Err("This instance is already running or busy.".into());
        }
        sessions.insert(id.into(), InstanceSession::default());
        Ok(InstancePermit { sessions: Arc::clone(&self.sessions), instance_id: id.into() })
    }

    pub(super) fn active_launches(&self) -> Vec<ActiveLaunch> {
        self.sessions.lock().unwrap().iter().filter_map(|(id, session)| {
            Some(ActiveLaunch { instance_id: id.clone(), phase: session.phase? })
        }).collect()
    }

    pub(super) fn active_server(&self) -> Option<String> {
        self.sessions.lock().unwrap().values().filter_map(|session| session.server.as_ref())
            .max_by_key(|(joined, _)| joined).map(|(_, address)| address.clone())
    }
}

impl InstancePermit {
    pub(super) fn set_phase(&self, phase: LaunchPhase) {
        self.sessions.lock().unwrap().get_mut(&self.instance_id).unwrap().phase = Some(phase);
    }

    pub(super) fn set_server(&self, address: Option<String>) {
        self.sessions.lock().unwrap().get_mut(&self.instance_id).unwrap().server =
            address.map(|address| (Instant::now(), address));
    }
}

impl Drop for InstancePermit {
    fn drop(&mut self) {
        self.sessions.lock().unwrap().remove(&self.instance_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_child_processes_have_independent_sessions() {
        let state = LaunchState::default();
        let first = state.claim("first").unwrap();
        first.set_phase(LaunchPhase::Running);
        let second = state.claim("second").unwrap();
        second.set_phase(LaunchPhase::Running);
        assert!(state.claim("first").is_err());
        let temp = tempfile::tempdir().unwrap();
        let launch = |id: &str| {
            let dir = temp.path().join(id);
            std::fs::create_dir(&dir).unwrap();
            #[cfg(windows)]
            let mut command = {
                let mut command = std::process::Command::new("powershell.exe");
                command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command",
                    "$null = [Console]::ReadLine(); [Console]::WriteLine([Environment]::CurrentDirectory)"]);
                command
            };
            #[cfg(not(windows))]
            let mut command = {
                let mut command = std::process::Command::new("sh");
                command.args(["-c", "read -r input && pwd"]);
                command
            };
            command.current_dir(dir).stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped()).spawn().unwrap()
        };
        let mut a = launch("first");
        let mut b = launch("second");
        assert_ne!(a.id(), b.id());
        assert!(a.try_wait().unwrap().is_none());
        assert!(b.try_wait().unwrap().is_none());
        for (mut process, id) in [(a, "first"), (b, "second")] {
            use std::io::Write;
            writeln!(process.stdin.take().unwrap(), "finish").unwrap();
            let output = process.wait_with_output().unwrap();
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout).trim().ends_with(id));
        }
        first.set_server(Some("first.example.org".into()));
        second.set_server(Some("second.example.org".into()));
        assert_eq!(state.active_server().as_deref(), Some("second.example.org"));
        drop(second);
        assert_eq!(state.active_launches().len(), 1);
        assert_eq!(state.active_server().as_deref(), Some("first.example.org"));
        drop(first);
        assert!(state.active_launches().is_empty());
        assert!(state.active_server().is_none());
    }
}
