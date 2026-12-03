We need to have syntax highlighting and maybe even language server support for our neovim read-only panes.
We should use the language server for autoschematic that we've developed. 
Problem: can it support hover?

Implemented 2026-11-30: Neovim enables syntax highlighting, including a RON fallback, and starts autoschematic-lsp for RON/JSON/YAML files with the project root as its working directory. The server already supports textDocument/hover. K and a stationary mouse/cursor show documentation in Neovim floating windows. The read-only and no-write restrictions remain enabled. A fixture LSP test verifies document sync and rendered hover. See open-questions.md for shared server and mouse behavior decisions.
