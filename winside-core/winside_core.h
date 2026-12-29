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
int32_t winside_get_volume(float* out);
int32_t winside_set_volume(float level);

#ifdef __cplusplus
}
#endif
