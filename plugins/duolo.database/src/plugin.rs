//! The plugin's code: commands for its panel (the SQL editor), tools for agents, and moving the connections it
//! had before it was a plugin (docs/plugin-database.md).
//!
//! Connections live in the plugin's storage, one key per project. Passwords are secrets, keyed by the
//! connection and a hash of its target, so a hand-edited connection never sends a saved password to another
//! server. Which tasks may use a connection are grants: `read`, `ask` or `write`, the project's default and each
//! task's own setting, kept by Duolo.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use duolo_plugin_api::protocol::{
    method, CommandRunParams, ErrorCode, GrantInheritParams, GrantSetParams, GrantsGetParams, InitializeResult,
    LegacySecretParams, ProjectGrants, SecretSetParams, SecretValue, StorageKey, StorageKeys, StorageSetParams,
    StorageValue, ToolCallParams,
};
use duolo_plugin_api::{HostApi, HostApiExt, Job, NativeEntry, NativePlugin, PluginError, TaskId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::detect::detect;
use crate::model::{Access, Action, Connection, Operation, Target, DRIVERS};

pub const PLUGIN_ID: &str = "duolo.database";

/// Where Duolo kept the passwords before the database was a plugin (read through `legacy/secret`).
const OLD_SECRETS: &str = "io.duolo.database";

/// Storage keys: a project's connections, and the mark that the old ones were moved.
const CONNECTIONS: &str = "connections/";
const MOVED: &str = "moved-from-state";
/// Statements kept in the history, across connections.
const HISTORY: usize = 100;

/// The plugin's code, for the host.
pub fn entry() -> NativeEntry {
    NativeEntry { id: PLUGIN_ID.into(), manifest: None, make: Arc::new(|| Box::new(Database::default())) }
}

/// One statement run on a connection, for the history tab.
#[derive(Debug, Clone, Serialize)]
pub struct Record {
    id: String,
    task: Option<TaskId>,
    #[serde(skip)]
    target: String,
    #[serde(skip)]
    result: Option<Arc<crate::Output>>,
    complete: bool,
    parameterized: bool,
    action: Action,
    sql: String,
    success: bool,
    time: u64,
}

/// A connection as the panel shows it: with the project's default for its tasks.
#[derive(Debug, Serialize)]
struct ConnectionView {
    #[serde(flatten)]
    connection: Connection,
    default_access: Option<Access>,
    /// Whether it connected the last time it was tried in this run of Duolo; `None` before that.
    ok: Option<bool>,
}

/// A task of the project and what it may do with one connection; `overridden` when set on the task.
#[derive(Debug, Serialize)]
struct GrantView {
    task: TaskId,
    access: Option<Access>,
    overridden: bool,
    /// Statements the task's agent ran on the connection since Duolo started, and when the last one ran.
    used: usize,
    last: Option<u64>,
}

mod activity;
use activity::Requests;

#[derive(Default)]
struct Database {
    requests: Requests,
    host: Option<Arc<dyn HostApi>>,
    /// Shared with the statements running as jobs.
    history: Arc<Mutex<VecDeque<(String, Record)>>>,
    /// Connection id → whether it connected the last time; shared with the jobs.
    status: Arc<Mutex<HashMap<String, bool>>>,
}

fn failed(err: impl std::fmt::Display) -> PluginError {
    PluginError::new(ErrorCode::CommandFailed, err.to_string())
}

/// A refusal in the user's language: it reaches the panel or the agent as it is.
fn refused(why: crate::Refusal) -> PluginError {
    PluginError::new(ErrorCode::CommandFailed, why.0)
}

fn to_value(value: impl Serialize) -> Result<Value, PluginError> {
    serde_json::to_value(value).map_err(failed)
}

fn parse<T: DeserializeOwned>(value: Value) -> Result<T, PluginError> {
    serde_json::from_value(value).map_err(|e| PluginError::new(ErrorCode::InvalidParams, e.to_string()))
}

fn level(access: Option<Access>) -> Option<String> {
    access.map(|a| serde_json::to_value(a).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default())
}

fn access(level: Option<&String>) -> Option<Access> {
    level.and_then(|l| serde_json::from_value(Value::String(l.clone())).ok())
}

/// What the old desktop code called the password's entry in the credential store (`io.duolo.database`).
fn secret_key(c: &Connection) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(serde_json::to_vec(&c.target).unwrap_or_default());
    format!("{}-{hash:x}", c.id)
}

/// Not the project's default: no grant set on a task means "as the project".
fn task_access(grants: &ProjectGrants, task: TaskId, id: &str) -> (Option<Access>, bool) {
    let own = grants.tasks.iter().find(|t| t.task == task).and_then(|t| t.grants.get(id));
    match own {
        Some(level) => (access(level.as_ref()), true),
        None => (access(grants.defaults.get(id)), false),
    }
}

#[derive(Deserialize)]
struct ConnectionArgs {
    project: String,
    id: String,
}

impl Database {
    fn host(&self) -> Result<&Arc<dyn HostApi>, PluginError> {
        self.host.as_ref().ok_or_else(|| failed("not started"))
    }

    fn storage_get<T: DeserializeOwned + Default>(&self, key: &str) -> Result<T, PluginError> {
        let value: StorageValue = self.host()?.call_as(method::STORAGE_GET, StorageKey { key: key.into() })?;
        Ok(serde_json::from_value(value.value).unwrap_or_default())
    }

    fn storage_set(&self, key: &str, value: impl Serialize) -> Result<(), PluginError> {
        let value = serde_json::to_value(value).map_err(failed)?;
        self.host()?.call(method::STORAGE_SET, json!(StorageSetParams { key: key.into(), value })).map(|_| ())
    }

    fn connections(&self, project: &str) -> Result<Vec<Connection>, PluginError> {
        self.storage_get(&format!("{CONNECTIONS}{project}"))
    }

    fn save_connections(&self, project: &str, connections: &[Connection]) -> Result<(), PluginError> {
        let key = format!("{CONNECTIONS}{project}");
        if connections.is_empty() {
            return self.host()?.call(method::STORAGE_DELETE, json!(StorageKey { key })).map(|_| ());
        }
        self.storage_set(&key, connections)
    }

    fn connection(&self, project: &str, id: &str) -> Result<Connection, PluginError> {
        let found = self.connections(project)?.into_iter().find(|c| c.id == id);
        found.ok_or_else(|| refused(crate::Refusal::access()))
    }

    /// The projects with connections.
    fn projects(&self) -> Result<Vec<String>, PluginError> {
        let keys: StorageKeys = self.host()?.call_as(method::STORAGE_KEYS, Value::Null)?;
        Ok(keys.keys.into_iter().filter_map(|k| k.strip_prefix(CONNECTIONS).map(str::to_string)).collect())
    }

    fn grants(&self, project: &str) -> Result<ProjectGrants, PluginError> {
        self.host()?.call_as(method::GRANTS_GET, GrantsGetParams { project: project.into() })
    }

    fn set_grant(
        &self,
        project: &str,
        task: Option<TaskId>,
        id: &str,
        access: Option<Access>,
    ) -> Result<(), PluginError> {
        let params = GrantSetParams { project: project.into(), task, resource: id.into(), level: level(access) };
        self.host()?.call(method::GRANTS_SET, json!(params)).map(|_| ())
    }

    #[cfg(test)]
    fn password(&self, c: &Connection) -> Result<String, PluginError> {
        password(self.host()?.as_ref(), c)
    }

    // Process one membership change on the plugin dispatcher, never a whole list from the UI.
    fn set_saved_query(&self, args: Value) -> Result<Value, PluginError> {
        #[derive(Deserialize)]
        struct Change {
            project: String,
            id: String,
            sql: String,
            saved: bool,
        }
        let Change { project, id, sql, saved } = parse(args)?;
        self.connection(&project, &id)?;
        let key = format!("saved/{id}");
        let mut queries: Vec<String> = self.storage_get(&key)?;
        if queries.contains(&sql) != saved {
            if saved {
                queries.insert(0, sql);
            } else {
                queries.retain(|s| s != &sql);
            }
            self.storage_set(&key, queries)?;
        }
        Ok(Value::Null)
    }

    fn forget_queries(&self, c: &Connection) -> Result<(), PluginError> {
        let key = format!("saved/{}", c.id);
        self.host()?.call(method::STORAGE_DELETE, json!(StorageKey { key })).map(|_| ())
    }

    /// Deletes the saved password. `old_too` also deletes the one saved before the database was a plugin, which
    /// every Duolo data folder on this computer shares: only when the user removes the connection themselves.
    fn forget_password(&self, c: &Connection, old_too: bool) -> Result<(), PluginError> {
        if c.target.needs_password() {
            self.host()?.call(method::SECRETS_DELETE, json!(StorageKey { key: secret_key(c) }))?;
            if old_too {
                let old = LegacySecretParams { service: OLD_SECRETS.into(), key: secret_key(c), delete: true };
                let _ = self.host()?.call(method::LEGACY_SECRET, json!(old));
            }
        }
        Ok(())
    }

    /// Runs one statement and keeps it in the history, as a job: a statement may take seconds, and the
    /// panel and other agents' statements don't wait behind it.
    fn execute(
        &self,
        c: Connection,
        task: Option<TaskId>,
        op: Operation,
        access: Access,
        record_id: String,
    ) -> Result<Job, PluginError> {
        let (host, history, status) = (self.host()?.clone(), self.history.clone(), self.status.clone());
        Ok(Box::new(move || {
            let result = password(host.as_ref(), &c).and_then(|password| {
                crate::run(&c, &password, &op, access).map_err(|e| match e.downcast::<crate::Refusal>() {
                    Ok(user) => refused(user),
                    Err(e) => failed(format!("{e:#}")),
                })
            });
            let result = result.map(Arc::new);
            let sql: String = op.sql.chars().take(2048).collect();
            let record = Record {
                id: record_id,
                target: secret_key(&c),
                complete: sql.len() == op.sql.len(),
                parameterized: !op.params.is_empty(),
                result: if task.is_some() && op.action != Action::Schema {
                    result.as_ref().ok().cloned()
                } else {
                    None
                },
                task,
                action: op.action,
                sql,
                success: result.is_ok(),
                time: duolo_core::text::now_secs(),
            };
            let mut history = history.lock().unwrap_or_else(|p| p.into_inner());
            history.push_back((c.id.clone(), record));
            if history.len() > HISTORY {
                history.pop_front();
            }
            // The activity list stays cheap. Keep only a few snapshots, never the editor's rows.
            for (_, old) in history.iter_mut().rev().filter(|(_, r)| r.result.is_some()).skip(12) {
                old.result = None;
            }
            drop(history);
            if result.is_ok() {
                status.lock().unwrap_or_else(|p| p.into_inner()).insert(c.id.clone(), true);
            }
            to_value(result?.as_ref())
        }))
    }

    /// The panel's `run`: the user's own editor, everything the connection allows.
    fn run_statement(&self, args: Value) -> Result<Job, PluginError> {
        #[derive(Deserialize)]
        struct Run {
            project: String,
            id: String,
            operation: Operation,
        }
        let Run { project, id, operation } = parse(args)?;
        let c = self.connection(&project, &id)?;
        self.execute(c, None, operation, Access::Write, uuid::Uuid::new_v4().to_string())
    }

    /// An agent's `db_describe`, `db_query` or `db_execute`; `None` for another tool.
    fn tool_statement(&mut self, params: &ToolCallParams, worker: bool) -> Option<Result<Job, PluginError>> {
        let action = match params.tool.as_str() {
            "db_describe" => Action::Schema,
            "db_query" => Action::Query,
            "db_execute" => Action::Execute,
            _ => return None,
        };
        let grant = self.granted(params);
        // The actor can enqueue approvals immediately, even when all SQL workers are occupied.
        if worker && action == Action::Execute && matches!(grant, Ok((_, Access::Ask))) {
            return None;
        }
        let prepared = grant.and_then(|(c, access)| {
            let args = &params.arguments;
            let text = |key: &str| args[key].as_str().map(str::to_string);
            let op = Operation {
                action,
                offset: args.get("offset").map(|v| parse(v.clone())).transpose()?.unwrap_or_default(),
                search: text("search").unwrap_or_default(),
                table: text("table"),
                schema: text("schema"),
                sql: text("sql").unwrap_or_default(),
                params: args["params"].as_array().cloned().unwrap_or_default(),
            };
            if access == Access::Ask && action == Action::Execute {
                let pending = self.requests.enqueue(params.task, Some(&c), None, String::new(), Some(op))?;
                return Ok(Box::new(move || Ok(pending)) as Job);
            }
            self.execute(c, Some(params.task), op, access, uuid::Uuid::new_v4().to_string())
        });
        Some(prepared)
    }

    /// Before it was a plugin, connections were kept with the projects in Duolo's state and the grants on the
    /// connections and tasks. Moved once; the old fields stay for older versions. Connections of projects that
    /// are gone are forgotten, passwords included. Nothing happens without the list of projects (Duolo could
    /// not read its state): no list is not "no projects".
    fn tidy(&self) -> Result<(), PluginError> {
        let state = self.host()?.call(method::LEGACY_STATE, Value::Null)?;
        let Some(projects) = state.get("projects").and_then(Value::as_array) else {
            return Ok(());
        };
        let empty = Vec::new();
        if !self.storage_get::<bool>(MOVED)? {
            for project in projects {
                let Some(id) = project["id"].as_str() else { continue };
                let old: Vec<Connection> = serde_json::from_value(project["databases"].clone()).unwrap_or_default();
                if old.is_empty() || !self.connections(id)?.is_empty() {
                    continue;
                }
                self.save_connections(id, &old)?;
                for c in old.iter().filter(|c| c.default_access.is_some()) {
                    self.set_grant(id, None, &c.id, c.default_access)?;
                }
            }
            for task in state["tasks"].as_array().unwrap_or(&empty) {
                let (Some(id), Some(project)) = (task["id"].as_u64(), task["project"].as_str()) else { continue };
                let own: BTreeMap<String, Option<Access>> =
                    serde_json::from_value(task["databases"].clone()).unwrap_or_default();
                for (connection, access) in own {
                    self.set_grant(project, Some(TaskId(id)), &connection, access)?;
                }
            }
            self.storage_set(MOVED, true)?;
        }
        let known: Vec<&str> = projects.iter().filter_map(|p| p["id"].as_str()).collect();
        for project in self.projects()?.into_iter().filter(|p| !known.contains(&p.as_str())) {
            for c in self.connections(&project)? {
                self.forget_password(&c, false)?;
                self.forget_queries(&c)?;
            }
            self.save_connections(&project, &[])?;
        }
        Ok(())
    }

    fn add(&self, args: Value) -> Result<Value, PluginError> {
        #[derive(Deserialize)]
        struct Add {
            project: String,
            name: String,
            target: Target,
            password: String,
        }
        let Add { project, name, target, password } = parse(args)?;
        let name = match name.trim() {
            "" => default_name(&target),
            name => name.to_owned(),
        };
        let c = Connection { default_access: None, id: uuid::Uuid::new_v4().to_string(), name, target };
        // Saved only after it connects; the password is taken back when saving the connection fails.
        self.check(&c, &password)?;
        if c.target.needs_password() {
            let params = SecretSetParams { key: secret_key(&c), value: password };
            self.host()?.call(method::SECRETS_SET, json!(params))?;
        }
        let mut connections = self.connections(&project)?;
        connections.push(c.clone());
        if let Err(err) = self.save_connections(&project, &connections) {
            let _ = self.forget_password(&c, false);
            return Err(err);
        }
        Ok(json!(c.id))
    }

    /// A grant is tied to one target. Retargeting rotates the resource id before publication,
    /// so even a cached list of grants cannot authorize the new endpoint.
    fn update(&mut self, args: Value) -> Result<Value, PluginError> {
        #[derive(Deserialize)]
        struct Update {
            project: String,
            id: String,
            name: String,
            target: Target,
            #[serde(default)]
            password: String,
        }
        let Update { project, id, name, target, password: typed } = parse(args)?;
        let old = self.connection(&project, &id)?;
        let name = match name.trim() {
            "" => default_name(&target),
            name => name.to_owned(),
        };
        let moved = old.target != target;
        let id = if moved { uuid::Uuid::new_v4().to_string() } else { id };
        let c = Connection { default_access: None, id, name, target };
        let password = self.resolve_password(Some(&old), &c.target, typed)?;
        self.check(&c, &password)?;
        if c.target.needs_password() {
            let params = SecretSetParams { key: secret_key(&c), value: password };
            self.host()?.call(method::SECRETS_SET, json!(params))?;
        }
        let connections: Vec<Connection> = self
            .connections(&project)?
            .into_iter()
            .map(|saved| if saved.id == old.id { c.clone() } else { saved })
            .collect();
        if let Err(err) = self.save_connections(&project, &connections) {
            if moved {
                let _ = self.forget_password(&c, false);
            }
            return Err(err);
        }
        if moved {
            self.retire(&project, &old, false)?;
        }
        Ok(json!(c.id))
    }

    /// The password to connect with: the one typed, or else the saved one of the connection being edited, but
    /// only for the same server and account.
    fn resolve_password(
        &self,
        old: Option<&Connection>,
        target: &Target,
        typed: String,
    ) -> Result<String, PluginError> {
        if !target.needs_password() {
            return Ok(String::new());
        }
        if !typed.is_empty() {
            return Ok(typed);
        }
        match old {
            Some(old) if same_account(&old.target, target) => password(self.host()?.as_ref(), old),
            Some(_) => Err(refused(crate::Refusal(duolo_core::t("db.error.passwordNeeded")))),
            None => Ok(String::new()),
        }
    }

    /// Connects once, remembers whether it worked, and says what it reached: the server's version and how
    /// many tables it has.
    fn check(&self, c: &Connection, password: &str) -> Result<Value, PluginError> {
        let result = check(c, password);
        self.status.lock().unwrap_or_else(|p| p.into_inner()).insert(c.id.clone(), result.is_ok());
        result
    }

    /// The panel's "Test connection": a connection being added (no `id`) or edited, nothing saved. A job:
    /// connecting may take seconds.
    fn test(&self, args: Value) -> Result<Job, PluginError> {
        #[derive(Deserialize)]
        struct Test {
            project: String,
            #[serde(default)]
            id: Option<String>,
            target: Target,
            #[serde(default)]
            password: String,
        }
        let Test { project, id, target, password: typed } = parse(args)?;
        let old = id.map(|id| self.connection(&project, &id)).transpose()?;
        let password = self.resolve_password(old.as_ref(), &target, typed)?;
        let c =
            Connection { default_access: None, id: old.map(|c| c.id).unwrap_or_default(), name: String::new(), target };
        let status = self.status.clone();
        Ok(Box::new(move || {
            let result = check(&c, &password);
            // Only a saved connection has a status; a new one is not in the list yet.
            if !c.id.is_empty() {
                status.lock().unwrap_or_else(|p| p.into_inner()).insert(c.id.clone(), result.is_ok());
            }
            result
        }))
    }

    fn remove(&mut self, project: &str, id: &str) -> Result<(), PluginError> {
        let c = self.connection(project, id)?;
        let left: Vec<Connection> = self.connections(project)?.into_iter().filter(|c| c.id != id).collect();
        self.save_connections(project, &left)?;
        if left.is_empty() {
            self.requests.remove_unbound(project);
        }
        self.retire(project, &c, true)
    }

    fn retire(&mut self, project: &str, c: &Connection, removed: bool) -> Result<(), PluginError> {
        let id = c.id.as_str();
        self.requests.invalidate(id, |_| true);
        self.history.lock().unwrap_or_else(|p| p.into_inner()).retain(|(k, _)| k != id);
        self.status.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
        self.forget_queries(c)?;
        self.forget_password(c, removed)?;
        let grants = self.grants(project)?;
        if grants.defaults.contains_key(id) {
            self.set_grant(project, None, id, None)?;
        }
        for task in grants.tasks.iter().filter(|t| t.grants.contains_key(id)) {
            let params = GrantInheritParams { task: task.task, resource: id.into() };
            self.host()?.call(method::GRANTS_INHERIT, json!(params))?;
        }
        Ok(())
    }

    /// Every task of the project and what it may do with the connection.
    fn grant_views(&self, project: &str, id: &str) -> Result<Vec<GrantView>, PluginError> {
        let target = secret_key(&self.connection(project, id)?);
        let grants = self.grants(project)?;
        let overview = self.host()?.overview()?;
        let history = self.history.lock().unwrap_or_else(|p| p.into_inner());
        Ok(overview
            .tasks
            .iter()
            .filter(|t| t.project == project)
            .map(|t| {
                let (access, overridden) = task_access(&grants, t.id, id);
                let runs = history.iter().filter(|(c, r)| c == id && r.target == target && r.task == Some(t.id));
                let (used, last) = runs.fold((0, None), |(n, _), (_, r)| (n + 1, Some(r.time)));
                GrantView { task: t.id, access, overridden, used, last }
            })
            .collect())
    }

    /// The connection an agent's tool call names, among those the task may use.
    fn granted(&self, params: &ToolCallParams) -> Result<(Connection, Access), PluginError> {
        let id = params.arguments["connection"].as_str().unwrap_or_default();
        let mut matched = None;
        let mut ambiguous = false;
        for project in self.projects()? {
            for c in self.connections(&project)? {
                let Some(level) = access(params.grants.get(&c.id)) else { continue };
                if c.id == id {
                    return Ok((c, level));
                }
                if c.name == id {
                    ambiguous |= matched.is_some();
                    matched = Some((c, level));
                }
            }
        }
        if let Some(pair) = matched.filter(|_| !ambiguous) {
            return Ok(pair);
        }
        Err(refused(crate::Refusal::access()))
    }
}

/// A command's arguments: one JSON text, or none.
fn command_args(params: &CommandRunParams) -> Result<Value, PluginError> {
    match params.args.first() {
        Some(text) => serde_json::from_str(text).map_err(|e| PluginError::new(ErrorCode::InvalidParams, e.to_string())),
        None => Ok(json!({})),
    }
}

/// A job that answers with the error when preparing it failed.
fn as_job(prepared: Result<Job, PluginError>) -> Job {
    prepared.unwrap_or_else(|err| Box::new(move || Err(err)))
}

/// A connection's saved password.
fn password(host: &dyn HostApi, c: &Connection) -> Result<String, PluginError> {
    if !c.target.needs_password() {
        return Ok(String::new());
    }
    let key = secret_key(c);
    let saved: SecretValue = host.call_as(method::SECRETS_GET, StorageKey { key: key.clone() })?;
    if let Some(password) = saved.value {
        return Ok(password);
    }
    // Saved before the database was a plugin: move it over the first time it is used.
    let old = LegacySecretParams { service: OLD_SECRETS.into(), key: key.clone(), delete: false };
    let old: SecretValue = host.call_as(method::LEGACY_SECRET, old)?;
    let password = old.value.ok_or_else(|| refused(crate::Refusal::failed("no saved password")))?;
    let params = SecretSetParams { key, value: password.clone() };
    // The old entry stays: an older Duolo still reads it there.
    host.call(method::SECRETS_SET, json!(params))?;
    Ok(password)
}

/// Connects and asks for the server's version and its tables: a connection is saved only when it works.
fn check(c: &Connection, password: &str) -> Result<Value, PluginError> {
    let sql = match c.target {
        Target::Sqlite { .. } => "SELECT sqlite_version()",
        Target::Postgres { .. } => "SHOW server_version",
        Target::Mysql { .. } | Target::Mariadb { .. } => "SELECT VERSION()",
    };
    let run = |action, sql: &str| {
        let op = Operation {
            action,
            offset: 0,
            search: String::new(),
            sql: sql.into(),
            params: vec![],
            table: None,
            schema: None,
        };
        crate::run(c, password, &op, Access::Read).map_err(|e| match e.downcast::<crate::Refusal>() {
            Ok(user) => refused(user),
            Err(e) => failed(format!("{e:#}")),
        })
    };
    let first = run(Action::Query, sql)?;
    let tables = run(Action::Schema, "")?;
    let text = first.rows.first().and_then(|row| row.first().cloned().flatten()).unwrap_or_default();
    // "16.2 (Debian 16.2-1)" → "16.2".
    let version = text.split_whitespace().next().unwrap_or_default();
    Ok(
        json!({ "version": version, "tables": tables.rows.len(), "truncated":tables.truncated, "elapsedMs": first.elapsed_ms }),
    )
}

/// The same server and account, whose saved password may be kept when other settings change.
fn same_account(a: &Target, b: &Target) -> bool {
    match (a, b) {
        (
            Target::Postgres { host: h1, port: p1, user: u1, .. },
            Target::Postgres { host: h2, port: p2, user: u2, .. },
        )
        | (Target::Mysql { host: h1, port: p1, user: u1, .. }, Target::Mysql { host: h2, port: p2, user: u2, .. })
        | (
            Target::Mariadb { host: h1, port: p1, user: u1, .. },
            Target::Mariadb { host: h2, port: p2, user: u2, .. },
        ) => h1 == h2 && p1 == p2 && u1 == u2,
        _ => false,
    }
}

/// Without a name: the database's (SQLite: the file's), or else the host.
fn default_name(target: &Target) -> String {
    match target {
        Target::Sqlite { path } => path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        Target::Postgres { host, database, .. }
        | Target::Mysql { host, database, .. }
        | Target::Mariadb { host, database, .. } => {
            if database.is_empty() {
                host.clone()
            } else {
                database.clone()
            }
        }
    }
}

/// The panel's commands; each takes one argument, a JSON object.
const COMMANDS: &[&str] = &[
    "activity",
    "resolve",
    "drivers",
    "list",
    "add",
    "update",
    "test",
    "remove",
    "run",
    "history",
    "setSavedQuery",
    "grants",
    "grant",
    "setDefault",
    "inherit",
    "detect",
];

impl NativePlugin for Database {
    fn activate(&mut self, host: Arc<dyn HostApi>) -> Result<InitializeResult, PluginError> {
        self.host = Some(host);
        if let Err(err) = self.tidy() {
            self.host()?.log(duolo_plugin_api::protocol::LogLevel::Warn, &format!("moving old connections: {err}"));
        }
        Ok(InitializeResult { commands: COMMANDS.iter().map(|c| c.to_string()).collect(), ..Default::default() })
    }

    fn command_job(&mut self, params: &CommandRunParams) -> Option<Job> {
        if params.command == "resolve" {
            // Grant and denial have no database work. Complete them on the dispatch thread.
            let args = command_args(params).ok()?;
            return (args["decision"] == "once").then(|| as_job(self.resolve(args)));
        }
        let prepare = match params.command.as_str() {
            "run" => Self::run_statement,
            "test" => Self::test,
            _ => return None,
        };
        Some(as_job(command_args(params).and_then(|args| prepare(self, args))))
    }

    fn command(&mut self, params: CommandRunParams) -> Result<Value, PluginError> {
        let args = command_args(&params)?;
        match params.command.as_str() {
            "activity" => self.activity(args),
            "resolve" => self.resolve(args)?(),
            "drivers" => Ok(json!(DRIVERS)),
            "list" => {
                #[derive(Deserialize)]
                struct List {
                    project: String,
                    #[serde(default)]
                    task: Option<TaskId>,
                }
                let List { project, task } = parse(args)?;
                let grants = self.grants(&project)?;
                let status = self.status.lock().unwrap_or_else(|p| p.into_inner()).clone();
                let list: Vec<(ConnectionView, Option<Access>)> = self
                    .connections(&project)?
                    .into_iter()
                    .map(|connection| {
                        let default_access = access(grants.defaults.get(&connection.id));
                        let now = task.and_then(|t| task_access(&grants, t, &connection.id).0);
                        let ok = status.get(&connection.id).copied();
                        (ConnectionView { connection, default_access, ok }, now)
                    })
                    .collect();
                to_value(list)
            }
            "add" => self.add(args),
            "update" => self.update(args),
            "test" => self.test(args)?(),
            "remove" => {
                let ConnectionArgs { project, id } = parse(args)?;
                self.remove(&project, &id).map(|()| Value::Null)
            }
            // A job when the host runs it (`command_job`).
            "run" => self.run_statement(args)?(),
            "setSavedQuery" => self.set_saved_query(args),
            "history" => {
                let ConnectionArgs { project, id } = parse(args)?;
                let target = secret_key(&self.connection(&project, &id)?);
                let history = self.history.lock().unwrap_or_else(|p| p.into_inner());
                let records: Vec<&Record> =
                    history.iter().rev().filter(|(c, r)| *c == id && r.target == target).map(|(_, r)| r).collect();
                to_value(records)
            }
            "grants" => {
                let ConnectionArgs { project, id } = parse(args)?;
                to_value(self.grant_views(&project, &id)?)
            }
            "grant" | "setDefault" => {
                #[derive(Deserialize)]
                struct Grant {
                    project: String,
                    #[serde(default)]
                    task: Option<TaskId>,
                    id: String,
                    access: Option<Access>,
                    request: Option<String>,
                }
                let Grant { project, task, id, access, request } = parse(args)?;
                self.connection(&project, &id)?;
                let task = if params.command == "grant" {
                    Some(task.ok_or_else(|| PluginError::new(ErrorCode::InvalidParams, "grant needs a task"))?)
                } else {
                    None
                };
                let before = self.grants(&project)?;
                self.set_grant(&project, task, &id, access)?;
                self.requests.invalidate(&id, |owner| {
                    let (previous, overridden) = task_access(&before, owner, &id);
                    let affected = task.map_or(!overridden, |chosen| chosen == owner);
                    affected && previous != access
                });
                if let (Some(task), Some(_)) = (task, access) {
                    self.requests.granted(task, &id, request.as_deref());
                }
                Ok(Value::Null)
            }
            "inherit" => {
                #[derive(Deserialize)]
                struct Inherit {
                    task: TaskId,
                    id: String,
                }
                let Inherit { task, id } = parse(args)?;
                let before = self.grants(&self.task_project(task)?)?;
                let params = GrantInheritParams { task, resource: id.clone() };
                self.host()?.call(method::GRANTS_INHERIT, json!(params))?;
                if task_access(&before, task, &id).0 != access(before.defaults.get(&id)) {
                    self.requests.invalidate(&id, |owner| owner == task);
                }
                Ok(Value::Null)
            }
            "detect" => {
                #[derive(Deserialize)]
                struct Detect {
                    root: std::path::PathBuf,
                }
                let Detect { root } = parse(args)?;
                to_value(detect(&root))
            }
            other => Err(PluginError::new(ErrorCode::UnknownMethod, format!("no command {other}"))),
        }
    }

    fn tool_job(&mut self, params: &ToolCallParams) -> Option<Job> {
        self.tool_statement(params, true).map(as_job)
    }

    fn tool(&mut self, params: ToolCallParams) -> Result<Value, PluginError> {
        if let Some(job) = self.tool_statement(&params, false) {
            // A job when the host runs it (`tool_job`).
            return job?();
        }
        match params.tool.as_str() {
            "db_request_access" => {
                let project = self.task_project(params.task)?;
                if self.connections(&project)?.is_empty() {
                    return Ok(json!({"status":"no_connections","executed":false}));
                }
                self.requests.read(params, project)
            }
            "db_request_status" => self.requests.status(params),
            "db_list_connections" => {
                let mut list = Vec::new();
                for project in self.projects()? {
                    for c in self.connections(&project)? {
                        if let Some(access) = access(params.grants.get(&c.id)) {
                            let driver = c.target.driver();
                            list.push(json!({
                                "id": c.id, "name": c.name, "kind": driver.kind,
                                "parameter": driver.parameter, "access": access,
                            }));
                        }
                    }
                }
                Ok(Value::Array(list))
            }
            other => Err(PluginError::new(ErrorCode::UnknownMethod, format!("no tool {other}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use duolo_plugin_api::protocol::TaskGrants;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Duolo as the plugin sees it: storage, grants, secrets and the old state, in memory.
    #[derive(Default)]
    struct FakeHost {
        storage: Mutex<HashMap<String, Value>>,
        secrets: Mutex<HashMap<String, String>>,
        /// Passwords under the service from before the plugin (`legacy/secret`).
        old: Mutex<HashMap<String, String>>,
        grants: Mutex<HashMap<String, ProjectGrants>>,
        legacy: Mutex<Value>,
    }

    impl HostApi for FakeHost {
        fn call(&self, name: &str, params: Value) -> Result<Value, PluginError> {
            let key = || params["key"].as_str().unwrap_or_default().to_string();
            let mut storage = self.storage.lock().unwrap();
            let mut grants = self.grants.lock().unwrap();
            Ok(match name {
                method::STORAGE_GET => json!({ "value": storage.get(&key()).cloned().unwrap_or(Value::Null) }),
                method::STORAGE_SET => {
                    storage.insert(key(), params["value"].clone());
                    Value::Null
                }
                method::STORAGE_DELETE => {
                    storage.remove(&key());
                    Value::Null
                }
                method::STORAGE_KEYS => json!({ "keys": storage.keys().cloned().collect::<Vec<_>>() }),
                method::SECRETS_GET => json!({ "value": self.secrets.lock().unwrap().get(&key()).cloned() }),
                method::SECRETS_SET => {
                    self.secrets.lock().unwrap().insert(key(), params["value"].as_str().unwrap().into());
                    Value::Null
                }
                method::SECRETS_DELETE => {
                    self.secrets.lock().unwrap().remove(&key());
                    Value::Null
                }
                method::LEGACY_STATE => self.legacy.lock().unwrap().clone(),
                method::LEGACY_SECRET => {
                    assert_eq!(params["service"], OLD_SECRETS);
                    let mut old = self.old.lock().unwrap();
                    if params["delete"] == true {
                        old.remove(&key());
                        json!({ "value": null })
                    } else {
                        json!({ "value": old.get(&key()) })
                    }
                }
                method::GRANTS_GET => {
                    json!(grants.get(params["project"].as_str().unwrap()).cloned().unwrap_or_default())
                }
                method::GRANTS_SET => {
                    let p: GrantSetParams = serde_json::from_value(params).unwrap();
                    let project = grants.entry(p.project).or_default();
                    match p.task {
                        None => match p.level {
                            Some(level) => project.defaults.insert(p.resource, level),
                            None => project.defaults.remove(&p.resource),
                        },
                        Some(task) => {
                            if !project.tasks.iter().any(|t| t.task == task) {
                                project.tasks.push(TaskGrants { task, grants: BTreeMap::new() });
                            }
                            let own = project.tasks.iter_mut().find(|t| t.task == task).unwrap();
                            own.grants.insert(p.resource, p.level);
                            None
                        }
                    };
                    Value::Null
                }
                method::GRANTS_INHERIT => {
                    let p: GrantInheritParams = serde_json::from_value(params).unwrap();
                    for project in grants.values_mut() {
                        for own in project.tasks.iter_mut().filter(|t| t.task == p.task) {
                            own.grants.remove(&p.resource);
                        }
                    }
                    Value::Null
                }
                method::OVERVIEW => {
                    let agent = json!({"kind":"test","name":"Test"});
                    json!({"rev":1,"tasks":[{"id":3,"project":"shop","updatedAt":1,"title":"Test","status":"idle","writer":agent,"reviewer":agent}]})
                }
                method::LOG => Value::Null,
                other => panic!("the database plugin does not call {other}"),
            })
        }
    }

    fn start(legacy: Value) -> (Database, Arc<FakeHost>) {
        let host = Arc::new(FakeHost { legacy: Mutex::new(legacy), ..FakeHost::default() });
        let mut plugin = Database::default();
        plugin.activate(host.clone()).unwrap();
        (plugin, host)
    }

    fn run(plugin: &mut Database, command: &str, args: Value) -> Result<Value, PluginError> {
        plugin.command(CommandRunParams {
            command: command.into(),
            task: None,
            agent: None,
            args: vec![args.to_string()],
        })
    }

    fn tool(
        plugin: &mut Database,
        tool: &str,
        grants: &[(&str, &str)],
        arguments: Value,
    ) -> Result<Value, PluginError> {
        let grants = grants.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        plugin.tool(ToolCallParams { tool: tool.into(), task: TaskId(3), grants, arguments })
    }

    #[test]
    fn old_connections_and_grants_move_once() {
        let legacy = json!({
            "projects": [
                { "id": "shop", "databases": [
                    { "id": "c1", "name": "Shop", "target": { "kind": "sqlite", "path": "/x.db" }, "default_access": "read" },
                    { "id": "c2", "name": "Logs", "target": { "kind": "sqlite", "path": "/y.db" } },
                ] },
                { "id": "blog" },
            ],
            "tasks": [{ "id": 3, "project": "shop", "databases": { "c1": "write", "c2": null } }],
        });
        let (mut plugin, host) = start(legacy.clone());
        let list = run(&mut plugin, "list", json!({ "project": "shop", "task": 3 })).unwrap();
        assert_eq!(list[0][0]["name"], "Shop");
        assert_eq!(list[0][0]["default_access"], "read");
        assert_eq!(list[0][1], "write", "the task's own setting");
        assert_eq!(list[1][1], Value::Null);
        // Moved once: removing a connection afterwards does not bring it back on the next start.
        run(&mut plugin, "remove", json!({ "project": "shop", "id": "c2" })).unwrap();
        let mut again = Database::default();
        again.activate(host.clone()).unwrap();
        assert_eq!(run(&mut again, "list", json!({ "project": "shop" })).unwrap().as_array().unwrap().len(), 1);
        // A project that is gone takes its connections with it.
        *host.storage.lock().unwrap().get_mut("connections/shop").unwrap() =
            json!([{ "id": "c9", "name": "Gone", "target": { "kind": "sqlite", "path": "/z.db" } }]);
        host.storage.lock().unwrap().insert("connections/old".into(), json!([]));
        let mut third = Database::default();
        third.activate(host.clone()).unwrap();
        assert!(!host.storage.lock().unwrap().contains_key("connections/old"));
    }

    #[test]
    fn without_the_list_of_projects_nothing_is_forgotten() {
        let (mut plugin, host) = start(json!({ "projects": [{ "id": "shop" }], "tasks": [] }));
        let c = json!([{ "id": "c1", "name": "Shop", "target": { "kind": "sqlite", "path": "/x.db" } }]);
        host.storage.lock().unwrap().insert("connections/shop".into(), c);
        // Duolo could not read its state (damaged, missing, or a host that has none).
        for unreadable in [Value::Null, json!({}), json!({ "projects": "?" })] {
            *host.legacy.lock().unwrap() = unreadable;
            plugin.activate(host.clone()).unwrap();
            let list = run(&mut plugin, "list", json!({ "project": "shop" })).unwrap();
            assert_eq!(list.as_array().unwrap().len(), 1);
        }
    }

    #[test]
    fn agents_use_only_what_their_task_was_granted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut plugin, host) = start(json!({ "projects": [{ "id": "shop" }], "tasks": [] }));
        let file = dir.path().join("shop.db");
        rusqlite::Connection::open(&file).unwrap().execute_batch("CREATE TABLE seed (n INTEGER)").unwrap();
        let target = json!({ "kind": "sqlite", "path": file });
        let id = run(&mut plugin, "add", json!({ "project": "shop", "name": "", "target": target, "password": "" }))
            .unwrap();
        let id = id.as_str().unwrap().to_string();
        let list = run(&mut plugin, "list", json!({ "project": "shop" })).unwrap();
        assert_eq!(list[0][0]["name"], "shop", "named after the file");
        run(&mut plugin, "run", json!({ "project": "shop", "id": id, "operation": { "action": "execute", "sql": "CREATE TABLE t (n INTEGER)" } }))
            .unwrap();

        let query = json!({ "connection": id, "sql": "SELECT count(*) FROM t" });
        let refused = tool(&mut plugin, "db_query", &[], query.clone()).unwrap_err();
        assert_eq!(refused.message, crate::Refusal::access().0);
        assert_eq!(tool(&mut plugin, "db_list_connections", &[], json!({})).unwrap(), json!([]));
        let read = [(id.as_str(), "read")];
        assert_eq!(tool(&mut plugin, "db_query", &read, query).unwrap()["rows"], json!([["0"]]));
        let insert = json!({ "connection": id, "sql": "INSERT INTO t VALUES (1)" });
        assert!(tool(&mut plugin, "db_execute", &read, insert.clone()).is_err(), "read only");
        tool(&mut plugin, "db_execute", &[(id.as_str(), "write")], insert).unwrap();
        assert_eq!(tool(&mut plugin, "db_list_connections", &read, json!({})).unwrap()[0]["access"], "read");

        let history = run(&mut plugin, "history", json!({ "project": "shop", "id": id })).unwrap();
        assert_eq!(history.as_array().unwrap().len(), 4);
        assert_eq!(history[0]["task"], 3, "newest first, with the task that ran it");

        run(&mut plugin, "setDefault", json!({ "project": "shop", "id": id, "access": "read" })).unwrap();
        run(&mut plugin, "grant", json!({ "project": "shop", "task": 3, "id": id, "access": "write" })).unwrap();
        assert!(
            run(&mut plugin, "grant", json!({ "project": "shop", "task": 3, "id": "nope", "access": "read" })).is_err()
        );
        run(&mut plugin, "remove", json!({ "project": "shop", "id": id })).unwrap();
        let grants = host.grants.lock().unwrap()["shop"].clone();
        assert!(grants.defaults.is_empty() && grants.tasks.iter().all(|t| t.grants.is_empty()), "{grants:?}");
    }

    #[test]
    fn split_tasks_change_only_their_own_saved_query() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saved.db");
        rusqlite::Connection::open(&path).unwrap();
        let (mut db, host) = start(json!({"projects":[{"id":"shop"}]}));
        let id = run(
            &mut db,
            "add",
            json!({"project":"shop","name":"A","target":{"kind":"sqlite","path":path},"password":""}),
        )
        .unwrap();
        let change = |db: &mut Database, sql: &str, saved: bool| {
            run(db, "setSavedQuery", json!({"project":"shop","id":id,"sql":sql,"saved":saved}))
        };
        let key = format!("saved/{}", id.as_str().unwrap());
        change(&mut db, "SELECT 1", true).unwrap();
        change(&mut db, "SELECT 2", true).unwrap();
        change(&mut db, "SELECT 1", true).unwrap();
        assert_eq!(host.storage.lock().unwrap()[&key], json!(["SELECT 2", "SELECT 1"]));
        change(&mut db, "SELECT 1", false).unwrap();
        assert_eq!(host.storage.lock().unwrap()[&key], json!(["SELECT 2"]));
        run(&mut db, "remove", json!({"project":"shop","id":id})).unwrap();
        assert!(change(&mut db, "SELECT 1", true).is_err());
        assert!(!host.storage.lock().unwrap().contains_key(&key));
    }

    #[test]
    fn renaming_keeps_grants_but_retargeting_rotates_identity() {
        let dir = tempfile::tempdir().unwrap();
        let (mut plugin, host) = start(json!({ "projects": [{ "id": "shop" }], "tasks": [] }));
        let (first, second) = (dir.path().join("a.db"), dir.path().join("b.db"));
        for file in [&first, &second] {
            rusqlite::Connection::open(file).unwrap().execute_batch("CREATE TABLE t (n INTEGER)").unwrap();
        }
        let target = json!({ "kind": "sqlite", "path": first });
        let id = run(&mut plugin, "add", json!({ "project": "shop", "name": "A", "target": target, "password": "" }))
            .unwrap();
        run(&mut plugin, "setDefault", json!({ "project": "shop", "id": id, "access": "read" })).unwrap();
        run(&mut plugin, "grant", json!({"project":"shop","task":3,"id":id,"access":"write"})).unwrap();
        assert_eq!(
            run(&mut plugin, "update", json!({"project":"shop","id":id,"name":"renamed","target":target})).unwrap(),
            id
        );
        assert_eq!(run(&mut plugin, "list", json!({"project":"shop","task":3})).unwrap()[0][1], "write");
        run(&mut plugin, "run", json!({"project":"shop","id":id,"operation":{"action":"query","sql":"SELECT 1"}}))
            .unwrap();
        let saved = format!("saved/{}", id.as_str().unwrap());
        host.storage.lock().unwrap().insert(saved.clone(), json!(["SELECT 1"]));
        let target = json!({ "kind": "sqlite", "path": second });
        let edit = json!({ "project": "shop", "id": id, "name": "", "target": target });
        let next = run(&mut plugin, "update", edit).unwrap();
        assert_ne!(next, id);
        assert!(plugin.connection("shop", id.as_str().unwrap()).is_err());
        assert_eq!(run(&mut plugin, "history", json!({"project":"shop","id":next})).unwrap(), json!([]));
        assert_eq!(run(&mut plugin, "list", json!({"project":"shop","task":3})).unwrap()[0][1], Value::Null);
        let id = next;
        assert!(!host.storage.lock().unwrap().contains_key(&saved));
        let list = run(&mut plugin, "list", json!({ "project": "shop" })).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0][0]["name"], "b", "named after the new file");
        assert_eq!(list[0][0]["default_access"], Value::Null);
        let tested =
            run(&mut plugin, "test", json!({ "project": "shop", "target": { "kind": "sqlite", "path": first } }))
                .unwrap();
        assert!(!tested["version"].as_str().unwrap().is_empty());
        assert_eq!(tested["tables"], 1);
        assert_eq!(run(&mut plugin, "list", json!({ "project": "shop" })).unwrap()[0][0]["ok"], true);
        let missing = json!({ "kind": "sqlite", "path": dir.path().join("none/c.db") });
        let edit = json!({ "project": "shop", "id": id, "name": "C", "target": missing });
        assert!(run(&mut plugin, "update", edit).is_err(), "only a connection that works is saved");
        assert_eq!(run(&mut plugin, "list", json!({ "project": "shop" })).unwrap()[0][0]["name"], "b");

        // Another server with the password left empty: the saved one is not sent there.
        let pg = |server: &str| json!({ "kind": "postgres", "host": server, "port": 5432, "database": "shop", "user": "app", "tls": true });
        let c = Connection {
            id: "c1".into(),
            name: "Shop".into(),
            target: parse(pg("db.local")).unwrap(),
            default_access: None,
        };
        host.storage.lock().unwrap().insert("connections/shop".into(), json!([c]));
        host.secrets.lock().unwrap().insert(secret_key(&c), "s3cret".into());
        let edit = json!({ "project": "shop", "id": "c1", "name": "Shop", "target": pg("evil.example") });
        let err = run(&mut plugin, "update", edit).unwrap_err();
        assert_eq!(err.message, duolo_core::t("db.error.passwordNeeded"));
        assert!(same_account(&c.target, &parse(pg("db.local")).unwrap()));
        assert_eq!(host.secrets.lock().unwrap().len(), 1);
    }

    #[test]
    fn passwords_are_secrets_bound_to_the_target() {
        let (plugin, host) = start(json!({ "projects": [], "tasks": [] }));
        let target = |host: &str| Target::Postgres {
            host: host.into(),
            port: 5432,
            database: "shop".into(),
            user: "app".into(),
            tls: true,
        };
        let c = Connection { id: "c1".into(), name: "Shop".into(), target: target("db.local"), default_access: None };
        host.secrets.lock().unwrap().insert(secret_key(&c), "s3cret".into());
        assert_eq!(plugin.password(&c).unwrap(), "s3cret");
        let moved = Connection { target: target("evil.example"), ..c.clone() };
        assert_ne!(secret_key(&moved), secret_key(&c), "another server never gets the saved password");
        plugin.forget_password(&c, false).unwrap();
        assert!(host.secrets.lock().unwrap().is_empty());

        // Saved before the database was a plugin: moved over when first used, and the old one stays (an older
        // Duolo reads it) until the user removes the connection.
        host.old.lock().unwrap().insert(secret_key(&c), "older".into());
        assert_eq!(plugin.password(&c).unwrap(), "older");
        assert_eq!(host.secrets.lock().unwrap().get(&secret_key(&c)).map(String::as_str), Some("older"));
        plugin.forget_password(&c, false).unwrap();
        assert_eq!(host.old.lock().unwrap().len(), 1, "tidying up leaves the old one");
        plugin.forget_password(&c, true).unwrap();
        assert!(host.old.lock().unwrap().is_empty());
    }

    #[test]
    fn only_effective_access_changes_invalidate_approvals() {
        let (mut db, _) = start(json!({"projects":[{"id":"shop"}]}));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("defaults.db");
        let target = json!({"kind":"sqlite","path":file});
        rusqlite::Connection::open(&file).unwrap().execute_batch("CREATE TABLE t (n INTEGER)").unwrap();
        let id = run(&mut db, "add", json!({"project":"shop","name":"Data","target":target,"password":""})).unwrap();
        let grant = json!({"project":"shop","task":3,"id":id,"access":"ask"});
        run(&mut db, "grant", grant.clone()).unwrap();
        let ask = [(id.as_str().unwrap(), "ask")];
        let sql = json!({"connection":"Data","sql":"INSERT INTO t VALUES (1)"});
        let request = tool(&mut db, "db_execute", &ask, sql.clone()).unwrap();
        let read_default = json!({"project":"shop","id":id,"access":"read"});
        run(&mut db, "setDefault", read_default.clone()).unwrap();
        run(&mut db, "grant", grant).unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], request.clone()).unwrap()["status"], "pending");
        let decision = json!({
            "project":"shop","task":3,"id":id,"request":request["request"],"decision":"once","target":target
        });
        run(&mut db, "resolve", decision).unwrap();
        let ask_default = json!({"project":"shop","id":id,"access":"ask"});
        run(&mut db, "setDefault", ask_default.clone()).unwrap();
        run(&mut db, "inherit", json!({"task":3,"id":id})).unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], request).unwrap()["status"], "completed");
        let inherited = tool(&mut db, "db_execute", &ask, sql).unwrap();
        run(&mut db, "setDefault", ask_default).unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], inherited.clone()).unwrap()["status"], "pending");
        run(&mut db, "setDefault", read_default).unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], inherited).unwrap()["status"], "unavailable");
    }

    #[test]
    fn approvals_are_bound_to_task_connection_and_exact_statement() {
        let (mut plugin, _) = start(json!({"projects":[{"id":"shop"}]}));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.db");
        let conn = rusqlite::Connection::open(&file).unwrap();
        conn.execute_batch("CREATE TABLE t (n INTEGER)").unwrap();
        let count = || conn.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).unwrap();
        let id = run(
            &mut plugin,
            "add",
            json!({"project":"shop","name":"sample","target":{"kind":"sqlite","path":file},"password":""}),
        )
        .unwrap();
        let grant = json!({"project":"shop","task":3,"id":id,"access":"ask"});
        run(&mut plugin, "grant", grant.clone()).unwrap();
        let ask = [(id.as_str().unwrap(), "ask")];
        let sql = json!({"connection":"sample","sql":"INSERT INTO t VALUES (?1)","params":[7]});
        let queued = tool(&mut plugin, "db_execute", &ask, sql.clone()).unwrap();
        assert_eq!(queued["executed"], false);
        assert_eq!(count(), 0);
        let mut decision = json!({"task":4,"project":"shop","id":id,"request":queued["request"],"decision":"once","target":{"kind":"sqlite","path":file},"sql":"DROP TABLE t"});
        assert!(run(&mut plugin, "resolve", decision.clone()).is_err());
        decision["task"] = json!(3);
        let mut stale = decision.clone();
        stale["target"]["path"] = json!("another.db");
        assert!(plugin.resolve(stale).is_err());
        let job = plugin.resolve(decision.clone()).unwrap();
        assert_eq!(tool(&mut plugin, "db_request_status", &[], decision.clone()).unwrap()["status"], "pending");
        assert!(plugin.resolve(decision.clone()).is_err());
        job().unwrap();
        assert_eq!(count(), 1);
        let mut refusal = decision.clone();
        refusal["request"] = tool(&mut plugin, "db_execute", &ask, sql.clone()).unwrap()["request"].clone();
        refusal["decision"] = json!("deny");
        assert_eq!(tool(&mut plugin, "db_execute", &ask, sql.clone()).unwrap()["status"], "busy");
        run(&mut plugin, "resolve", refusal.clone()).unwrap();
        assert_eq!(tool(&mut plugin, "db_request_status", &[], refusal).unwrap()["status"], "denied");
        assert_eq!(count(), 1);
        let pending = tool(&mut plugin, "db_execute", &ask, sql).unwrap();
        decision["request"] = pending["request"].clone();
        run(&mut plugin, "grant", json!({"project":"shop","task":3,"id":id,"access":null})).unwrap();
        assert!(plugin.resolve(decision.clone()).is_err());
        assert_eq!(tool(&mut plugin, "db_request_status", &[], queued).unwrap()["status"], "unavailable");
        let read =
            tool(&mut plugin, "db_request_access", &[], json!({"reason":"Read a sample","sql":"SELECT n FROM t"}))
                .unwrap();
        decision["request"] = read["request"].clone();
        run(&mut plugin, "resolve", decision.clone()).unwrap();
        assert_eq!(
            tool(&mut plugin, "db_request_status", &[], decision.clone()).unwrap()["result"]["rows"],
            json!([["7"]])
        );
        assert_eq!(tool(&mut plugin, "db_request_status", &[], decision).unwrap()["status"], "unavailable");
        assert!(tool(&mut plugin, "db_query", &[], json!({"connection":id,"sql":"SELECT n FROM t"})).is_err());
        let list = run(&mut plugin, "activity", json!({"project":"shop","task":3})).unwrap();
        let record = &list["records"][0]["record"]["id"];
        assert_eq!(record, &read["request"]);
        assert_eq!(
            run(&mut plugin, "activity", json!({"project":"shop","task":3,"record":record})).unwrap()["rows"],
            json!([["7"]])
        );
        assert_eq!(
            run(&mut plugin, "activity", json!({"project":"shop","task":4,"record":record})).unwrap(),
            Value::Null
        );
    }

    #[test]
    fn approval_preserves_integer_precision_and_retarget_retires_history() {
        let (mut db, _) = start(json!({"projects":[{"id":"shop"}]}));
        let pending = tool(&mut db, "db_request_access", &[], json!({"reason":"test"})).unwrap();
        assert_eq!(pending["status"], "no_connections");
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.sqlite");
        let second = dir.path().join("second.sqlite");
        for path in [&first, &second] {
            rusqlite::Connection::open(path).unwrap().execute_batch("CREATE TABLE t (v INTEGER)").unwrap();
        }
        let id = run(
            &mut db,
            "add",
            json!({"project":"shop","name":"Data","target":{"kind":"sqlite","path":first},"password":""}),
        )
        .unwrap();
        let grant = json!({"project":"shop","task":3,"id":id,"access":"ask"});
        run(&mut db, "grant", grant).unwrap();
        let ask = [(id.as_str().unwrap(), "ask")];
        let sql = json!({"connection":"Data","sql":"INSERT INTO t VALUES (?1)","params":[9007199254740993_i64]});
        let req = tool(&mut db, "db_execute", &ask, sql).unwrap();
        let activity = run(&mut db, "activity", json!({"project":"shop","task":3})).unwrap();
        assert_eq!(activity["pending"]["operation"]["paramsText"], "[9007199254740993]");
        assert!(activity["pending"]["operation"].get("params").is_none());
        let decision = json!({"task":3,"project":"shop","id":id,"request":req["request"],"decision":"once","target":{"kind":"sqlite","path":first}});
        run(&mut db, "resolve", decision).unwrap();
        let v: i64 =
            rusqlite::Connection::open(&first).unwrap().query_row("SELECT v FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 9007199254740993_i64);
        run(&mut db, "grant", json!({"project":"shop","task":3,"id":id,"access":"write"})).unwrap();
        let new_id = run(
            &mut db,
            "update",
            json!({"project":"shop","id":id,"name":"Data","target":{"kind":"sqlite","path":second}}),
        )
        .unwrap();
        let list = run(&mut db, "list", json!({"project":"shop","task":3})).unwrap();
        assert_ne!(new_id, id);
        let hist = run(&mut db, "history", json!({"project":"shop","id":new_id})).unwrap();
        let act = run(&mut db, "activity", json!({"project":"shop","task":3})).unwrap();
        assert_eq!(list[0][1], Value::Null);
        assert_eq!(hist, json!([]));
        assert_eq!(act["records"], json!([]));
    }

    #[test]
    fn manual_grant_resolves_only_the_linked_request_and_running_results_survive() {
        let (mut db, _) = start(json!({"projects":[{"id":"shop"}]}));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local.sqlite");
        rusqlite::Connection::open(&path).unwrap().execute_batch("CREATE TABLE t (v INTEGER)").unwrap();
        let id = run(
            &mut db,
            "add",
            json!({"project":"shop","name":"Data","target":{"kind":"sqlite","path":path},"password":""}),
        )
        .unwrap();
        let req = tool(&mut db, "db_request_access", &[], json!({"reason":"review"})).unwrap();
        run(&mut db, "grant", json!({"project":"shop","task":3,"id":id,"access":"read"})).unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], req.clone()).unwrap()["status"], "pending");
        run(&mut db, "grant", json!({"project":"shop","task":3,"id":id,"access":"read","request":req["request"]}))
            .unwrap();
        assert_eq!(tool(&mut db, "db_request_status", &[], req).unwrap()["status"], "granted");
        let mut job1 = None;
        let mut original = Value::Null;
        for i in 0..17 {
            let req = tool(&mut db, "db_request_access", &[], json!({"reason":"read","sql":"SELECT 1"})).unwrap();
            let job=db.resolve(json!({"task":3,"project":"shop","id":id,"request":req["request"],"decision":"once","target":{"kind":"sqlite","path":path}})).unwrap();
            if i == 0 {
                original = req.clone();
                job1 = Some(job);
            } else {
                job().unwrap();
            }
        }
        let before = tool(&mut db, "db_request_status", &[], original.clone()).unwrap();
        job1.unwrap()().unwrap();
        let after = tool(&mut db, "db_request_status", &[], original).unwrap();
        assert_eq!(before["status"], "pending");
        assert_eq!(after["status"], "completed");
        let mut sql = "SELECT 1".to_string();
        sql.push_str(&" ".repeat(2048 - sql.len()));
        sql.push_str(" WHERE 0");
        run(&mut db, "run", json!({"project":"shop","id":id,"operation":{"action":"query","sql":sql}})).unwrap();
        let hist = run(&mut db, "history", json!({"project":"shop","id":id})).unwrap();
        assert_eq!(hist[0]["complete"], false);
    }

    #[test]
    fn schema_pages_and_dropped_jobs() {
        let (mut db, _) = start(json!({"projects":[{"id":"shop"}]}));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local.sqlite");
        let conn = rusqlite::Connection::open(&path).unwrap();
        let sql = (0..201).map(|i| format!("CREATE TABLE table_{i:03} (v INTEGER);")).collect::<String>();
        conn.execute_batch(&sql).unwrap();
        let id = run(
            &mut db,
            "add",
            json!({"project":"shop","name":"Data","target":{"kind":"sqlite","path":path},"password":""}),
        )
        .unwrap();
        let results = run(&mut db, "run", json!({"project":"shop","id":id,"operation":{"action":"schema"}})).unwrap();
        assert_eq!(results["truncated"], true);
        let page = run(&mut db, "run", json!({"project":"shop","id":id,"operation":{"action":"schema","offset":200}}))
            .unwrap();
        assert_eq!(page["rows"][0][1], "table_200");
        assert_eq!(page["truncated"], false);
        for (search, n) in [("TABLE_200", 1), ("%", 0), ("_", 200)] {
            let page = tool(
                &mut db,
                "db_describe",
                &[(id.as_str().unwrap(), "read")],
                json!({"connection":id,"search":search}),
            )
            .unwrap();
            assert_eq!(page["rows"].as_array().unwrap().len(), n);
        }
        let req = tool(&mut db, "db_request_access", &[], json!({"reason":"read"})).unwrap();
        let job=db.resolve(json!({"task":3,"project":"shop","id":id,"request":req["request"],"decision":"read","target":{"kind":"sqlite","path":path}})).unwrap();
        drop(job);
        let list = run(&mut db, "list", json!({"project":"shop","task":3})).unwrap();
        let status = tool(&mut db, "db_request_status", &[], req).unwrap();
        assert_eq!(list[0][1], "read");
        assert_eq!(status["status"], "granted");
        let req = tool(&mut db, "db_request_access", &[], json!({"reason":"read","sql":"SELECT 1"})).unwrap();
        drop(db.resolve(json!({"task":3,"project":"shop","id":id,"request":req["request"],"decision":"once","target":{"kind":"sqlite","path":path}})).unwrap());
        let status = tool(&mut db, "db_request_status", &[], req).unwrap();
        assert_eq!(status["status"], "failed");
        assert_eq!(status["executed"], false);
    }
}
