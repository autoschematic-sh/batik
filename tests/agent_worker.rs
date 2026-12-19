#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use autoschematic_core::{
    bundle::UnbundleResponseElement,
    connector::{
        Connector, ConnectorOutbox, FilterResponse, GetResourceResponse, OpExecResponse,
        PlanResponseElement, SkeletonResponse,
    },
    tarpc_bridge,
};
use serde_json::{Value, json};

const ADDRESS: &str = "resource.ron";
const LOCAL: &str = "dev/resource.ron";
const REMOTE: &str = ".fixture-remote";

struct Fixture;

#[async_trait]
impl Connector for Fixture {
    async fn new(_: &str, _: &Path, _: ConnectorOutbox) -> Result<Arc<dyn Connector>> {
        Ok(Arc::new(Fixture))
    }

    async fn init(&self) -> Result<()> {
        Ok(())
    }

    async fn filter(&self, path: &Path) -> Result<FilterResponse> {
        Ok(match path.to_str() {
            Some(ADDRESS | "second.ron" | "third.ron") => FilterResponse::Resource,
            Some("policies/service.policy") => FilterResponse::Resource | FilterResponse::Metric,
            Some("stack.bundle") => FilterResponse::Bundle,
            _ => FilterResponse::None,
        })
    }

    async fn unbundle(&self, _: &Path, bytes: &[u8]) -> Result<Vec<UnbundleResponseElement>> {
        Ok(vec![UnbundleResponseElement {
            addr: if bytes == b"escape" {
                "../escape"
            } else {
                "policies/service.policy"
            }
            .into(),
            contents: bytes.to_vec(),
        }])
    }

    async fn list(&self, _: &Path) -> Result<Vec<PathBuf>> {
        Ok(vec![ADDRESS.into()])
    }

    async fn get(&self, path: &Path) -> Result<Option<GetResourceResponse>> {
        Ok(Some(GetResourceResponse {
            resource_definition: if path == Path::new(ADDRESS) {
                fs::read(REMOTE)?
            } else {
                b"original".to_vec()
            },
            virt_addr: None,
            outputs: None,
        }))
    }

    async fn plan(
        &self,
        _: &Path,
        current: Option<Vec<u8>>,
        desired: Option<Vec<u8>>,
    ) -> Result<Vec<PlanResponseElement>> {
        if current == desired {
            return Ok(vec![]);
        }
        Ok(vec![PlanResponseElement {
            op_definition: String::from_utf8(desired.context("Missing fixture definition")?)?,
            friendly_message: Some("Update the fixture".into()),
            writes_outputs: vec!["updated".into()],
        }])
    }

    async fn op_exec(&self, path: &Path, definition: &str) -> Result<OpExecResponse> {
        if path == Path::new("second.ron") {
            anyhow::bail!("Fixture failure");
        }
        ensure!(path == Path::new(ADDRESS), "Unexpected execution address");
        fs::write(REMOTE, definition)?;
        Ok(OpExecResponse {
            outputs: Some([("updated".into(), Some("yes".into()))].into()),
            friendly_message: Some("Fixture updated".into()),
        })
    }

    async fn get_skeletons(&self) -> Result<Vec<SkeletonResponse>> {
        Ok(vec![SkeletonResponse {
            addr: ADDRESS.into(),
            body: b"\"example\"".to_vec(),
        }])
    }
}

#[test]
#[ignore = "launched by the worker integration test"]
fn fixture_connector() -> Result<()> {
    let socket =
        std::env::var_os("BATIK_TEST_CONNECTOR_SOCKET").context("Missing fixture socket")?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(tarpc_bridge::launch_server::<Fixture>(
            "fixture",
            Path::new("dev"),
            Path::new(&socket),
            tokio::sync::broadcast::channel(8).0,
        ))
}

struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Worker {
    fn start(root: &Path) -> Result<Self> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_batik"))
            .arg("--connector-worker")
            .current_dir(root)
            .env("BATIK_TEST_EXECUTABLE", std::env::current_exe()?)
            .env("AUTOSCHEMATIC_SANDBOX", "false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().context("Missing worker reply stream")?);
        Ok(Self {
            child,
            output,
            next: 0,
        })
    }

    fn send(&mut self, command: Value) -> Result<Value> {
        self.next += 1;
        let input = self
            .child
            .stdin
            .as_mut()
            .context("Missing worker request stream")?;
        writeln!(input, "{}", json!({"id":self.next,"command":command}))?;
        for line in (&mut self.output).lines() {
            if let Some(event) = line?.strip_prefix("BATIK ") {
                let event: Value = serde_json::from_str(event)?;
                if event["id"] == self.next {
                    return Ok(event);
                }
            }
        }
        anyhow::bail!("Connector worker stopped")
    }

    fn tool(&mut self, tool: Value) -> Result<Value> {
        let response = self.send(json!({"Agent":tool}))?;
        ensure!(response.get("error").is_none(), "{response}");
        Ok(response["data"].clone())
    }

    fn plan(&mut self) -> Result<u64> {
        let data = self.tool(json!({"action":"plan","paths":[LOCAL]}))?;
        assert_eq!(data["review"]["status"], "pending", "{data}");
        assert_eq!(
            data["review"]["rows"][0]["operations"][0]["friendly_message"],
            "Update the fixture"
        );
        let diff = data["review"]["rows"][0]["diff"]
            .as_str()
            .context("Missing resource diff")?;
        assert!(diff.contains("--- Live") && diff.contains("+++ Proposed"));
        data["review"]["id"].as_u64().context("Missing review ID")
    }

    fn decide(&mut self, id: u64, approve: bool) -> Result<Value> {
        self.send(json!({"Review":{"plan":id,"approve":approve}}))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

#[test]
fn plans_require_a_single_fresh_approval_and_apply_to_the_open_worktree() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let repo = git2::Repository::init(root)?;
    let connector = root.join("connector");
    fs::write(
        &connector,
        "#!/bin/sh\nBATIK_TEST_CONNECTOR_SOCKET=\"$3\" exec \"$BATIK_TEST_EXECUTABLE\" --exact fixture_connector --ignored\n",
    )?;
    fs::set_permissions(&connector, fs::Permissions::from_mode(0o700))?;
    fs::write(
        root.join("autoschematic.ron"),
        r#"AutoschematicConfig(prefixes: {"dev": Prefix(connectors: [
            Connector(shortname: "fixture", spec: Binary(path: "./connector")),
        ])})"#,
    )?;
    fs::create_dir(root.join("dev"))?;
    fs::write(root.join(LOCAL), "\"first draft\"")?;
    fs::write(root.join(REMOTE), "\"live\"")?;
    let mut worker = Worker::start(root)?;

    let templates =
        worker.tool(json!({"action":"templates","prefix":"dev","connector":"fixture"}))?;
    assert_eq!(templates["items"][0]["path"], LOCAL);
    assert_eq!(
        worker.tool(json!({"action":"scan","folder":"dev"}))?["count"],
        0
    );

    let scan = worker.send(json!({"Ide":{"operation":"scan","address":"dev"}}))?;
    assert_eq!(scan["data"]["count"], 0, "{scan}");
    assert_eq!(fs::read_to_string(root.join(LOCAL))?, "\"first draft\"");
    let scan = worker.send(json!({"Ide":{"operation":"scan","address":"dev","overwrite":true}}))?;
    assert_eq!(scan["data"]["count"], 1, "{scan}");
    assert_eq!(fs::read_to_string(root.join(LOCAL))?, "\"live\"");
    fs::write(root.join(LOCAL), "\"first draft\"")?;

    let bundle = "dev/stack.bundle";
    let child = "dev/policies/service.policy";
    let created = worker.tool(json!({"action":"write","path":bundle,"content":"policy text"}))?;
    let expanded = worker.tool(json!({"action":"unbundle","path":bundle}))?;
    assert_eq!(expanded["children"], json!([child]));
    assert_eq!(
        worker.tool(json!({"action":"read","path":child}))?["content"],
        "policy text"
    );
    let map = root.join("dev/.bundle/policies/service.policy.bun.ron");
    assert!(fs::read_to_string(&map)?.contains("stack.bundle"));
    fs::remove_file(&map)?;
    assert!(
        worker
            .send(json!({"Agent":{"action":"unbundle","path":bundle}}))?
            .get("error")
            .is_some()
    );
    assert_eq!(fs::read_to_string(root.join(child))?, "policy text");
    worker.tool(
        json!({"action":"write","path":bundle,"content":"escape","revision":created["revision"]}),
    )?;
    assert!(
        worker
            .send(json!({"Agent":{"action":"unbundle","path":bundle}}))?
            .get("error")
            .is_some()
    );
    assert!(!root.join("escape").exists());
    worker.tool(json!({"action":"add_prefix","prefix":"stage"}))?;
    worker.tool(json!({"action":"add_connector","prefix":"stage","connector":"fixture","source_prefix":"dev"}))?;
    assert!(
        fs::read_to_string(root.join("autoschematic.ron"))?
            .matches("Binary(")
            .count()
            == 2
    );
    let first = worker.plan()?;
    assert_eq!(fs::read_to_string(root.join(REMOTE))?, "\"live\"");
    assert_eq!(worker.decide(first, false)?["data"]["status"], "denied");
    assert!(worker.decide(first, true)?.get("error").is_some());
    assert_eq!(fs::read_to_string(root.join(REMOTE))?, "\"live\"");

    let stale = worker.plan()?;
    fs::write(root.join(LOCAL), "\"edited after review\"")?;
    assert_eq!(worker.decide(stale, true)?["data"]["status"], "stale");
    assert_eq!(fs::read_to_string(root.join(REMOTE))?, "\"live\"");

    let stale = worker.plan()?;
    fs::write(root.join(REMOTE), "\"external change\"")?;
    assert_eq!(worker.decide(stale, true)?["data"]["status"], "stale");
    assert_eq!(
        fs::read_to_string(root.join(REMOTE))?,
        "\"external change\""
    );

    let locked = worker.plan()?;
    let lock = root.join(".autoschematic.safety.lock");
    fs::write(&lock, "LOCK")?;
    assert_eq!(worker.decide(locked, true)?["data"]["status"], "stale");
    fs::remove_file(&lock)?;

    let approved = worker.plan()?;
    assert_eq!(worker.decide(approved, true)?["data"]["status"], "applied");
    assert_eq!(
        fs::read_to_string(root.join(REMOTE))?,
        "\"edited after review\""
    );
    assert!(worker.decide(approved, true)?.get("error").is_some());
    let outputs = root.join(".autoschematic/dev/resource.ron.out.json");
    assert!(fs::read_to_string(outputs)?.contains("updated"));

    fs::write(root.join(REMOTE), "\"drifted\"")?;
    let drift = worker.tool(json!({"action":"drift","path":LOCAL}))?;
    assert_eq!(drift["status"], "drifted");
    worker.tool(json!({"action":"accept_remote","path":LOCAL,"revision":drift["revision"]}))?;
    assert_eq!(fs::read_to_string(root.join(LOCAL))?, "\"drifted\"");
    // A later connector failure must preserve the successes and skip remaining paths.
    let second = "dev/second.ron";
    let third = "dev/third.ron";
    for path in [LOCAL, second, third] {
        fs::write(root.join(path), "replacement")?;
    }
    let multi = worker.tool(json!({"action":"plan","paths":[third,LOCAL,second]}))?;
    let id = multi["review"]["id"]
        .as_u64()
        .context("Missing review ID")?;
    let result = worker.decide(id, true)?;
    assert_eq!(result["data"]["status"], "failed", "{result}");
    assert_eq!(
        result["data"]["outcomes"],
        json!({
            (LOCAL): {"state":"applied","completed":1},
            (second): {"state":"stopped","completed":0},
            (third): {"state":"skipped"}
        })
    );
    assert_eq!(fs::read_to_string(root.join(REMOTE))?, "replacement");
    assert!(worker.decide(id, true)?.get("error").is_some());
    let fresh = worker.tool(json!({"action":"plan","paths":[LOCAL,second,third]}))?;
    assert_eq!(fresh["review"]["rows"][0]["change"], "No changes");
    assert_eq!(fresh["review"]["status"], "pending");
    assert!(repo.index()?.is_empty());

    Ok(())
}
