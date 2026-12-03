pragma Singleton
import QtQuick

QtObject {
    property string name: "Batik Dark"
    readonly property var names: Object.keys(palettes)
    readonly property var current: palettes[name] || palettes["Batik Dark"]
    readonly property var palettes: ({
        "Batik Dark": {paper: "#191c1e", sidebar: "#202426", bar: "#24282a", hover: "#2b3032", line: "#363b3d", ink: "#e2e5df", secondary: "#b0b8b5", muted: "#919c98", low: "#697571", accent: "#b9d2b4", link: "#a3cbd6", selected: "#34413a", warning: "#edb694", ansi: ["#191c1e", "#dd807c", "#9fc392", "#e2bb82", "#8daee2", "#c5a0d6", "#89c5c2", "#d1d8d4", "#687472", "#f49992", "#b9d2b4", "#f0d0a2", "#aac7f2", "#ddb5ef", "#a3ded8", "#f1f3ee"]},
        "Solarized Dark": {paper: "#002b36", sidebar: "#073642", bar: "#073642", hover: "#164450", line: "#586e75", ink: "#839496", secondary: "#93a1a1", muted: "#839496", low: "#657b83", accent: "#b58900", link: "#268bd2", selected: "#164450", warning: "#cb4b16", ansi: ["#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5", "#586e75", "#cb4b16", "#93a1a1", "#839496", "#268bd2", "#6c71c4", "#2aa198", "#fdf6e3"]},
        "Solarized Light": {paper: "#fdf6e3", sidebar: "#eee8d5", bar: "#eee8d5", hover: "#e4ddc7", line: "#c3bdab", ink: "#586e75", secondary: "#657b83", muted: "#657b83", low: "#839496", accent: "#859900", link: "#268bd2", selected: "#dedac3", warning: "#cb4b16", ansi: ["#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5", "#586e75", "#cb4b16", "#657b83", "#839496", "#268bd2", "#6c71c4", "#2aa198", "#fdf6e3"]},
        "Dracula": {paper: "#282a36", sidebar: "#21222c", bar: "#21222c", hover: "#343746", line: "#44475a", ink: "#f8f8f2", secondary: "#d1cfe4", muted: "#a8a4bf", low: "#9093b4", accent: "#bd93f9", link: "#8be9fd", selected: "#44475a", warning: "#ffb86c", ansi: ["#21222c", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#f8f8f2", "#6272a4", "#ff6e6e", "#69ff94", "#ffffa5", "#d6acff", "#ff92df", "#a4ffff", "#ffffff"]},
        "Nord": {paper: "#2e3440", sidebar: "#272c36", bar: "#3b4252", hover: "#434c5e", line: "#4c566a", ink: "#eceff4", secondary: "#d8dee9", muted: "#aab7c9", low: "#8798b0", accent: "#a3be8c", link: "#88c0d0", selected: "#434c5e", warning: "#ebcb8b", ansi: ["#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0", "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4"]},
        "Gruvbox Dark": {paper: "#282828", sidebar: "#1d2021", bar: "#32302f", hover: "#3c3836", line: "#504945", ink: "#ebdbb2", secondary: "#d5c4a1", muted: "#bdae93", low: "#a89984", accent: "#b8bb26", link: "#83a598", selected: "#504945", warning: "#fe8019", ansi: ["#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984", "#928374", "#fb4934", "#b8bb26", "#fabd2f", "#83a598", "#d3869b", "#8ec07c", "#ebdbb2"]},
        "Catppuccin Mocha": {paper: "#1e1e2e", sidebar: "#181825", bar: "#181825", hover: "#313244", line: "#45475a", ink: "#cdd6f4", secondary: "#bac2de", muted: "#a6adc8", low: "#7f849c", accent: "#cba6f7", link: "#89dceb", selected: "#313244", warning: "#fab387", ansi: ["#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de", "#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8"]},
        "One Dark": {paper: "#282c34", sidebar: "#21252b", bar: "#21252b", hover: "#323842", line: "#3e4451", ink: "#abb2bf", secondary: "#bdc4ce", muted: "#9da5b4", low: "#7f8796", accent: "#98c379", link: "#61afef", selected: "#3e4451", warning: "#e5c07b", ansi: ["#282c34", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#abb2bf", "#5c6370", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#ffffff"]},
        "GitHub Light": {paper: "#ffffff", sidebar: "#f6f8fa", bar: "#f6f8fa", hover: "#eaeef2", line: "#d0d7de", ink: "#24292f", secondary: "#57606a", muted: "#57606a", low: "#6e7781", accent: "#1a7f37", link: "#0969da", selected: "#ddf4ff", warning: "#9a6700", ansi: ["#24292f", "#cf222e", "#1a7f37", "#9a6700", "#0969da", "#8250df", "#1b7c83", "#6e7781", "#57606a", "#a40e26", "#116329", "#7d4e00", "#0550ae", "#6639ba", "#1b7c83", "#24292f"]},
    })
    readonly property color paper: current.paper
    readonly property color sidebar: current.sidebar
    readonly property color bar: current.bar
    readonly property color hover: current.hover
    readonly property color line: current.line
    readonly property color ink: current.ink
    readonly property color secondary: current.secondary
    readonly property color muted: current.muted
    readonly property color low: current.low
    readonly property color accent: current.accent
    readonly property color link: current.link
    readonly property color selected: current.selected
    readonly property color warning: current.warning
    readonly property color added: current.ansi[2]
    readonly property color removed: current.ansi[1]
    readonly property color addition: Qt.tint(paper, Qt.rgba(added.r, added.g, added.b, 0.15))
    readonly property color deletion: Qt.tint(paper, Qt.rgba(removed.r, removed.g, removed.b, 0.15))
    readonly property color addedWord: Qt.tint(paper, Qt.rgba(added.r, added.g, added.b, 0.32))
    readonly property color removedWord: Qt.tint(paper, Qt.rgba(removed.r, removed.g, removed.b, 0.32))
    readonly property var terminalPalette: ({background: current.paper, foreground: current.ink, cursor: current.accent, selected: current.selected, ansi: current.ansi})
    readonly property var editorPalette: ({background: current.paper, foreground: current.ink, muted: current.muted, accent: current.accent, link: current.link, warning: current.warning, selected: current.selected, light: current.paper === "#fdf6e3" || current.paper === "#ffffff"})
    readonly property string sans: Qt.fontFamilies().indexOf("Inter") >= 0 ? "Inter" : Qt.application.font.family
    readonly property string mono: {
        const families = Qt.fontFamilies()
        for (const family of ["IBM Plex Mono", "Adwaita Mono", "Menlo", "Consolas", "DejaVu Sans Mono"])
            if (families.indexOf(family) >= 0) return family
        return "monospace"
    }
}
