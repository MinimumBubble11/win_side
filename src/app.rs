use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::{
    self, Align, CentralPanel, Context, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, Ui, ViewportCommand, vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tracing::{info, warn};
use windows::Win32::Foundation::HWND;

use crate::commands::AppCommand;
use crate::config::{ConfigStore, DockEdge, DockMode};
use crate::features::launcher::{self, QuickAction};
use crate::features::sysmon::SysMonitor;
use crate::platform::annotate::{self, AnnotateController};
use crate::platform::dock::{DockManager, DockRequest, set_window_visible};
use crate::platform::handles::{self, HandleWindows};
use crate::platform::layout::MonitorLayout;
use crate::platform::single_instance::InstanceGuard;
use crate::platform::timer_window::{self, TimerWindow};
use crate::platform::tray::{self, Tray};
use crate::ui::icons::{self, Icon};
use crate::ui::{theme, widgets};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Tools,
    Settings,
}

pub struct WinSideApp {
    store: ConfigStore,
    expanded: bool,
    expanded_edge: DockEdge,
    page: Page,
    main_hwnd: Option<HWND>,
    dock: Option<DockManager>,
    handle_windows: Option<HandleWindows>,
    monitor: Option<MonitorLayout>,
    rx: Receiver<AppCommand>,
    _tray: Option<Tray>,
    _instance: InstanceGuard,
    last_layout_error: Option<String>,
    last_save_error: Option<String>,
    last_launch_error: Option<String>,
    sysmon: SysMonitor,
    timer: Option<TimerWindow>,
    annotate: Option<AnnotateController>,
    annotating: bool,
    annotate_restore: bool,
    pending_annotate: Option<Instant>,
    force_layout: bool,
    drift_checks: u8,
    logged_logic: bool,
    logged_ui: bool,
}

impl WinSideApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        store: ConfigStore,
        instance: InstanceGuard,
    ) -> Self {
        theme::apply(&cc.egui_ctx);

        let (tx, rx) = unbounded();

        let hwnd = match window_hwnd(cc) {
            Ok(hwnd) => Some(hwnd),
            Err(err) => {
                warn!(error = %err, "failed to obtain window handle; AppBar disabled");
                None
            }
        };

        let handle_windows = match handles::create(
            tx.clone(),
            cc.egui_ctx.clone(),
            store.config.left_handle_y,
            store.config.right_handle_y,
        ) {
            Ok(windows) => Some(windows),
            Err(err) => {
                warn!(error = %err, "failed to create side handle windows");
                None
            }
        };

        let dock = match (hwnd, handle_windows.as_ref()) {
            (Some(main), Some(windows)) => Some(DockManager::new(
                main,
                windows.hwnd(DockEdge::Left),
                windows.hwnd(DockEdge::Right),
            )),
            _ => None,
        };
        let main_hwnd = hwnd;

        let activate_ctx = cc.egui_ctx.clone();
        let activate_tx = tx.clone();
        instance.spawn_activation_listener(move || {
            let _ = activate_tx.send(AppCommand::Activate);
            activate_ctx.request_repaint();
        });

        let tray = match tray::init(tx.clone(), cc.egui_ctx.clone()) {
            Ok(tray) => Some(tray),
            Err(err) => {
                warn!(error = %err, "failed to initialize system tray");
                None
            }
        };

        let expanded = !store.config.start_collapsed;
        let expanded_edge = store.config.edge;
        info!(expanded, edge = ?expanded_edge, "initialized app");

        let mut app = Self {
            store,
            expanded,
            expanded_edge,
            page: Page::Tools,
            main_hwnd,
            dock,
            handle_windows,
            monitor: None,
            rx,
            _tray: tray,
            _instance: instance,
            last_layout_error: None,
            last_save_error: None,
            last_launch_error: None,
            sysmon: SysMonitor::start(),
            timer: match timer_window::create() {
                Ok(timer) => Some(timer),
                Err(err) => {
                    warn!(error = %err, "failed to create timer window");
                    None
                }
            },
            annotate: match annotate::create() {
                Ok(controller) => Some(controller),
                Err(err) => {
                    warn!(error = %err, "failed to create annotation windows");
                    None
                }
            },
            annotating: false,
            annotate_restore: false,
            pending_annotate: None,
            force_layout: true,
            drift_checks: 40,
            logged_logic: false,
            logged_ui: false,
        };
        app.sysmon.set_active(app.expanded);
        app.apply_dock(&cc.egui_ctx);
        if !app.expanded
            && let Some(hwnd) = app.main_hwnd
        {
            set_window_visible(hwnd, false);
        }
        app
    }

    fn save_config(&mut self) {
        match self.store.save() {
            Ok(()) => self.last_save_error = None,
            Err(err) => {
                warn!(error = %err, "failed to save config");
                self.last_save_error = Some(format!("保存配置失败：{err}"));
            }
        }
    }

    fn apply_dock(&mut self, ctx: &Context) {
        let Some(dock) = self.dock.as_mut() else {
            return;
        };
        if self.force_layout {
            self.force_layout = false;
            dock.invalidate();
        }

        let request = DockRequest {
            expanded: self.expanded,
            expanded_edge: self.expanded_edge,
            mode: self.store.config.dock_mode,
            expanded_width_dp: self.store.config.expanded_width_dp,
            handle_width_dp: self.store.config.handle_width_dp,
            handle_height_dp: self.store.config.handle_height_dp,
            left_handle_y: self.store.config.left_handle_y,
            right_handle_y: self.store.config.right_handle_y,
            hide_ears: self.annotating || self.pending_annotate.is_some(),
        };

        let result = dock.apply(request);
        let monitor = dock.last_monitor();
        match result {
            Ok(changed) => {
                self.monitor = monitor;
                self.last_layout_error = None;
                if changed {
                    self.drift_checks = 40;
                    ctx.request_repaint();
                }
            }
            Err(err) => {
                warn!(error = %err, "failed to apply dock layout");
                self.last_layout_error = Some(format!("贴边布局失败：{err}"));
            }
        }
    }

    fn persist_and_apply(&mut self, ctx: &Context) {
        self.save_config();
        self.apply_dock(ctx);
        ctx.request_repaint();
    }

    fn set_expanded(&mut self, ctx: &Context, expanded: bool, edge: DockEdge) {
        if self.expanded == expanded && (!expanded || self.expanded_edge == edge) {
            return;
        }
        let was_expanded = self.expanded;
        self.expanded = expanded;
        if expanded {
            self.expanded_edge = edge;
            self.store.config.edge = edge;
        }
        self.store.config.start_collapsed = !expanded;

        self.save_config();
        self.force_layout = true;
        self.apply_dock(ctx);

        if let Some(hwnd) = self.main_hwnd {
            if expanded && !was_expanded {
                // Position first (while hidden), then show, to avoid a flash at the old rect.
                set_window_visible(hwnd, true);
            } else if !expanded && was_expanded {
                set_window_visible(hwnd, false);
            }
        }
        ctx.request_repaint();
    }

    /// Collapses the sidebar (and hides the ears) before the annotation overlay
    /// appears; the actual overlay starts a moment later so the captured
    /// background no longer contains the sidebar.
    fn request_annotate(&mut self, ctx: &Context) {
        if self.annotate.is_none() || self.annotating || self.pending_annotate.is_some() {
            return;
        }
        self.annotating = true;
        self.annotate_restore = self.expanded;
        self.pending_annotate = Some(Instant::now() + Duration::from_millis(140));
        if self.expanded {
            self.set_expanded(ctx, false, self.expanded_edge);
        } else {
            self.apply_dock(ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(140));
    }

    fn open_config_dir(&mut self) {
        let dir = self.store.dir().to_path_buf();
        let result = std::fs::create_dir_all(&dir).and_then(|_| {
            std::process::Command::new("explorer.exe")
                .arg(&dir)
                .spawn()
                .map(|_| ())
        });
        if let Err(err) = result {
            warn!(error = %err, dir = %dir.display(), "failed to open config folder");
            self.last_layout_error = Some(format!("无法打开配置文件夹：{err}"));
        }
    }

    fn handle_command(&mut self, ctx: &Context, command: AppCommand) {
        match command {
            AppCommand::Expand(side) => self.set_expanded(ctx, true, side),
            AppCommand::TrayToggle => {
                if self.expanded {
                    self.set_expanded(ctx, false, self.expanded_edge);
                } else {
                    self.set_expanded(ctx, true, self.store.config.edge);
                }
            }
            AppCommand::TrayExpand => {
                self.set_expanded(ctx, true, self.store.config.edge);
            }
            AppCommand::TrayCollapse => self.set_expanded(ctx, false, self.expanded_edge),
            AppCommand::OpenConfigDir => self.open_config_dir(),
            AppCommand::TimerToggle => {
                if let Some(timer) = &self.timer {
                    timer.toggle();
                }
            }
            AppCommand::AnnotateStart => self.request_annotate(ctx),
            AppCommand::HandleMoved { side, y_ratio } => {
                self.store.config.set_handle_y(side, y_ratio);
                if let Some(windows) = &self.handle_windows {
                    windows.set_y(side, y_ratio);
                }
                self.save_config();
            }
            AppCommand::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            AppCommand::Activate => self.set_expanded(ctx, true, self.store.config.edge),
        }
    }

    fn draw_edge_border(&self, ui: &Ui) {
        let rect = ui.max_rect();
        let stroke = Stroke::new(1.0, theme::ACCENT_STRONG.gamma_multiply(0.55));
        match self.expanded_edge {
            DockEdge::Right => {
                ui.painter()
                    .line_segment([rect.left_top(), rect.left_bottom()], stroke);
            }
            DockEdge::Left => {
                ui.painter()
                    .line_segment([rect.right_top(), rect.right_bottom()], stroke);
            }
        }
    }

    fn ui_expanded(&mut self, ui: &mut Ui, ctx: &Context) {
        self.draw_edge_border(ui);

        let edge = self.expanded_edge;
        let header_width = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2(header_width, 52.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                let (logo_rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                ui.painter()
                    .rect_filled(logo_rect, CornerRadius::same(12), theme::ACCENT_SOFT);
                icons::paint(ui.painter(), logo_rect, Icon::Apps, theme::ACCENT, 2.0);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new("WinSide 工具栏")
                            .size(20.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new("触控侧边栏 · 常用工具与系统状态")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let icon = match edge {
                        DockEdge::Right => Icon::ChevronRight,
                        DockEdge::Left => Icon::ChevronLeft,
                    };
                    let response = widgets::icon_button(ui, icon, false, 48.0);
                    if response.clicked() {
                        self.set_expanded(ctx, false, edge);
                    }
                });
            },
        );

        ui.add_space(8.0);

        if let Some(page) = widgets::segmented(
            ui,
            self.page,
            &[(Page::Tools, "工具"), (Page::Settings, "设置")],
        ) {
            self.page = page;
        }

        ui.add_space(8.0);

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.page {
                Page::Tools => self.ui_tools(ui, ctx),
                Page::Settings => self.ui_settings(ui, ctx),
            });
    }

    fn ui_tools(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut launch_action: Option<&QuickAction> = None;
        widgets::card(ui, |ui| {
            widgets::section_title(ui, "快捷工具");
            ui.add_space(2.0);
            let gap = 8.0;
            let tile_width = ((ui.available_width() - gap) / 2.0).max(96.0);
            for row in launcher::ACTIONS.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for action in row {
                        let response =
                            widgets::action_tile(ui, action.icon, action.label, tile_width, 56.0);
                        if response.clicked() {
                            launch_action = Some(action);
                        }
                    }
                });
            }
            if let Some(error) = &self.last_launch_error {
                ui.add_space(2.0);
                ui.label(RichText::new(error).size(13.0).color(theme::WARNING));
            }
        });
        if let Some(action) = launch_action {
            match launcher::launch(action) {
                Ok(()) => {
                    self.last_launch_error = None;
                    info!(action = action.label, "quick action launched");
                }
                Err(err) => {
                    warn!(error = %err, action = action.label, "quick action failed");
                    self.last_launch_error = Some(format!("{}：{err}", action.label));
                }
            }
        }

        ui.add_space(10.0);

        let mut open_timer = false;
        let mut start_annotate = false;
        widgets::card(ui, |ui| {
            widgets::section_title(ui, "授课工具");
            ui.add_space(2.0);
            let gap = 8.0;
            let tile_width = ((ui.available_width() - gap) / 2.0).max(96.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if widgets::action_tile(ui, Icon::Timer, "计时器", tile_width, 56.0).clicked() {
                    open_timer = true;
                }
                if widgets::action_tile(ui, Icon::Pen, "随时批注", tile_width, 56.0).clicked() {
                    start_annotate = true;
                }
            });
            ui.label(
                RichText::new("计时器为独立悬浮窗口；随时批注可覆盖整个屏幕实时书写。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
        });
        if open_timer && let Some(timer) = &self.timer {
            timer.show();
        }
        if start_annotate {
            self.request_annotate(ctx);
        }

        ui.add_space(10.0);

        let metrics = self.sysmon.metrics();
        widgets::card(ui, |ui| {
            widgets::section_title(ui, "系统状态");
            ui.add_space(4.0);
            metric_row(
                ui,
                "CPU",
                metrics.cpu_percent,
                theme::ACCENT,
                &format!("{:.0}%", metrics.cpu_percent),
            );
            metric_row(
                ui,
                "内存",
                metrics.memory_percent,
                theme::SUCCESS,
                &format!(
                    "{:.1} / {:.1} GB",
                    metrics.memory_used_gb, metrics.memory_total_gb
                ),
            );
            metric_row(
                ui,
                "C 盘",
                metrics.disk_percent,
                theme::WARNING,
                &format!(
                    "剩余 {:.1} / {:.1} GB",
                    metrics.disk_free_gb, metrics.disk_total_gb
                ),
            );
        });

        ui.add_space(12.0);
    }

    fn ui_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        let edge = self.expanded_edge;
        let dock_mode = self.store.config.dock_mode;
        let config_path = self.store.path().display().to_string();

        let mut settings_changed = false;
        let mut width_commit = false;
        let mut ear_size_commit = false;
        let mut reset_handles = false;

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "展开位置");
            let options = [(DockEdge::Right, "右侧"), (DockEdge::Left, "左侧")];
            if let Some(new_edge) = widgets::segmented(ui, edge, &options)
                && new_edge != edge
            {
                self.store.config.edge = new_edge;
                self.expanded_edge = new_edge;
                settings_changed = true;
            }
            ui.label(
                RichText::new("左右两侧都会常驻小三角；这里决定侧栏从哪一侧展开。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new("收起时小三角悬浮在屏幕边缘，不占用工作区。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "停靠方式");
            let options = [
                (DockMode::Appbar, "占用工作区"),
                (DockMode::Overlay, "悬浮覆盖"),
            ];
            if let Some(new_mode) = widgets::segmented(ui, dock_mode, &options)
                && new_mode != dock_mode
            {
                self.store.config.dock_mode = new_mode;
                settings_changed = true;
            }
            ui.label(
                RichText::new(
                    "占用工作区：最大化窗口会自动避让侧栏。悬浮覆盖：侧栏覆盖在窗口之上。",
                )
                .size(13.0)
                .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "展开宽度");
            ui.spacing_mut().slider_width = (ui.available_width() - 86.0).max(80.0);
            ui.horizontal(|ui| {
                let mut value = self.store.config.expanded_width_dp;
                let response = ui.add(
                    egui::Slider::new(&mut value, 288.0..=520.0)
                        .step_by(8.0)
                        .show_value(false),
                );
                if response.changed() {
                    self.store.config.expanded_width_dp = value.round();
                    self.store.config.sanitize();
                }
                if response.drag_stopped() || (response.changed() && !response.dragged()) {
                    width_commit = true;
                }
                ui.label(
                    RichText::new(format!(
                        "{} dp",
                        self.store.config.expanded_width_dp.round()
                    ))
                    .size(15.0)
                    .color(theme::TEXT),
                );
            });
            ui.label(
                RichText::new("拖动后松开即应用，范围 288–520 dp。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "小三角尺寸");
            ui.spacing_mut().slider_width = (ui.available_width() - 86.0).max(80.0);

            ui.horizontal(|ui| {
                let mut value = self.store.config.handle_width_dp;
                let response = ui.add(
                    egui::Slider::new(&mut value, 20.0..=48.0)
                        .step_by(4.0)
                        .show_value(false),
                );
                if response.changed() {
                    self.store.config.handle_width_dp = value.round();
                    self.store.config.sanitize();
                }
                if response.drag_stopped() || (response.changed() && !response.dragged()) {
                    ear_size_commit = true;
                }
                ui.label(
                    RichText::new(format!(
                        "宽 {} dp",
                        self.store.config.handle_width_dp.round()
                    ))
                    .size(15.0)
                    .color(theme::TEXT),
                );
            });

            ui.horizontal(|ui| {
                let mut value = self.store.config.handle_height_dp;
                let response = ui.add(
                    egui::Slider::new(&mut value, 40.0..=96.0)
                        .step_by(8.0)
                        .show_value(false),
                );
                if response.changed() {
                    self.store.config.handle_height_dp = value.round();
                    self.store.config.sanitize();
                }
                if response.drag_stopped() || (response.changed() && !response.dragged()) {
                    ear_size_commit = true;
                }
                ui.label(
                    RichText::new(format!(
                        "高 {} dp",
                        self.store.config.handle_height_dp.round()
                    ))
                    .size(15.0)
                    .color(theme::TEXT),
                );
            });

            ui.label(
                RichText::new("小三角是悬浮小块，不占用工作区。宽 20–48 dp，高 40–96 dp。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "小三角位置");
            ui.label(
                RichText::new(format!(
                    "左侧 {}% · 右侧 {}%",
                    (self.store.config.left_handle_y * 100.0).round(),
                    (self.store.config.right_handle_y * 100.0).round()
                ))
                .size(14.0)
                .color(theme::TEXT),
            );
            if widgets::touch_button(ui, "重置两侧小三角到居中", false).clicked() {
                reset_handles = true;
            }
            ui.label(
                RichText::new("也可以直接按住侧边小三角上下拖动。")
                    .size(13.0)
                    .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "配置文件");
            ui.label(
                RichText::new(config_path.as_str())
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(2.0);
            if widgets::touch_button(ui, "打开配置文件夹", false).clicked() {
                self.open_config_dir();
            }
        });

        ui.add_space(10.0);

        widgets::card(ui, |ui| {
            widgets::section_title(ui, "关于");
            widgets::key_value(ui, "版本", env!("CARGO_PKG_VERSION"));
            widgets::key_value(ui, "阶段", "M3 系统监控与快捷动作");
            ui.label(
                RichText::new(format!("日志目录：{}", crate::logging::log_dir().display()))
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
        });

        ui.add_space(10.0);

        let active_mode = self.dock.as_ref().and_then(|d| d.active_mode());
        let warning = self
            .dock
            .as_ref()
            .and_then(|d| d.last_warning().map(str::to_owned));
        let monitor = self.monitor;
        let layout_error = self.last_layout_error.clone();
        let save_error = self.last_save_error.clone();
        let configured_edge = self.store.config.edge;
        widgets::card(ui, |ui| {
            widgets::section_title(ui, "运行信息");
            widgets::key_value(ui, "展开侧", configured_edge.label());
            widgets::key_value(
                ui,
                "状态",
                active_mode.map(DockMode::label).unwrap_or("未就绪"),
            );
            if let Some(monitor) = monitor {
                widgets::key_value(
                    ui,
                    "显示器",
                    &format!(
                        "{} × {} px",
                        monitor.monitor.width(),
                        monitor.monitor.height()
                    ),
                );
                widgets::key_value(ui, "缩放", &format!("{}%", monitor.scale_percent()));
            }
            if let Some(warning) = warning {
                ui.add_space(4.0);
                ui.label(RichText::new(warning).size(13.0).color(theme::WARNING));
            }
            if let Some(error) = layout_error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).size(13.0).color(theme::WARNING));
            }
            if let Some(error) = save_error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).size(13.0).color(theme::WARNING));
            }
        });

        ui.add_space(12.0);

        if reset_handles {
            self.store.config.left_handle_y = 0.5;
            self.store.config.right_handle_y = 0.5;
            if let Some(windows) = &self.handle_windows {
                windows.set_y(DockEdge::Left, 0.5);
                windows.set_y(DockEdge::Right, 0.5);
            }
            self.persist_and_apply(ctx);
        } else if settings_changed || width_commit || ear_size_commit {
            self.store.config.sanitize();
            self.persist_and_apply(ctx);
        }
    }
}

fn metric_row(ui: &mut Ui, label: &str, percent: f32, color: eframe::egui::Color32, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(14.0).color(theme::TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(13.0).color(theme::TEXT_MUTED));
        });
    });
    widgets::metric_bar(ui, percent / 100.0, color);
    ui.add_space(6.0);
}

fn window_hwnd(cc: &eframe::CreationContext<'_>) -> Result<HWND> {
    let handle = cc
        .window_handle()
        .map_err(|err| anyhow!("window handle unavailable: {err:?}"))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(HWND(handle.hwnd.get() as *mut core::ffi::c_void)),
        other => Err(anyhow!("unsupported raw window handle: {other:?}")),
    }
}

impl eframe::App for WinSideApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.logged_logic {
            self.logged_logic = true;
            info!(
                dock = self.dock.is_some(),
                expanded = self.expanded,
                "first logic frame"
            );
        }

        if !self.expanded
            && let Some(hwnd) = self.main_hwnd
        {
            set_window_visible(hwnd, false);
        }

        let mut commands = Vec::new();
        while let Ok(command) = self.rx.try_recv() {
            commands.push(command);
        }
        for command in commands {
            self.handle_command(ctx, command);
        }

        if let Some(deadline) = self.pending_annotate {
            let now = Instant::now();
            if now >= deadline {
                self.pending_annotate = None;
                if let Some(controller) = &self.annotate {
                    controller.start(self.expanded_edge);
                }
            } else {
                ctx.request_repaint_after(deadline - now);
            }
        }

        let annotate_active = self.annotate.as_ref().is_some_and(|c| c.is_active());
        if self.annotating && !annotate_active && self.pending_annotate.is_none() {
            self.annotating = false;
            if self.annotate_restore {
                self.annotate_restore = false;
                self.set_expanded(ctx, true, self.expanded_edge);
            }
            ctx.request_repaint();
        }

        // The shell can move a freshly resized/reserved window into the new work
        // area shortly after the AppBar reservation changes. Detect and correct
        // that without re-registering the AppBars.
        let drifted = self.expanded && self.dock.as_ref().is_some_and(|dock| dock.main_drifted());
        if drifted && let Some(dock) = self.dock.as_ref() {
            if let Err(err) = dock.reposition_main() {
                warn!(error = %err, "failed to reposition sidebar window");
            } else {
                self.drift_checks = 20;
            }
        }
        self.apply_dock(ctx);
        self.sysmon.set_active(self.expanded);

        let delay = if self.annotating || self.pending_annotate.is_some() {
            Duration::from_millis(150)
        } else if self.drift_checks > 0 {
            self.drift_checks -= 1;
            Duration::from_millis(150)
        } else if self.expanded {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(2)
        };
        ctx.request_repaint_after(delay);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.logged_ui {
            self.logged_ui = true;
            let viewport = ctx.input(|i| i.viewport().clone());
            info!(inner_rect = ?viewport.inner_rect, "first ui pass");
        }

        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| {
                self.ui_expanded(ui, &ctx);
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(controller) = &self.annotate {
            controller.stop();
        }
        if let Some(dock) = self.dock.as_mut() {
            dock.remove_all();
        }
        info!("WinSide app exiting");
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }
}
