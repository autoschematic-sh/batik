# Batik

Batik is a Rust and Qt desktop workbench for Autoschematic. A project is a Git working tree with `autoschematic.ron` at its root. Prefixes, connector names, and resource paths come from that configuration.

## Run

Build on Linux with Rust, a C++ toolchain, CMake, protoc, and Qt 6.10 or later. QtBridge needs Qt Base development and private headers, Qt Declarative development headers, and the Qt Quick Controls and Dialogs modules. Set `QMAKE=qmake6` if your default qmake belongs to Qt 5. Install a terminal editor for embedded editing.

```sh
cargo run --locked
cargo run --locked -- /path/to/your/repository
```

Launching without a folder shows recent projects. **File → Open project** uses the system folder chooser. On KDE, Batik prefers KDialog. On GTK desktops, it prefers Zenity. Qt handles folder selection when neither helper is available.

## Review a resource

1. Open **Remote** and select a prefix and connector. Batik remembers the last selection for the project. The resource count and fetch time identify the cached inventory. **F5** lists again. **Show output** streams connector activity and errors.
2. Filter by any part of a resource address. Select a result to fetch its definition. **Import file** creates its working-tree definition and any Autoschematic output maps and physical-to-virtual pointer that the connector supplies. Import uses the connector's virtual address and preserves existing files.
3. From **Files**, right-click a resource and compare it with its connector. The left pane shows the fetched definition. The right pane shows the working tree. Each side has its own line numbers and horizontal scroll. Vertical movement is shared. Drag the divider to resize the panes, use **F7** or **Shift+F7** to step between changes, or use **Ctrl+B** to give the comparison the whole window.
4. Choose **Edit local** to open the selected terminal editor. Save and exit to return to the comparison and fetch the resource again. Imports and saves leave changes unstaged for Git review. Use the Autoschematic CLI to plan and apply staged changes.

## Terminal and editor

Open **View → Project terminal** or press **Ctrl+Shift+T** from the workbench to start a shell in the project root. Run commands such as `autoschematic --help` there. The panel's **Output** tab shows connector activity. The **Terminal** tab retains the shell and its scrollback when you switch tabs or hide the panel.

Choose **View → Select terminal editor** to pick an installed editor or enter an executable with arguments. Batik starts with `$VISUAL` or `$EDITOR` when available and also suggests installed terminal editors. Choose `nvim --clean` for a clean Neovim session or `nvim` to load your configuration. Neovim's `:w`, `:wq`, and Batik's **Save** action use the guarded write path. Other editors work on a temporary draft, which Batik applies after a successful exit. The save path checks for external file changes and validates `autoschematic.ron`. The inspector and save path support UTF-8 text up to 2 MiB.

Use **Ctrl+Shift+C** to copy a selection and **Ctrl+Shift+V** to paste. Mouse-aware programs receive terminal mouse events. Hold **Shift** during a drag to select terminal text, or while scrolling to browse shell history.

## Connectors and projects

**File → New project** accepts a prefix and one or more starters for Kubernetes, AWS S3, AWS Route 53, Snowflake, or GitHub. Choose an empty folder. Batik writes the Git project and opens the configuration. Install the selected connector executables and configure their credentials through the normal Autoschematic workflow. For example, the Kubernetes and GitHub starters use these published packages.

```sh
cargo install --locked autoschematic-connector-k8s --version 0.14.0
cargo install --locked autoschematic-connector-github --version 0.14.0
```

Existing projects can use other compatible connectors and installation specs, including `Binary` and `CargoLocal`. Edit `autoschematic.ron` to add a connector or prefix. **Autoschematic → New file from template** asks the selected connector for its own configuration and resource templates. Choose a template, edit its prefix-relative path, and review its contents before creating the file. This works before connector initialization for connectors that supply offline templates.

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

Take an engineer investigating a deployment whose running image differs from the one in Git. Five questions guided this pass.

| Question | Consequence for Batik |
| --- | --- |
| Why inspect the resource? | Establish what the connector observes in the affected environment. Fetch the selected resource on demand. |
| Why identify the source of that observation? | The same path can exist in staging and production. Keep the prefix, connector, and fetch time with the snapshot. |
| Why put the snapshot beside the working tree? | The engineer needs to locate the changed field and decide which value belongs in Git. Align the lines and highlight the changed text. |
| Why keep editing in that comparison workflow? | The engineer can correct the definition with familiar commands and recheck it against a fresh observation before moving on. |
| Why finish in the working tree? | The next person reviewing or deploying the change needs a reproducible definition and its resource identity. Preserve connector mappings and leave a Git change ready for review. |

The connector owns resource addressing and serialization. Batik owns the inspection session and local edit. Git carries the engineer's decision into review, and Autoschematic's plan and apply workflow owns deployment.

## Implementation

Rust uses the configuration types and connector runtime from `autoschematic-core` 0.14.2. Remote requests run in cancellable worker processes rooted in the selected repository. QtBridge embeds the QML interface. The editor and shell share a PTY engine backed by `alacritty_terminal` and a native `TerminalSurface` that draws changed rows through the Qt Quick scene graph. Neovim's MessagePack-RPC connection carries editor state and guarded saves over a private local socket.

`TerminalSurface` uses its window's scene graph and owns its nodes with the item. Additional renderers can attach as sibling Qt Quick items, with device and texture integration scoped to the renderer that needs it.
