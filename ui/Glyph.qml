import QtQuick

Canvas {
    id: icon
    property string shape
    property color ink: Theme.muted
    implicitWidth: 16
    implicitHeight: 16
    onShapeChanged: requestPaint()
    onInkChanged: requestPaint()
    onPaint: {
        const c = getContext("2d")
        c.reset()
        c.scale(width / 16, height / 16)
        c.lineWidth = 1.25
        c.lineCap = "round"
        c.lineJoin = "round"
        c.strokeStyle = ink
        c.fillStyle = ink
        function line(points) {
            c.beginPath()
            c.moveTo(points[0], points[1])
            for (let i = 2; i < points.length; i += 2)
                c.lineTo(points[i], points[i + 1])
            c.stroke()
        }
        switch (shape) {
        case "folder":
            line([1.7, 12.8, 1.7, 3.6, 6.1, 3.6, 7.8, 5.5, 14.3, 5.5, 14.3, 12.8, 1.7, 12.8])
            break
        case "file":
            line([3.8, 1.5, 9, 1.5, 12.5, 5.1, 12.5, 14.4, 3.8, 14.4, 3.8, 1.5])
            line([8.9, 1.8, 8.9, 5.4, 12.2, 5.4])
            break
        case "down":
            line([4, 6, 8, 10, 12, 6])
            break
        case "right":
            line([6.5, 4, 10.5, 8, 6.5, 12])
            break
        case "plus":
            line([8, 3, 8, 13])
            line([3, 8, 13, 8])
            break
        case "refresh":
            c.beginPath()
            c.arc(8, 8, 5.1, 0.18, 5.72)
            c.stroke()
            line([12.6, 2.4, 12.6, 5.8, 9.3, 5.8])
            break
        case "branch":
            line([4.5, 4, 4.5, 12])
            line([4.5, 10, 10.8, 7.2, 10.8, 4])
            for (const p of [[4.5, 3], [10.8, 3], [4.5, 13]]) {
                c.beginPath()
                c.arc(p[0], p[1], 1.35, 0, Math.PI * 2)
                c.fill()
            }
            break
        case "search":
            c.beginPath()
            c.arc(6.8, 6.8, 4.3, 0, Math.PI * 2)
            c.stroke()
            line([10, 10, 14, 14])
            break
        }
    }
}
