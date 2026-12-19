// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Actor-based process manager for local `p2poolv2` node binaries.

use crate::error::ControlError;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::{info, warn};

/// Maximum number of log lines retained in memory per node.
const LOG_BUFFER_CAPACITY: usize = 500;
/// Capacity of each node's broadcast log channel.
const LOG_BROADCAST_CAPACITY: usize = 256;
/// Command channel capacity for the process manager actor.
const COMMAND_CHANNEL_CAPACITY: usize = 64;

/// A single captured stdout/stderr line from a managed process.
#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub timestamp_ms: u64,
    pub stream: String,
    pub line: String,
}

/// Runtime status of a managed `p2poolv2` node.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NodeRuntimeStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub uptime_secs: Option<u64>,
    pub last_exit_code: Option<i32>,
}

/// Subscription result: historical ring-buffer snapshot plus live broadcast.
pub struct LogSubscription {
    pub history: Vec<LogLine>,
    pub receiver: broadcast::Receiver<LogLine>,
}

enum ProcessCommand {
    Start {
        node_id: String,
        config_path: PathBuf,
        reply: oneshot::Sender<Result<NodeRuntimeStatus, ControlError>>,
    },
    Stop {
        node_id: String,
        reply: oneshot::Sender<Result<NodeRuntimeStatus, ControlError>>,
    },
    Restart {
        node_id: String,
        config_path: PathBuf,
        reply: oneshot::Sender<Result<NodeRuntimeStatus, ControlError>>,
    },
    AllStatuses {
        reply: oneshot::Sender<HashMap<String, NodeRuntimeStatus>>,
    },
    IsRunning {
        node_id: String,
        reply: oneshot::Sender<bool>,
    },
    SubscribeLogs {
        node_id: String,
        reply: oneshot::Sender<LogSubscription>,
    },
    AppendLog {
        node_id: String,
        entry: LogLine,
    },
    ShutdownAll {
        reply: oneshot::Sender<()>,
    },
}

struct ManagedProcess {
    child: Option<Child>,
    started_at: Option<Instant>,
    last_exit_code: Option<i32>,
    log_buffer: VecDeque<LogLine>,
    log_sender: broadcast::Sender<LogLine>,
}

impl ManagedProcess {
    fn new() -> Self {
        let (log_sender, _) = broadcast::channel(LOG_BROADCAST_CAPACITY);
        Self {
            child: None,
            started_at: None,
            last_exit_code: None,
            log_buffer: VecDeque::with_capacity(LOG_BUFFER_CAPACITY),
            log_sender,
        }
    }

    fn refresh_status(&mut self) -> NodeRuntimeStatus {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(exit_status)) => {
                    self.last_exit_code = exit_status.code();
                    self.child = None;
                    self.started_at = None;
                }
                Ok(None) => {
                    let uptime_secs = self.started_at.map(|started| started.elapsed().as_secs());
                    return NodeRuntimeStatus {
                        running: true,
                        pid: child.id(),
                        uptime_secs,
                        last_exit_code: self.last_exit_code,
                    };
                }
                Err(error) => {
                    warn!("failed to poll child process: {error}");
                    self.child = None;
                    self.started_at = None;
                }
            }
        }
        NodeRuntimeStatus {
            running: false,
            pid: None,
            uptime_secs: None,
            last_exit_code: self.last_exit_code,
        }
    }

    fn push_log(&mut self, entry: LogLine) {
        if self.log_buffer.len() >= LOG_BUFFER_CAPACITY {
            self.log_buffer.pop_front();
        }
        self.log_buffer.push_back(entry.clone());
        let _ = self.log_sender.send(entry);
    }
}

/// Cloneable handle to the `ProcessManager` actor.
#[derive(Clone)]
pub struct ProcessManagerHandle {
    sender: mpsc::Sender<ProcessCommand>,
}

impl ProcessManagerHandle {
    /// Spawn the background process manager actor.
    pub fn spawn(workspace_dir: PathBuf, explicit_binary: Option<PathBuf>) -> Self {
        let (sender, receiver) = mpsc::channel(COMMAND_CHANNEL_CAPACITY);
        let self_sender = sender.clone();
        tokio::spawn(run_process_actor(
            workspace_dir,
            explicit_binary,
            receiver,
            self_sender,
        ));
        Self { sender }
    }

    /// Start a managed `p2poolv2` node.
    pub async fn start_node(
        &self,
        node_id: String,
        config_path: PathBuf,
    ) -> Result<NodeRuntimeStatus, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::Start {
                node_id,
                config_path,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))?
    }

    /// Stop a managed `p2poolv2` node.
    pub async fn stop_node(&self, node_id: String) -> Result<NodeRuntimeStatus, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::Stop {
                node_id,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))?
    }

    /// Restart a managed `p2poolv2` node.
    pub async fn restart_node(
        &self,
        node_id: String,
        config_path: PathBuf,
    ) -> Result<NodeRuntimeStatus, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::Restart {
                node_id,
                config_path,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))?
    }

    /// Return current runtime status for all tracked nodes.
    pub async fn all_statuses(&self) -> Result<HashMap<String, NodeRuntimeStatus>, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::AllStatuses { reply: reply_tx })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))
    }

    /// Check if a specific node is currently running.
    pub async fn is_running(&self, node_id: String) -> Result<bool, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::IsRunning {
                node_id,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))
    }

    /// Subscribe to a node's log history and live stream.
    pub async fn subscribe_logs(&self, node_id: String) -> Result<LogSubscription, ControlError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.sender
            .send(ProcessCommand::SubscribeLogs {
                node_id,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ControlError::Internal("process manager stopped".to_string()))?;
        reply_rx
            .await
            .map_err(|_| ControlError::Internal("process manager dropped reply".to_string()))
    }

    /// Terminate all spawned child processes during Control Center shutdown.
    pub async fn shutdown_all(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .sender
            .send(ProcessCommand::ShutdownAll { reply: reply_tx })
            .await
            .is_ok()
        {
            let _ = reply_rx.await;
        }
    }
}

/// Resolve the compiled `p2poolv2` binary path.
pub fn resolve_p2pool_binary(
    workspace_dir: &Path,
    explicit_binary: Option<&Path>,
) -> Result<PathBuf, ControlError> {
    if let Some(path) = explicit_binary {
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(ControlError::NotFound(format!(
            "configured p2poolv2 binary does not exist: {}",
            path.display()
        )));
    }

    let release_bin = workspace_dir
        .join("target")
        .join("release")
        .join("p2poolv2");
    if release_bin.is_file() {
        return Ok(release_bin);
    }

    let debug_bin = workspace_dir.join("target").join("debug").join("p2poolv2");
    if debug_bin.is_file() {
        return Ok(debug_bin);
    }

    Err(ControlError::NotFound(
        "compiled p2poolv2 binary not found in target/release/p2poolv2 or target/debug/p2poolv2. Run `just build` first.".to_string(),
    ))
}

async fn run_process_actor(
    workspace_dir: PathBuf,
    explicit_binary: Option<PathBuf>,
    mut receiver: mpsc::Receiver<ProcessCommand>,
    self_sender: mpsc::Sender<ProcessCommand>,
) {
    let mut processes: HashMap<String, ManagedProcess> = HashMap::with_capacity(8);

    while let Some(command) = receiver.recv().await {
        match command {
            ProcessCommand::Start {
                node_id,
                config_path,
                reply,
            } => {
                let result = spawn_node_process(
                    &workspace_dir,
                    explicit_binary.as_deref(),
                    &mut processes,
                    &node_id,
                    &config_path,
                    &self_sender,
                );
                let _ = reply.send(result);
            }
            ProcessCommand::Stop { node_id, reply } => {
                let result = stop_node_process(&mut processes, &node_id).await;
                let _ = reply.send(result);
            }
            ProcessCommand::Restart {
                node_id,
                config_path,
                reply,
            } => {
                let _ = stop_node_process(&mut processes, &node_id).await;
                let result = spawn_node_process(
                    &workspace_dir,
                    explicit_binary.as_deref(),
                    &mut processes,
                    &node_id,
                    &config_path,
                    &self_sender,
                );
                let _ = reply.send(result);
            }
            ProcessCommand::AllStatuses { reply } => {
                let mut statuses = HashMap::with_capacity(processes.len());
                for (node_id, managed) in processes.iter_mut() {
                    statuses.insert(node_id.clone(), managed.refresh_status());
                }
                let _ = reply.send(statuses);
            }
            ProcessCommand::IsRunning { node_id, reply } => {
                let running = processes
                    .get_mut(&node_id)
                    .map(|managed| managed.refresh_status().running)
                    .unwrap_or(false);
                let _ = reply.send(running);
            }
            ProcessCommand::SubscribeLogs { node_id, reply } => {
                let managed = processes.entry(node_id).or_insert_with(ManagedProcess::new);
                let history: Vec<LogLine> = managed.log_buffer.iter().cloned().collect();
                let receiver = managed.log_sender.subscribe();
                let _ = reply.send(LogSubscription { history, receiver });
            }
            ProcessCommand::AppendLog { node_id, entry } => {
                let managed = processes.entry(node_id).or_insert_with(ManagedProcess::new);
                managed.push_log(entry);
            }
            ProcessCommand::ShutdownAll { reply } => {
                let node_ids: Vec<String> = processes.keys().cloned().collect();
                for node_id in node_ids {
                    let _ = stop_node_process(&mut processes, &node_id).await;
                }
                let _ = reply.send(());
                return;
            }
        }
    }
}

fn spawn_node_process(
    workspace_dir: &Path,
    explicit_binary: Option<&Path>,
    processes: &mut HashMap<String, ManagedProcess>,
    node_id: &str,
    config_path: &Path,
    self_sender: &mpsc::Sender<ProcessCommand>,
) -> Result<NodeRuntimeStatus, ControlError> {
    let managed = processes
        .entry(node_id.to_string())
        .or_insert_with(ManagedProcess::new);

    let current = managed.refresh_status();
    if current.running {
        return Err(ControlError::Conflict(format!(
            "node '{node_id}' is already running (pid {:?})",
            current.pid
        )));
    }

    let binary_path = resolve_p2pool_binary(workspace_dir, explicit_binary)?;
    let static_dir = workspace_dir.join("p2poolv2_api").join("static");

    let mut command = Command::new(&binary_path);
    command
        .arg(format!("--config={}", config_path.display()))
        .current_dir(workspace_dir)
        .env("P2POOL_STATIC_DIR", &static_dir)
        .env("RUST_BACKTRACE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = command.spawn().map_err(|error| {
        ControlError::Internal(format!(
            "failed to spawn {}: {error}",
            binary_path.display()
        ))
    })?;

    if let Some(stdout) = child.stdout.take() {
        spawn_log_reader(node_id.to_string(), "stdout", stdout, self_sender.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_log_reader(node_id.to_string(), "stderr", stderr, self_sender.clone());
    }

    info!(
        "started p2poolv2 node '{node_id}' (pid {:?}) with {}",
        child.id(),
        config_path.display()
    );

    managed.child = Some(child);
    managed.started_at = Some(Instant::now());
    Ok(managed.refresh_status())
}

async fn stop_node_process(
    processes: &mut HashMap<String, ManagedProcess>,
    node_id: &str,
) -> Result<NodeRuntimeStatus, ControlError> {
    let Some(managed) = processes.get_mut(node_id) else {
        return Ok(NodeRuntimeStatus::default());
    };

    let Some(mut child) = managed.child.take() else {
        return Ok(managed.refresh_status());
    };

    info!("stopping p2poolv2 node '{node_id}' (pid {:?})", child.id());
    if let Err(error) = child.kill().await {
        warn!("failed to kill node '{node_id}': {error}");
    }
    if let Ok(exit_status) = child.wait().await {
        managed.last_exit_code = exit_status.code();
    }
    managed.started_at = None;
    Ok(managed.refresh_status())
}

fn spawn_log_reader<R>(
    node_id: String,
    stream_name: &'static str,
    reader: R,
    sender: mpsc::Sender<ProcessCommand>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let entry = LogLine {
                timestamp_ms: now_millis(),
                stream: stream_name.to_string(),
                line,
            };
            if sender
                .send(ProcessCommand::AppendLog {
                    node_id: node_id.clone(),
                    entry,
                })
                .await
                .is_err()
            {
                return;
            }
        }
    });
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
