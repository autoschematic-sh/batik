 - [x] need theming (all the hot ones like solarized dark etc)
 - [x] sidebar drag mouse-icon hitbox is way too small and doesn't match the real hitbox anyway, which also needs to be a lil bigger
 - [x] file tree flickers on click

Implemented 2026-11-30. Theme selection is saved and applies to the workbench, terminal palette, source preview and Neovim highlights. Split handles use a 10 px drag and cursor area. The file tree updates its existing rows instead of clearing the model on click.
