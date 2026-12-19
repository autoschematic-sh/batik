# Batik

Batik is a Rust and Qt desktop workbench for Autoschematic. A project is a Git working tree with `autoschematic.ron` at its root. Prefixes, connector names, and resource paths come from that configuration.

## Run

Build on Linux with Rust, a C++ toolchain, CMake, protoc, D-Bus development headers, and Qt 6.10 or later. QtBridge needs Qt Base development and private headers, Qt Declarative development headers, and the Qt Quick Controls and Dialogs modules. Set `QMAKE=qmake6` if your default qmake belongs to Qt 5. Install Neovim for embedded source viewing and configuration editing.

```sh
cargo run --locked
cargo run --locked -- /path/to/your/repository
```

If `autoschematic.ron` is invalid, Batik opens the project and shows the parse error in **Errors**. Edit the configuration in Neovim and save with **:write** or the platform Save shortcut. Batik reloads it and clears the parse error after a successful repair. Connector operations wait for a valid configuration.

Launching without a folder shows recent projects. **File → Open project** uses the system folder chooser. On KDE, Batik prefers KDialog. On GTK desktops, it prefers Zenity. Qt handles folder selection when neither helper is available.

## Inspect a project

Open files from the activity rail. Local tabs share one Neovim process and retain their cursor and scroll positions. The status bar lock indicates whether the current file is editable. Double-click a tab or use its context menu to pin it. Choose a saved color theme from **Theme** or **Preferences**, including Solarized Dark/Light, Dracula, Nord, Gruvbox, Catppuccin, One Dark and GitHub Light. The palette applies to the workbench, terminal and source viewers.

**Remote resources** lists the selected prefix and connector. Select a resource for a snapshot. From the snapshot tab's context menu, open its comparison if a local definition exists. From **Files**, right-click a resource and choose **Rescan Infra** to fetch a fresh comparison. Batik resolves the owner using the connector's prefix-relative `filter()` result. It caches claims and misses per connector process. Adding a connector lets it check previously unclaimed addresses again. The file tree uses distinct icons for configured prefixes, resources and connector-specific files.

Right-click a project folder and choose **Scan Infra from Here** to import missing definitions under it. The dialog skips existing definitions by default. Select **Overwrite existing definitions** only if you want to replace local edits with remote state. The project-folder menu scans the entire repository. Scan writes definitions and Autoschematic output maps into the working tree and leaves them unstaged. The single-file import in **Remote resources** preserves existing files. **Show output** displays progress and errors.

**Running connectors** groups Batik's live processes by prefix and shows CPU usage and memory. **Prefix builder** shows prefix layout and creates or removes prefix configurations. Its **Manage Connectors** button opens a main-pane tab for adding and removing connectors, checking local availability and running the project-wide `autoschematic install` command. Removing a prefix or connector changes the configuration and leaves files and shared installed packages on disk. The offline package list contains the names, versions and protocols from the [Autoschematic connector catalogue](https://autoschematic.sh/catalogue/).

## Review and apply

Right-click a resource under **Files** and select **Review plan…**. Batik asks the configured connector to compare the saved file with live state. You can do this without a model or provider account. Review uses the working tree, including unstaged changes. A CLI plan based on staged files can differ.

**Details** shows the diff from live state to the rendered proposal, operation payloads and output keys. **Approve & apply** rechecks the plan and authorizes its operations once. Deletions require a separate confirmation. **Deny** leaves live state unchanged. Pending plans expire when the project closes.

If an apply stops midway, the card shows completed operations by resource and identifies skipped paths. Earlier operations can remain in effect. Verify live state after a failure or interruption. **Plan again** checks all the same paths against current data and requires fresh approval for any remaining changes.

## Work with the agent

Open a Git project and choose **Agent → Settings → Connection**. The provider selector in the sidebar determines which connection you are editing.

- **OpenAI / Codex** supports **Continue with ChatGPT** and OpenAI API keys. ChatGPT registers Batik through the browser on first sign-in. Select an account and workspace, authorize plan usage, then return to Batik. Each saved account has its own model list. [OpenAI registration and sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)
- **Claude** supports **Sign in to Claude Console** with the official Claude Platform CLI (`ant`) on your PATH. The CLI opens a browser, stores its workspace credentials in a dedicated Batik profile, and refreshes access tokens for Messages API requests. You can also enter a Claude Console API key directly. [Claude CLI authentication](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/authentication)
- **Compatible API** accepts a Chat Completions base URL and an optional API key. Use HTTPS for a remote service or a loopback URL such as `http://127.0.0.1:8000/v1`. Choose a model that supports function calls. **Refresh models** reloads the provider’s catalog and **Custom…** accepts a model ID.

Batik stores entered API keys in the operating system’s credential store. It uses the same store to protect the encryption key for each ChatGPT session. On Linux this requires an unlocked Secret Service collection. Environment-based setups can use `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, or `BATIK_COMPATIBLE_BASE_URL` and `BATIK_COMPATIBLE_API_KEY`. Chat history and requested tool results are sent to the selected provider.

Use **+** to start a conversation and **Search** to find a message, tool result or plan across the project’s history. Selecting a match jumps to its message. Responses appear as they arrive. **Edit** replaces a user message and resends from that point. Batik keeps transcripts per Git working tree. Editing a conversation preserves changes already made to files or infrastructure.

**Settings → Usage & limits** shows estimated API spend for the conversation, broken down by model. Enter a USD limit to cap subsequent requests, including each tool follow-up. Batik reserves a conservative input estimate and reduces the output allowance to fit the remaining budget. It settles the reservation when the provider reports usage. An interrupted or unmetered request can retain its reservation. Set custom input and output prices for an unlisted model. Bundled rates use December 2026 standard API pricing. ChatGPT plan usage and limits are available in ChatGPT Settings. [OpenAI API pricing](https://developers.openai.com/api/docs/pricing) · [Claude API pricing](https://platform.claude.com/docs/en/about-claude/pricing) · [ChatGPT usage](https://chatgpt.com/settings/usage)

New conversations allow inspection and planning. Enable **Allow local edits and installs** for a conversation to let the agent change the working tree and install connectors without prompting for each action. Live operations still require approval. Only open trusted projects and connectors. Even inspections can run configured connector code.

With local edits enabled, the agent can manage prefixes and connectors, use configured local connector sources, edit connector-owned text formats, render templates, expand bundles, scan, import and resolve drift. Generated bundle files carry Autoschematic ownership metadata. The **Context…** control on a Kubernetes connector and the agent’s `kube_contexts` action list named contexts from the effective kubeconfig. Selecting a context writes a small overlay under the prefix and records the source kubeconfig paths in `autoschematic.ron`. If the source paths are machine-specific, configure them for the machine that runs the connector.

Ask the agent to check drift on a resource and plan a change. Agent plans use the same review controls. The Output panel opens for Autoschematic actions from both the agent and the workbench. Conversation history stores tool results and plan details as local JSON until you edit or delete it. These can include sensitive resource values.

## Trace a proposed change

Open **Resource map** from the activity rail (**Ctrl+Shift+M**). For example, before replacing a shared VPC, select its definition and look under **Used by**. An EC2 instance in another prefix can appear here when its spec contains the VPC ID from the recorded output map.

- **Reads from** leads upstream to a producer. **Used by** leads downstream to a consumer. Arrows point from the producer to the consumer. The diagram shows up to three direct neighbors on each side, and the field list includes every connection. Select a neighboring file to follow the chain. The sidebar groups files connected by any number of links, and its filter searches full project paths.
- A solid line represents a declared `out://address[key]` reference in the consumer’s prefix. Batik follows physical-to-virtual pointers and flags an unrecorded output key. A dashed line represents a whole string field that equals exactly one recorded output value anywhere in the project. Multiple candidate outputs appear under **Needs review** and leave the groups separate. The **to review** filter finds files with competing matches, unresolved references, or read errors.
- Each field connection shows the output key, the reading field, and the evidence. **Line** opens the consumer at the referenced line. **Open use** opens the definition when the decoder cannot supply a source position. If the file has changed since the scan, Batik opens its current contents and flags the change. Select the map tab to return to the resource you were investigating.
- Use Neovim’s `/` search in local files. In remote snapshots or the fallback text viewer, **Ctrl+F** opens literal search.

The map scans saved RON, JSON, and YAML definitions in configured prefixes, including untracked files that Git would show. It reads Autoschematic’s `.autoschematic/<prefix>/<address>.out.json` files directly, including ignored output maps. A recorded output can appear even when its definition is absent. Opening the map or pressing **F5** there refreshes this local snapshot. Parse and read failures are available under **Scan issues**. Live state is available through **Rescan Infra** and **Remote resources**.

## Terminal and editor

Open **View → Project terminal** or press **Ctrl+Shift+T** from the workbench to start a shell in the project root. Run commands such as `autoschematic --help` there. **Output** shows connector activity and preserves ANSI colors. **Errors** shows configuration errors, operation failures and diagnostics from open files. **Terminal** retains the shell and its scrollback when you switch tabs or hide the panel.

Batik launches an isolated Neovim instance for local UTF-8 text files up to 2 MiB. The editor enables syntax highlighting and shares one `autoschematic-lsp` process across the project's RON, JSON and YAML tabs when available. Press **K** or pause over a symbol to see hover documentation. Pointer hover leaves the editing cursor in place. Only `autoschematic.ron` is editable. If Neovim is unavailable, local files open in the built-in read-only preview.

Use **Ctrl+Shift+C** to copy a selection and **Ctrl+Shift+V** to paste. Mouse-aware programs receive terminal mouse events. Hold **Shift** during a drag to select terminal text, or while scrolling to browse shell history.

## Connectors and projects

**File → New project** accepts a prefix and one or more starters for Kubernetes, AWS S3, AWS Route 53, Snowflake, or GitHub. Choose an empty folder. Batik writes the Git project and opens the configuration. Install the selected connector executables and configure their credentials through the normal Autoschematic workflow. For example, the Kubernetes and GitHub starters use these published packages.

```sh
cargo install --locked autoschematic-connector-k8s --version 0.14.0
cargo install --locked autoschematic-connector-github --version 0.14.0
```

Existing projects can use other compatible connectors and installation specs, including `Binary` and `CargoLocal`. The builder preserves existing custom connector specifications, comments, environments and unrelated prefix settings.

The Kubernetes connector resolves the current context from kubeconfig and uses `k8s/default/` in its addresses. Its definitions omit runtime fields such as pod status and resource version. To work with several clusters, give each prefix its own kubeconfig. For example, a prefix in `autoschematic.ron` can contain the following entry.

```ron
"clusters/staging": Prefix(
    env: { "KUBECONFIG": "/path/to/staging.kubeconfig" },
    connectors: [
        Connector(shortname: "k8s", spec: Cargo(name: "autoschematic-connector-k8s")),
    ],
),
```

## Operational intent

For a shared-network change, a network engineer proposing a VPC replacement needs to identify which application definitions warrant review.

| Question | Design consequence |
| --- | --- |
| Why open the VPC before editing it? | Identify consumers of its current identity. Open the map from the definition and show outgoing uses. |
| Why search beyond the network folder? | An application team can copy the same ID into a different account or provider’s spec. Index every configured prefix together and keep each path visible. |
| Why distinguish evidence types? | A declared reference and a copied literal carry different confidence. Show the reference or value and surface competing producers. |
| Why follow the connection into the viewer? | The consumer’s field tells its owner what to review. Open that exact use and keep the investigation available in its tab. |
| Why derive the groups again after a scan? | A changed field can move a consumer between groups. Saved definitions and output maps let the next engineer reproduce the investigation from the working tree. |

## Implementation

Rust uses the configuration types and connector runtime from `autoschematic-core` 0.14.9. A persistent worker runs in each open repository's directory and owns its connector processes. Closing the project releases those processes and their filter caches. QtBridge embeds the QML interface. Neovim and the project shell use a PTY engine backed by `alacritty_terminal`. They use the same native `TerminalSurface` as the Output and Errors transcripts.

`TerminalSurface` uses its window's scene graph and owns its nodes with the item. Additional renderers can attach as sibling Qt Quick items, with device and texture integration scoped to the renderer that needs it.

Run the Rust suite with `cargo test --locked`. The Qt Quick interaction tests run headlessly with Qt’s test runner.

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner-qt6 -input tests/ui
```

## Packaging

See [packaging/README.md](packaging/README.md) for AppImage, macOS DMG and Windows installer builds, and [website/README.md](website/README.md) for the batik.sh download integration.

## License

Batik is licensed under the [GNU Affero General Public License, version 3](LICENSE).
