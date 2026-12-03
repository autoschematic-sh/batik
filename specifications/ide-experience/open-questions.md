Manage Connectors now lives in a main-pane tab. Prefix builder remains a sidebar showing prefixes and their connector layout. Adding/removing connectors and installation controls are in the main pane.

 - Does "uninstall" mean removing a connector from autoschematic.ron, or also deleting its installed package? Current Remove only changes this project's configuration. Cargo/Pip executables can be shared by other projects. Binary deletion needs a Batik-owned install directory and an ownership model first.
 Only from autoschematic.ron for now.
 - Should autoschematic.ron become editable in Batik? Invalid configuration now opens normally with the config in the read-only viewer and parse errors in Output. Editing externally is detected and reloads the configuration.
 Let's open it in the nvim viewer, but make it editable. We should have a lock/unlock icon in the bottom info bar to indicate editable status.
 If live editable status is janky with respect to custom editors, simply don't show the icon.
 - Should all viewers share one LSP process per project? Each Neovim session currently starts its own Autoschematic LSP, so tabs preserve independent state but can duplicate language-server and connector processes.
 Duplicated process certainly aren't ideal. We'd like it if we could share a single one between all viewers without a hacky solution.
 - Should mouse hover move Neovim's cursor? K and a stationary cursor show documentation; mouse movement currently positions the cursor and shows the same hover after a short pause. Supporting pointer-only hover without moving the editing cursor would need a separate request path.
 The experience is great right now WRT hover, but I must admit I do find the neovim cursor following my mouse a little annoying. Behaviourly it's great, but visually needs fix.
 - Should diagnostics also be copied into Batik's Output pane? Config parse errors already go there; the LSP currently displays underlines and hover documentation inside Neovim.
 Separate pane next to output called 'Errors', also where config parse errors should go. Also, if not already, we need colourized output for Output; shouldn't it also technically be a terminal like neovim's? Same for Errors and Terminal if not so already.
