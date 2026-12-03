The autoschematic.ron config builder thing shouldn't be a sidebar thing. I guess it should still be a sidebar tab with the layout of the prefixes etc, but the actual install/uninstall should be a main-pane view, "Manage Connectors".

On startup, we shouldn't have that error 'confirm' window if the autoschematic.ron is invalid. Instead, we should open the project as normal, but open it in the editor and use the output feed to show parse errors.

Implemented 2026-11-30: Manage Connectors is a main-pane tab, reachable from Prefix builder and View. The sidebar retains prefix layout and prefix creation/removal. Connector configuration and installation controls live in the main pane. Invalid autoschematic.ron opens with the project, appears in the viewer, and sends parse errors to Output without a confirmation dialog. See open-questions.md for uninstall ownership and config editing decisions.
