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
        case "files":
            line([2,11,2,2,9,2]); line([5,5,11,5,14,8,14,14,5,14,5,5]); break
        case "cloud":
            c.beginPath(); c.moveTo(4,12); c.bezierCurveTo(-1,11,1,6,4.5,6.7)
            c.bezierCurveTo(5,1,12,2,12,7); c.bezierCurveTo(16,7,16,12,12,12); c.closePath(); c.stroke(); break
        case "pulse":
            line([1,8,4,8,6.5,2.5,9.5,13.5,12,8,15,8]); break
        case "builder":
            line([2,4,7,4]); line([10,4,14,4]); c.strokeRect(7,2,3,4)
            line([2,11,4,11]); line([7,11,14,11]); c.strokeRect(4,9,3,4); break
        case "gear":
            c.beginPath()
            for (let i=0; i<32; ++i) {
                const angle=(i+0.5)*Math.PI/16, r=i%4 < 2 ? 6.5 : 5
                const x=8+r*Math.cos(angle), y=8+r*Math.sin(angle)
                if (i===0) c.moveTo(x,y); else c.lineTo(x,y)
            }
            c.closePath(); c.stroke(); c.beginPath(); c.arc(8,8,2,0,Math.PI*2); c.stroke(); break
        case "prefix":
            line([1.5,13,1.5,4,6,4,8,6,14.5,6,14.5,13,1.5,13]); line([5,9.5,11,9.5]); break
        case "resource":
            line([8,1.5,14,5,14,11,8,14.5,2,11,2,5,8,1.5]); line([2,5,8,8.5,14,5]); line([8,8.5,8,14]); break
        case "diff":
            line([3,2,3,14]); line([8,5,14,5]); line([11,2,11,8]); line([8,12,14,12]); break
        case "pin":
            line([6,2,13,5,11,6,10,9,10.5,11,4,8,6,7,7,4,6,2]); line([7,9,4,14]); break
        case "lock":
        case "unlock":
            c.strokeRect(3.5,7,9,7)
            c.beginPath(); c.moveTo(5.5,7); c.lineTo(5.5,4.5)
            c.arc(8,4.5,2.5,Math.PI,2*Math.PI)
            if (shape === "lock") c.lineTo(10.5,7)
            c.stroke()
            line([8,10,8,11.5])
            break
        case "agent":
            line([2,3,14,3,14,11,8,11,4,14,4,11,2,11,2,3]); line([5,7,7,7]); line([9,7,11,7]); break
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
        case "back":
            line([9.5, 3.5, 5, 8, 9.5, 12.5])
            break
        case "close":
            line([4, 4, 12, 12])
            line([12, 4, 4, 12])
            break
        case "map":
            line([4, 8, 8, 8, 8, 4, 12, 4])
            line([8, 8, 8, 12, 12, 12])
            for (const p of [[1.5, 6.5], [11.5, 2.5], [11.5, 10.5]])
                c.strokeRect(p[0], p[1], 3, 3)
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
