#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct WinSideMetrics {
    double cpu_percent;
    double memory_percent;
    double memory_used_gb;
    double memory_total_gb;
    double disk_percent;
    double disk_free_gb;
    double disk_total_gb;
} WinSideMetrics;

const char* winside_version(void);
int32_t winside_get_metrics(WinSideMetrics* out);
int32_t winside_capture_screen(int32_t x, int32_t y, int32_t w, int32_t h, uint8_t* buffer, uintptr_t buffer_len);
int32_t winside_appbar_register(intptr_t hwnd, int32_t edge, int32_t left, int32_t top, int32_t right, int32_t bottom);
void winside_appbar_remove(intptr_t hwnd);
int32_t winside_set_panel_region(intptr_t hwnd, int32_t width, int32_t height, int32_t radius, int32_t round_left, int32_t round_right);
/* paints the rounded capsule side-ear into a layered window (arrow: 1 right, 2 left) */
int32_t winside_paint_ear(intptr_t hwnd, int32_t win_width, int32_t win_height, int32_t cap_width, int32_t cap_height, int32_t radius, int32_t arrow, float scale);
int32_t winside_get_volume(float* out);
int32_t winside_set_volume(float level);
int32_t winside_get_mute(void);
int32_t winside_set_mute(int32_t mute);

typedef void (*WinSideTrayCallback)(int32_t command);
int32_t winside_tray_init(WinSideTrayCallback callback);
void winside_tray_shutdown(void);
int32_t winside_single_instance(void);
int32_t winside_set_autostart(int32_t enable);
int32_t winside_get_autostart(void);

/* overlay annotation; edge: 0 = docked left, non-zero = docked right */
int32_t winside_annotate_start(int32_t edge);
void winside_annotate_stop(void);
int32_t winside_annotate_active(void);
/* tool: 0 = select (click-through), 1 = pen, 2 = eraser */
int32_t winside_annotate_set_tool(int32_t tool);
int32_t winside_annotate_get_tool(void);
/* color index 0..4, width index 0..2 (thin / medium / thick) */
int32_t winside_annotate_set_color(int32_t index);
int32_t winside_annotate_get_color(void);
int32_t winside_annotate_set_width(int32_t index);
int32_t winside_annotate_get_width(void);
/* undoes one ink action in order: last pen stroke, last eraser gesture, or last clear; 1 when ink changed */
int32_t winside_annotate_undo(void);
/* clears every stroke; the clear is itself undoable; 0 on success */
int32_t winside_annotate_clear(void);
int32_t winside_annotate_focus(void);

#ifdef __cplusplus
}
#endif
