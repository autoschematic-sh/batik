pragma Singleton
import QtQuick

QtObject {
    readonly property color paper: "#191c1e"
    readonly property color sidebar: "#202426"
    readonly property color bar: "#24282a"
    readonly property color hover: "#2b3032"
    readonly property color line: "#363b3d"
    readonly property color ink: "#e2e5df"
    readonly property color secondary: "#b0b8b5"
    readonly property color muted: "#919c98"
    readonly property color low: "#697571"
    readonly property color accent: "#b9d2b4"
    readonly property color selected: "#34413a"
    readonly property color warning: "#edb694"
    readonly property string sans: Qt.fontFamilies().indexOf("Inter") >= 0 ? "Inter" : Qt.application.font.family
    readonly property string mono: {
        const families = Qt.fontFamilies()
        for (const family of ["IBM Plex Mono", "Adwaita Mono", "Menlo", "Consolas", "DejaVu Sans Mono"])
            if (families.indexOf(family) >= 0)
                return family
        return "monospace"
    }
}
