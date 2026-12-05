#include "terminal_ffi.h"

#include <QClipboard>
#include <QFontDatabase>
#include <QFontMetricsF>
#include <QGuiApplication>
#include <QHoverEvent>
#include <QInputMethodEvent>
#include <QKeyEvent>
#include <QQuickItem>
#include <QScreen>
#include <QQuickWindow>
#include <QSGRectangleNode>
#include <QSGTextNode>
#include <QTimer>
#include <QtQml/qqml.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <vector>

namespace {
// alacritty_terminal 0.25 TermMode and Cell flags. The PTY advertises xterm-256color.
enum Mode : uint32_t {
    AppCursor = 1 << 1, AppKeypad = 1 << 2, MouseClick = 1 << 3,
    BracketedPaste = 1 << 4, SgrMouse = 1 << 5, MouseMotion = 1 << 6,
    FocusReport = 1 << 11, AltScreen = 1 << 12, MouseDrag = 1 << 13,
    Utf8Mouse = 1 << 14, AlternateScroll = 1 << 15,
    MouseTracking = MouseClick | MouseDrag | MouseMotion,
};
enum Style : uint16_t {
    Bold = 1 << 1, Italic = 1 << 2, Underline = 1 << 3, Wide = 1 << 5,
    Strike = 1 << 9, DoubleUnderline = 1 << 11, Undercurl = 1 << 12,
    Dotted = 1 << 13, Dashed = 1 << 14,
};

QSGRectangleNode *rectangle(QQuickWindow *window, QSGNode *parent)
{
    auto *node = window->createRectangleNode();
    parent->appendChildNode(node);
    return node;
}

void addRect(QQuickWindow *window, QSGNode *parent, const QRectF &rect, uint32_t color)
{
    auto *node = rectangle(window, parent);
    node->setRect(rect);
    node->setColor(QColor::fromRgba(color));
}

bool sameCell(const TerminalCell &a, const uint32_t *aMarks,
              const TerminalCell &b, const uint32_t *bMarks)
{
    return a.code == b.code && a.foreground == b.foreground && a.background == b.background
        && a.underline == b.underline && a.style == b.style && a.marks_len == b.marks_len
        && (!a.marks_len || std::equal(aMarks + a.marks_start,
                                      aMarks + a.marks_start + a.marks_len,
                                      bMarks + b.marks_start));
}

struct Scene : QSGNode {
    Scene(QQuickWindow *window)
        : background(rectangle(window, this)), rows(new QSGNode), cursor(new QSGNode)
    {
        appendChildNode(rows);
        appendChildNode(cursor);
    }

    ~Scene() override { batik_terminal_free_frame(&frame); }

    QSGRectangleNode *background;
    QSGNode *rows;
    QSGNode *cursor;
    TerminalFrame frame{};
    std::vector<QSGTransformNode *> lines;
    QFont font;
    uint32_t session = 0;
    int cursorX = -1;
    int cursorY = -1;
    uint32_t cursorShape = 0;
    uint32_t cursorColor = 0;
};

void clear(QSGNode *node)
{
    while (auto *child = node->firstChild()) {
        node->removeChildNode(child);
        delete child;
    }
}

void addText(QSGTextNode *node, const QString &text, QFont font, uint16_t style,
             uint32_t foreground, qreal x, qreal baseline)
{
    font.setBold(style & Bold);
    font.setItalic(style & Italic);
    QTextLayout layout(text, font);
    layout.beginLayout();
    QTextLine line = layout.createLine();
    if (!line.isValid()) {
        layout.endLayout();
        return;
    }
    line.setLineWidth(100000);
    layout.endLayout();
    node->setColor(QColor::fromRgba(foreground));
    node->addTextLayout(QPointF(x, baseline - line.ascent()), &layout);
}

void appendCode(QString &text, uint32_t code)
{
    const char32_t scalar = code;
    text.append(QString::fromUcs4(&scalar, 1));
}

QString cellText(const TerminalCell &cell, const uint32_t *marks)
{
    QString text;
    appendCode(text, cell.code);
    for (uint32_t i = 0; i < cell.marks_len; ++i)
        appendCode(text, marks[cell.marks_start + i]);
    return text;
}

void drawRow(QQuickWindow *window, QSGNode *row, const TerminalCell *cells,
             const TerminalFrame &frame, const QFont &font,
             qreal cw, qreal ch, qreal baseline)
{
    uint32_t from = 0;
    while (from < frame.columns) {
        const auto background = cells[from].background;
        uint32_t to = from + 1;
        while (to < frame.columns && cells[to].background == background)
            ++to;
        if (background != frame.background)
            addRect(window, row, {from * cw, 0, (to - from) * cw, ch}, background);
        from = to;
    }

    auto *glyphs = window->createTextNode();
    glyphs->setRenderType(QSGTextNode::NativeRendering);
    row->appendChildNode(glyphs);
    for (uint32_t x = 0; x < frame.columns;) {
        const auto &cell = cells[x];
        uint32_t end = x + 1;
        if (cell.code > 32 && cell.code < 127 && !cell.marks_len) {
            QString text(QChar(static_cast<ushort>(cell.code)));
            while (end < frame.columns) {
                const auto &next = cells[end];
                if (next.code < 32 || next.code >= 127 || next.marks_len
                    || next.foreground != cell.foreground
                    || (next.style & (Bold | Italic)) != (cell.style & (Bold | Italic)))
                    break;
                text.append(QChar(static_cast<ushort>(next.code)));
                ++end;
            }
            addText(glyphs, text, font, cell.style, cell.foreground, x * cw, baseline);
        } else if (cell.code && (cell.code != 32 || cell.marks_len)) {
            addText(glyphs, cellText(cell, frame.marks), font, cell.style,
                    cell.foreground, x * cw, baseline);
        }
        x = end;
    }

    for (uint32_t x = 0; x < frame.columns; ++x) {
        const auto &cell = cells[x];
        if (cell.style & Strike)
            addRect(window, row, {x * cw, std::floor(baseline * 0.65), cw, 1}, cell.foreground);
        const auto under = cell.style & (Underline | DoubleUnderline | Undercurl | Dotted | Dashed);
        if (under & (Underline | DoubleUnderline)) {
            addRect(window, row, {x * cw, ch - 2, cw, 1}, cell.underline);
            if (under & DoubleUnderline)
                addRect(window, row, {x * cw, ch - 4, cw, 1}, cell.underline);
        } else if (under) {
            const bool dashed = under & Dashed;
            const int advance = dashed ? 5 : 2;
            const auto left = x * cw;
            const auto right = left + cw;
            for (int pos = static_cast<int>(left / advance) * advance; pos < right; pos += advance) {
                const auto x1 = std::max<qreal>(left, pos);
                const auto x2 = std::min<qreal>(right, pos + (dashed ? 3 : 1));
                const auto y = ch - 2 - ((under & Undercurl) && (pos / advance % 2) ? 1 : 0);
                if (x1 < x2)
                    addRect(window, row, {x1, y, x2 - x1, 1}, cell.underline);
            }
        }
    }
}

int modifiers(Qt::KeyboardModifiers mods)
{
    return 1 + (mods.testFlag(Qt::ShiftModifier) ? 1 : 0)
        + (mods.testFlag(Qt::AltModifier) ? 2 : 0)
        + (mods.testFlag(Qt::ControlModifier) ? 4 : 0)
        + (mods.testFlag(Qt::MetaModifier) ? 8 : 0);
}

QByteArray keyBytes(QKeyEvent *event, uint32_t mode)
{
    const auto mods = event->modifiers();
    int mod = modifiers(mods);
    int key = event->key();
    if (key >= Qt::Key_F13 && key <= Qt::Key_F35) {
        const auto index = key - Qt::Key_F1;
        mod = 1 + ((mod - 1) | (index < 24 ? 1 : 4));
        key = Qt::Key_F1 + index % 12;
    }
    const auto parameter = QByteArray::number(mod);
    if ((mode & AppKeypad) && mods.testFlag(Qt::KeypadModifier) && mod == 1) {
        if (key >= Qt::Key_0 && key <= Qt::Key_9)
            return QByteArray("\x1bO") + char('p' + key - Qt::Key_0);
        switch (key) {
        case Qt::Key_Enter: return "\x1bOM";
        case Qt::Key_Plus: return "\x1bOk";
        case Qt::Key_Minus: return "\x1bOm";
        case Qt::Key_Asterisk: return "\x1bOj";
        case Qt::Key_Slash: return "\x1bOo";
        case Qt::Key_Period: return "\x1bOn";
        default: break;
        }
    }

    char final = 0;
    int tilde = 0;
    switch (key) {
    case Qt::Key_Up: final = 'A'; break;
    case Qt::Key_Down: final = 'B'; break;
    case Qt::Key_Right: final = 'C'; break;
    case Qt::Key_Left: final = 'D'; break;
    case Qt::Key_Home: final = 'H'; break;
    case Qt::Key_End: final = 'F'; break;
    case Qt::Key_F1: case Qt::Key_F2: case Qt::Key_F3: case Qt::Key_F4:
        final = char('P' + key - Qt::Key_F1); break;
    case Qt::Key_Insert: tilde = 2; break;
    case Qt::Key_Delete: tilde = 3; break;
    case Qt::Key_PageUp: tilde = 5; break;
    case Qt::Key_PageDown: tilde = 6; break;
    default: break;
    }
    if (final) {
        if (mod != 1)
            return QByteArray("\x1b[1;") + parameter + final;
        const bool fn = key >= Qt::Key_F1 && key <= Qt::Key_F4;
        return QByteArray((fn || (mode & AppCursor)) ? "\x1bO" : "\x1b[") + final;
    }
    if (key >= Qt::Key_F5 && key <= Qt::Key_F12) {
        static const int codes[] = {15, 17, 18, 19, 20, 21, 23, 24};
        tilde = codes[key - Qt::Key_F5];
    }
    if (tilde) {
        const auto prefix = QByteArray("\x1b[") + QByteArray::number(tilde);
        return mod == 1 ? prefix + '~' : prefix + ';' + parameter + '~';
    }
    if (key == Qt::Key_Backtab || (key == Qt::Key_Tab && mod == 2))
        return "\x1b[Z";
    const bool ctrl = mods.testFlag(Qt::ControlModifier);
    QByteArray bytes;
    switch (key) {
    case Qt::Key_Escape: bytes = "\x1b"; break;
    case Qt::Key_Return: case Qt::Key_Enter: bytes = "\r"; break;
    case Qt::Key_Tab: bytes = "\t"; break;
    case Qt::Key_Backspace: bytes = ctrl ? "\x08" : "\x7f"; break;
    default:
        // AltGr commits text even on systems that expose it as Ctrl+Alt.
        if (!ctrl || mods.testFlag(Qt::GroupSwitchModifier)
            || (mods.testFlag(Qt::AltModifier) && !event->text().isEmpty()
                && event->text().front().unicode() > 127)) {
            bytes = event->text().toUtf8();
        } else if (key >= Qt::Key_A && key <= Qt::Key_Z) {
            bytes = QByteArray(1, char(key - Qt::Key_A + 1));
        } else if (key == Qt::Key_Space || key == Qt::Key_At || key == Qt::Key_2) {
            bytes = QByteArray(1, '\0');
        } else if (key >= Qt::Key_BracketLeft && key <= Qt::Key_Underscore) {
            bytes = QByteArray(1, char(key - 64));
        } else if (key == Qt::Key_Slash || key == Qt::Key_Minus) {
            bytes = QByteArray(1, 31);
        } else if (!event->text().isEmpty() && event->text().front().unicode() < 32) {
            bytes = event->text().toUtf8();
        }
    }
    if (!bytes.isEmpty() && mods.testFlag(Qt::AltModifier)
        && !mods.testFlag(Qt::GroupSwitchModifier) && !(ctrl && uint8_t(bytes[0]) >= 128))
        bytes.prepend('\x1b');
    return bytes;
}

int buttonCode(Qt::MouseButtons buttons)
{
    if (buttons & Qt::LeftButton) return 0;
    if (buttons & Qt::MiddleButton) return 1;
    if (buttons & Qt::RightButton) return 2;
    return 3;
}

} // namespace

class TerminalSurface : public QQuickItem {
    Q_OBJECT
    Q_PROPERTY(uint sessionId READ sessionId WRITE setSessionId NOTIFY sessionIdChanged)
    Q_PROPERTY(QString fontFamily READ fontFamily WRITE setFontFamily NOTIFY fontFamilyChanged)
    Q_PROPERTY(bool hostSave MEMBER m_hostSave)
    Q_PROPERTY(bool readOnly MEMBER m_readOnly)
    Q_PROPERTY(bool running READ running NOTIFY processChanged)
    Q_PROPERTY(int exitStatus READ exitStatus NOTIFY processChanged)

public:
    explicit TerminalSurface(QQuickItem *parent = nullptr)
        : QQuickItem(parent), m_font(QFontDatabase::systemFont(QFontDatabase::FixedFont))
    {
        setFlag(ItemHasContents);
        setFlag(ItemAcceptsInputMethod);
        setAcceptedMouseButtons(Qt::LeftButton | Qt::MiddleButton | Qt::RightButton);
        setAcceptHoverEvents(true);
        setActiveFocusOnTab(true);
        setClip(true);
        setCursor(Qt::IBeamCursor);
        updateFont();
        m_blink.setInterval(500);
        connect(&m_blink, &QTimer::timeout, this, [this] {
            m_cursorVisible = !m_cursorVisible;
            update();
        });
        m_retry.setSingleShot(true);
        m_retry.setInterval(8);
        connect(&m_retry, &QTimer::timeout, this, [this] {
            scheduleResize();
            update();
        });
        connect(this, &QQuickItem::visibleChanged, this, [this] {
            scheduleResize();
            syncBlink();
        });
        connect(this, &QQuickItem::windowChanged, this, [this](QQuickWindow *window) {
            disconnect(m_screenChanged);
            if (window)
                m_screenChanged = connect(window, &QWindow::screenChanged, this, &TerminalSurface::scheduleResize);
            scheduleResize();
        });
        connect(this, &QQuickItem::activeFocusChanged, this, [this] {
            if (!hasActiveFocus())
                m_preedit.clear();
            if (m_view && (batik_terminal_modes(m_view) & FocusReport))
                send(hasActiveFocus() ? "\x1b[I" : "\x1b[O", false);
            syncBlink();
            update();
        });
    }

    ~TerminalSurface() override
    {
        if (m_view)
            batik_terminal_detach(m_view);
    }

    uint sessionId() const { return m_session; }
    void setSessionId(uint id)
    {
        if (id == m_session)
            return;
        if (m_view)
            batik_terminal_detach(m_view);
        m_session = id;
        m_view = id ? batik_terminal_attach(id, this, &TerminalSurface::wakeup) : nullptr;
        m_selecting = false;
        m_mouseButton = 3;
        m_lastPoint = {-1, -1};
        m_wheel = 0;
        m_horizontalWheel = 0;
        m_preedit.clear();
        m_appBlink = false;
        scheduleResize();
        processState();
        syncBlink();
        update();
        emit sessionIdChanged();
    }

    bool running() const { return m_running; }
    int exitStatus() const { return m_exitStatus; }

    QString fontFamily() const { return m_font.family(); }
    void setFontFamily(const QString &family)
    {
        if (family == m_font.family() || family.isEmpty())
            return;
        m_font.setFamily(family);
        updateFont();
        emit fontFamilyChanged();
    }

signals:
    void sessionIdChanged();
    void fontFamilyChanged();
    void saveRequested();
    void inputSent();
    void processChanged();

protected:
    void geometryChange(const QRectF &now, const QRectF &old) override
    {
        QQuickItem::geometryChange(now, old);
        if (now.size() != old.size()) {
            scheduleResize();
            update();
        }
    }

    void updatePolish() override
    {
        if (!m_view || !isVisible() || width() < 1 || height() < 1)
            return;
        const auto dpr = window() ? window()->effectiveDevicePixelRatio() : 1.0;
        if (!batik_terminal_resize(m_view, columns(), lines(),
                                   std::round(m_cellWidth * dpr), std::round(m_cellHeight * dpr)))
            retry();
        update();
    }

    bool event(QEvent *event) override
    {
        if (event->type() == QEvent::ShortcutOverride && m_view) {
            event->accept();
            return true;
        }
        return QQuickItem::event(event);
    }

    void keyPressEvent(QKeyEvent *event) override
    {
        if (!m_view) {
            event->ignore();
            return;
        }
        const auto mods = event->modifiers();
        if (m_readOnly && (event->matches(QKeySequence::Copy) ||
                           (mods == (Qt::ControlModifier | Qt::ShiftModifier) && event->key() == Qt::Key_C))) {
            copy(QClipboard::Clipboard);
        } else if (m_readOnly && (event->key() == Qt::Key_PageUp || event->key() == Qt::Key_PageDown)) {
            batik_terminal_scroll(m_view, (event->key() == Qt::Key_PageUp ? 1 : -1) * lines());
            update();
        } else if (m_readOnly) {
            event->ignore();
            return;
        } else if (mods == (Qt::ControlModifier | Qt::ShiftModifier)) {
            if (event->key() == Qt::Key_C)
                copy(QClipboard::Clipboard);
            else if (event->key() == Qt::Key_V)
                paste(QClipboard::Clipboard);
            else
                send(keyBytes(event, batik_terminal_modes(m_view)), true);
        } else if (m_hostSave && event->matches(QKeySequence::Save)) {
            emit saveRequested();
        } else if (mods == Qt::ShiftModifier &&
                   (event->key() == Qt::Key_PageUp || event->key() == Qt::Key_PageDown)) {
            batik_terminal_scroll(m_view, (event->key() == Qt::Key_PageUp ? 1 : -1) * lines());
        } else {
            send(keyBytes(event, batik_terminal_modes(m_view)), true);
        }
        event->accept();
    }

    void inputMethodEvent(QInputMethodEvent *event) override
    {
        if (!m_view || m_readOnly) {
            event->ignore();
            return;
        }
        m_preedit = event->preeditString();
        send(event->commitString().toUtf8(), true);
        update();
        event->accept();
    }

    QVariant inputMethodQuery(Qt::InputMethodQuery query) const override
    {
        if (query == Qt::ImEnabled)
            return m_view != nullptr && !m_readOnly;
        if (query == Qt::ImCursorRectangle) {
            int32_t x = 0, y = lines() - 1;
            if (m_view)
                batik_terminal_cursor_position(m_view, &x, &y);
            return QRectF(x * m_cellWidth, y * m_cellHeight, m_cellWidth, m_cellHeight);
        }
        return QQuickItem::inputMethodQuery(query);
    }

    void mousePressEvent(QMouseEvent *event) override
    {
        if (!m_view) { event->ignore(); return; }
        forceActiveFocus(Qt::MouseFocusReason);
        setKeepMouseGrab(true);
        const auto mode = batik_terminal_modes(m_view);
        if (tracksMouse(mode, event->modifiers())) {
            m_mouseButton = buttonCode(event->button());
            mouseReport(mode, m_mouseButton, event->position(), event->modifiers(), false);
        } else if (event->button() == Qt::MiddleButton) {
            paste(QGuiApplication::clipboard()->supportsSelection()
                      ? QClipboard::Selection : QClipboard::Clipboard);
        } else if (event->button() == Qt::LeftButton) {
            m_selecting = true;
            select(1, event->position());
        }
        event->accept();
    }

    void mouseDoubleClickEvent(QMouseEvent *event) override
    {
        if (!m_view) { event->ignore(); return; }
        if (event->button() == Qt::LeftButton
            && !tracksMouse(batik_terminal_modes(m_view), event->modifiers())) {
            m_selecting = true;
            select(3, event->position());
            event->accept();
            return;
        }
        mousePressEvent(event);
    }

    void mouseMoveEvent(QMouseEvent *event) override
    {
        if (!m_view) { event->ignore(); return; }
        if (m_selecting) {
            const auto pos = event->position();
            if (pos.y() < 0 || pos.y() >= height())
                batik_terminal_scroll(m_view, pos.y() < 0 ? 1 : -1);
            select(2, pos);
        } else {
            mouseMove(event->position(), event->modifiers(), event->buttons());
        }
        event->accept();
    }

    void mouseReleaseEvent(QMouseEvent *event) override
    {
        if (!m_view) { event->ignore(); return; }
        if (!event->buttons())
            setKeepMouseGrab(false);
        if (m_selecting && event->button() == Qt::LeftButton) {
            m_selecting = false;
            if (QGuiApplication::clipboard()->supportsSelection())
                copy(QClipboard::Selection);
        }
        if (m_mouseButton == buttonCode(event->button())) {
            const auto mode = batik_terminal_modes(m_view);
            if (mode & MouseTracking)
                mouseReport(mode, m_mouseButton, event->position(), event->modifiers(), true);
            m_mouseButton = 3;
        }
        event->accept();
    }

    void mouseUngrabEvent() override
    {
        setKeepMouseGrab(false);
        m_selecting = false;
        m_mouseButton = 3;
        m_lastPoint = {-1, -1};
    }

    void hoverMoveEvent(QHoverEvent *event) override
    {
        if (m_view)
            mouseMove(event->position(), event->modifiers(), Qt::NoButton);
    }

    void wheelEvent(QWheelEvent *event) override
    {
        if (!m_view) { event->ignore(); return; }
        const auto mode = batik_terminal_modes(m_view);
        const auto tracking = tracksMouse(mode, event->modifiers());
        const auto angles = event->angleDelta();
        const auto pixels = event->pixelDelta();
        if (!tracking && angles.y() == 0 && pixels.y() == 0) {
            event->ignore();
            return;
        }
        m_wheel += pixels.isNull() ? angles.y() : pixels.y() * 40.0 / m_cellHeight;
        const auto clicks = static_cast<int>(m_wheel / 120);
        m_wheel -= clicks * 120;
        if (tracking) {
            for (int i = 0; i < std::abs(clicks); ++i)
                mouseReport(mode, clicks > 0 ? 64 : 65, event->position(), event->modifiers(), false);
            m_horizontalWheel += pixels.isNull() ? angles.x() : pixels.x() * 40.0 / m_cellWidth;
            const auto horizontal = static_cast<int>(m_horizontalWheel / 120);
            m_horizontalWheel -= horizontal * 120;
            for (int i = 0; i < std::abs(horizontal); ++i)
                mouseReport(mode, horizontal > 0 ? 66 : 67, event->position(), event->modifiers(), false);
        } else if ((mode & (AltScreen | AlternateScroll)) == (AltScreen | AlternateScroll)
                   && !event->modifiers().testFlag(Qt::ShiftModifier)) {
            const QByteArray arrow = mode & AppCursor ? "\x1bO" : "\x1b[";
            send((arrow + (clicks > 0 ? 'A' : 'B')).repeated(std::abs(clicks) * 3), false);
        } else if (clicks) {
            batik_terminal_scroll(m_view, clicks * 3);
        }
        event->accept();
    }

    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override
    {
        auto *scene = static_cast<Scene *>(old);
        if (!m_view) {
            delete scene;
            return nullptr;
        }
        TerminalFrame current{};
        if (!batik_terminal_frame(m_view, &current)) {
            // Keep the last screen if the reader is in the middle of a batch.
            // Qt is synchronizing the scene here, so waiting would stall the GUI.
            QMetaObject::invokeMethod(this, [this] { retry(); }, Qt::QueuedConnection);
            if (scene && scene->session != m_session) {
                delete scene;
                return nullptr;
            }
            return scene;
        }
        // A tab switch can replace the PTY while this item stays visible.
        // Give the new session its own scene and inherited item transform.
        if (scene && scene->session != m_session) {
            delete scene;
            scene = nullptr;
        }
        if (!scene)
            scene = new Scene(window());
        const auto &previous = scene->frame;
        if (scene->session != m_session || current.cursor_blinks != previous.cursor_blinks) {
            QMetaObject::invokeMethod(this, [this, id = m_session, blinking = current.cursor_blinks] {
                if (id == m_session) {
                    m_appBlink = blinking != 0;
                    syncBlink();
                }
            }, Qt::QueuedConnection);
        }
        const bool reset = scene->session != m_session || scene->font != m_font
            || previous.background != current.background;
        scene->background->setColor(QColor::fromRgba(current.background));
        scene->background->setRect(boundingRect());
        while (scene->lines.size() > current.rows) {
            auto *line = scene->lines.back();
            scene->lines.pop_back();
            scene->rows->removeChildNode(line);
            delete line;
        }
        while (scene->lines.size() < current.rows) {
            auto *line = new QSGTransformNode;
            QMatrix4x4 translation;
            translation.translate(0, scene->lines.size() * m_cellHeight);
            line->setMatrix(translation);
            scene->rows->appendChildNode(line);
            scene->lines.push_back(line);
        }
        for (uint32_t y = 0; y < current.rows; ++y) {
            const auto *cells = current.cells + y * current.columns;
            if (!reset && y < previous.rows) {
                const auto *before = previous.cells + y * previous.columns;
                const auto common = std::min(current.columns, previous.columns);
                const auto isBlank = [&](const TerminalCell &cell) {
                    return (cell.code == 0 || cell.code == 32) && cell.marks_len == 0
                        && cell.background == current.background && cell.style == 0;
                };
                if (std::equal(cells, cells + common, before, [&](const auto &a, const auto &b) {
                        return sameCell(a, current.marks, b, previous.marks);
                    })
                    && std::all_of(cells + common, cells + current.columns, isBlank)
                    && std::all_of(before + common, before + previous.columns, isBlank))
                    continue;
            }
            auto *line = scene->lines[y];
            if (reset) {
                QMatrix4x4 translation;
                translation.translate(0, y * m_cellHeight);
                line->setMatrix(translation);
            }
            clear(line);
            drawRow(window(), line, cells, current, m_font, m_cellWidth, m_cellHeight, m_baseline);
        }
        drawCursor(scene, current);
        scene->font = m_font;
        scene->session = m_session;
        batik_terminal_free_frame(&scene->frame);
        scene->frame = current;
        return scene;
    }

private:
    static void wakeup(void *context)
    {
        auto *self = static_cast<TerminalSurface *>(context);
        if (self->m_queued.exchange(true))
            return;
        QMetaObject::invokeMethod(self, [self] {
            self->m_queued.store(false);
            if (self->m_view)
                batik_terminal_clipboard(self->m_view, nullptr, [](void *, const char *data, size_t size) {
                    QGuiApplication::clipboard()->setText(QString::fromUtf8(data, size));
                });
            self->processState();
            self->update();
        }, Qt::QueuedConnection);
    }

    void processState()
    {
        int32_t status = 0;
        const bool running = m_view && !batik_terminal_exit_status(m_view, &status);
        if (running != m_running || status != m_exitStatus) {
            m_running = running;
            m_exitStatus = status;
            syncBlink();
            emit processChanged();
        }
    }

    void syncBlink()
    {
        const bool blink = m_appBlink && m_running && isVisible() && hasActiveFocus();
        if (blink && !m_blink.isActive()) {
            m_cursorVisible = true;
            m_blink.start();
        } else if (!blink) {
            m_cursorVisible = true;
            m_blink.stop();
        }
    }

    void updateFont()
    {
        m_font.setPixelSize(14);
        m_font.setStyleHint(QFont::Monospace);
        m_font.setFixedPitch(true);
        m_font.setKerning(false);
        m_font.setFeature(QFont::Tag("liga"), 0);
        m_font.setFeature(QFont::Tag("clig"), 0);
        const QFontMetricsF metrics(m_font);
        m_cellWidth = std::max<qreal>(1, metrics.horizontalAdvance(QChar('M')));
        m_cellHeight = std::max<qreal>(1, std::ceil(metrics.height()) + 2);
        m_baseline = std::floor((m_cellHeight - metrics.height()) / 2) + metrics.ascent();
        scheduleResize();
        update();
    }

    void scheduleResize() { if (m_view && isVisible()) polish(); }

    void retry()
    {
        if (m_view && isVisible() && !m_retry.isActive())
            m_retry.start();
    }

    int columns() const { return std::clamp(int(width() / m_cellWidth), 2, 1024); }
    int lines() const { return std::clamp(int(height() / m_cellHeight), 1, 512); }

    QPoint gridPoint(QPointF point) const
    {
        return {std::clamp(int(point.x() / m_cellWidth), 0, columns() - 1),
                std::clamp(int(point.y() / m_cellHeight), 0, lines() - 1)};
    }

    static bool tracksMouse(uint32_t mode, Qt::KeyboardModifiers mods)
    {
        return (mode & MouseTracking) && !mods.testFlag(Qt::ShiftModifier);
    }

    void select(uint32_t action, QPointF pos)
    {
        const auto point = gridPoint(pos);
        const bool right = pos.x() - point.x() * m_cellWidth >= m_cellWidth / 2;
        batik_terminal_select(m_view, action, point.x(), point.y(), right);
        update();
    }

    void copy(QClipboard::Mode clipboard)
    {
        batik_terminal_copy(m_view, &clipboard, [](void *context, const char *data, size_t size) {
            const auto mode = *static_cast<QClipboard::Mode *>(context);
            QGuiApplication::clipboard()->setText(QString::fromUtf8(data, size), mode);
        });
    }

    void paste(QClipboard::Mode clipboard)
    {
        if (m_readOnly)
            return;
        auto text = QGuiApplication::clipboard()->text(clipboard).toUtf8();
        if (text.isEmpty())
            return;
        text.replace("\r\n", "\n");
        if (batik_terminal_modes(m_view) & BracketedPaste) {
            text.replace("\x1b", "");
            text.replace("\x03", "");
            text = QByteArray("\x1b[200~") + text + "\x1b[201~";
        } else {
            text.replace('\n', '\r');
        }
        send(text, true);
    }

    void send(const QByteArray &bytes, bool scroll)
    {
        if (m_view && !bytes.isEmpty()) {
            batik_terminal_input(m_view, bytes.constData(), bytes.size(), scroll);
            if (scroll) {
                emit inputSent();
                if (!m_cursorVisible)
                    update();
                m_cursorVisible = true;
                if (m_blink.isActive())
                    m_blink.start();
            }
        }
    }

    void mouseMove(QPointF position, Qt::KeyboardModifiers mods, Qt::MouseButtons buttons)
    {
        const auto mode = batik_terminal_modes(m_view);
        if (!tracksMouse(mode, mods) || (!(mode & MouseMotion) && (!(mode & MouseDrag) || !buttons)))
            return;
        if (gridPoint(position) != m_lastPoint)
            mouseReport(mode, buttonCode(buttons) + 32, position, mods, false);
    }

    void mouseReport(uint32_t mode, int button, QPointF pos, Qt::KeyboardModifiers mods, bool release)
    {
        const auto point = gridPoint(pos);
        m_lastPoint = point;
        const int mod = (mods.testFlag(Qt::ShiftModifier) ? 4 : 0)
            | (mods.testFlag(Qt::AltModifier) ? 8 : 0)
            | (mods.testFlag(Qt::ControlModifier) ? 16 : 0);
        if (mode & SgrMouse) {
            send(QByteArray("\x1b[<") + QByteArray::number(button + mod) + ';'
                 + QByteArray::number(point.x() + 1) + ';'
                 + QByteArray::number(point.y() + 1) + (release ? 'm' : 'M'), false);
        } else if (mode & Utf8Mouse) {
            QString coordinates;
            appendCode(coordinates, (release ? 3 : button) + mod + 32);
            appendCode(coordinates, point.x() + 33);
            appendCode(coordinates, point.y() + 33);
            send(QByteArray("\x1b[M") + coordinates.toUtf8(), false);
        } else if (point.x() < 223 && point.y() < 223) {
            send(QByteArray("\x1b[M") + char((release ? 3 : button) + mod + 32)
                 + char(point.x() + 33) + char(point.y() + 33), false);
        }
    }

    void drawCursor(Scene *scene, const TerminalFrame &frame)
    {
        const auto x = frame.cursor_x;
        const auto y = frame.cursor_y;
        const bool focused = hasActiveFocus();
        if (m_running && focused && x >= 0 && y >= 0 && !m_preedit.isEmpty()) {
            clear(scene->cursor);
            scene->cursorShape = UINT32_MAX;
            const auto left = x * m_cellWidth;
            const auto top = y * m_cellHeight;
            const auto preeditWidth = QFontMetricsF(m_font).horizontalAdvance(m_preedit);
            addRect(window(), scene->cursor, {left, top, preeditWidth, m_cellHeight}, frame.background);
            auto *glyphs = window()->createTextNode();
            glyphs->setRenderType(QSGTextNode::NativeRendering);
            scene->cursor->appendChildNode(glyphs);
            addText(glyphs, m_preedit, m_font, 0, frame.cursor_color, left, top + m_baseline);
            addRect(window(), scene->cursor, {left, top + m_cellHeight - 2, preeditWidth, 1},
                    frame.cursor_color);
            return;
        }
        const auto shape = !m_running || !m_cursorVisible ? 0
            : (focused || frame.cursor_shape == 0 ? frame.cursor_shape : 4);
        const auto color = frame.cursor_color;
        // A block cursor needs the cell text redrawn on top of its fill.
        const bool reusable = shape != 1 && scene->cursorX == x && scene->cursorY == y
            && scene->cursorColor == color && scene->cursorShape == shape
            && scene->font == m_font && scene->session == m_session;
        if (reusable)
            return;
        scene->cursorX = x;
        scene->cursorY = y;
        scene->cursorShape = shape;
        scene->cursorColor = color;
        clear(scene->cursor);
        if (shape == 0 || x < 0 || y < 0)
            return;
        const auto &cell = frame.cells[y * frame.columns + x];
        const auto left = x * m_cellWidth;
        const auto top = y * m_cellHeight;
        const auto width = (cell.style & Wide) ? 2 * m_cellWidth : m_cellWidth;
        if (shape == 1) {
            addRect(window(), scene->cursor, {left, top, width, m_cellHeight}, color);
            if (cell.code && cell.code != 32) {
                auto *glyphs = window()->createTextNode();
                glyphs->setRenderType(QSGTextNode::NativeRendering);
                scene->cursor->appendChildNode(glyphs);
                addText(glyphs, cellText(cell, frame.marks), m_font, cell.style, cell.background,
                        left, top + m_baseline);
            }
        } else if (shape == 2) {
            addRect(window(), scene->cursor, {left, top + m_cellHeight - 2, width, 2}, color);
        } else if (shape == 3) {
            addRect(window(), scene->cursor, {left, top, 2, m_cellHeight}, color);
        } else {
            addRect(window(), scene->cursor, {left, top, width, 1}, color);
            addRect(window(), scene->cursor, {left, top + m_cellHeight - 1, width, 1}, color);
            addRect(window(), scene->cursor, {left, top, 1, m_cellHeight}, color);
            addRect(window(), scene->cursor, {left + width - 1, top, 1, m_cellHeight}, color);
        }
    }

    TerminalView *m_view = nullptr;
    std::atomic_bool m_queued{false};
    QTimer m_blink;
    QTimer m_retry;
    QMetaObject::Connection m_screenChanged;
    bool m_appBlink = false;
    bool m_cursorVisible = true;
    bool m_running = false;
    int m_exitStatus = 0;
    uint m_session = 0;
    QFont m_font;
    qreal m_cellWidth = 1;
    qreal m_cellHeight = 1;
    qreal m_baseline = 1;
    qreal m_wheel = 0;
    qreal m_horizontalWheel = 0;
    QString m_preedit;
    QPoint m_lastPoint{-1, -1};
    int m_mouseButton = 3;
    bool m_selecting = false;
    bool m_hostSave = false;
    bool m_readOnly = false;
};

extern "C" void batik_register_terminal_item()
{
    qmlRegisterType<TerminalSurface>("Batik.Terminal", 1, 0, "TerminalSurface");
}

#include "terminal_item.moc"
