#pragma once

#include <cstddef>
#include <cstdint>

struct TerminalView;
struct TerminalSnapshot;

struct TerminalCell {
    std::uint32_t code;
    std::uint32_t foreground;
    std::uint32_t background;
    std::uint32_t underline;
    std::uint32_t marks_start;
    std::uint16_t marks_len;
    std::uint16_t style;
};

struct TerminalFrame {
    std::uint32_t columns;
    std::uint32_t rows;
    std::uint32_t background;
    std::int32_t cursor_x;
    std::int32_t cursor_y;
    std::uint32_t cursor_shape;
    std::uint32_t cursor_color;
    std::uint32_t cursor_blinks;
    const TerminalCell *cells;
    const std::uint32_t *marks;
    TerminalSnapshot *owner;
};

extern "C" {
TerminalView *batik_terminal_attach(std::uint32_t, void *, void (*)(void *));
void batik_terminal_detach(TerminalView *);
bool batik_terminal_resize(TerminalView *, std::uint16_t, std::uint16_t, std::uint16_t, std::uint16_t);
std::uint32_t batik_terminal_modes(TerminalView *);
bool batik_terminal_exit_status(TerminalView *, std::int32_t *);
bool batik_terminal_cursor_position(TerminalView *, std::int32_t *, std::int32_t *);
void batik_terminal_input(TerminalView *, const char *, std::size_t, bool);
void batik_terminal_scroll(TerminalView *, std::int32_t);
void batik_terminal_select(TerminalView *, std::uint32_t, std::uint32_t, std::uint32_t, bool);
void batik_terminal_copy(TerminalView *, void *, void (*)(void *, const char *, std::size_t));
void batik_terminal_clipboard(TerminalView *, void *, void (*)(void *, const char *, std::size_t));
bool batik_terminal_frame(TerminalView *, TerminalFrame *);
void batik_terminal_free_frame(TerminalFrame *);
}
