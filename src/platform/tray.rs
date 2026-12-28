use std::sync::Arc;

use anyhow::{Context as _, Result};
use crossbeam_channel::Sender;
use eframe::egui;
use tracing::info;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::commands::AppCommand;
use crate::icon_art;

pub struct Tray {
    _icon: TrayIcon,
}

pub fn init(tx: Sender<AppCommand>, ctx: egui::Context) -> Result<Tray> {
    let toggle = MenuItem::with_id("toggle", "展开 / 收起", true, None);
    let expand = MenuItem::with_id("expand", "展开侧栏", true, None);
    let collapse = MenuItem::with_id("collapse", "收起侧栏", true, None);
    let timer = MenuItem::with_id("timer", "计时器", true, None);
    let annotate = MenuItem::with_id("annotate", "随时批注", true, None);
    let open_config = MenuItem::with_id("open_config", "打开配置文件夹", true, None);
    let quit = MenuItem::with_id("quit", "退出 WinSide", true, None);
    let separator_a = PredefinedMenuItem::separator();
    let separator_b = PredefinedMenuItem::separator();

    let menu = Menu::with_items(&[
        &toggle,
        &separator_a,
        &expand,
        &collapse,
        &timer,
        &annotate,
        &separator_b,
        &open_config,
        &quit,
    ])
    .context("building tray menu")?;

    let menu_tx = tx.clone();
    let menu_ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let command = match event.id.0.as_str() {
            "toggle" => Some(AppCommand::TrayToggle),
            "expand" => Some(AppCommand::TrayExpand),
            "collapse" => Some(AppCommand::TrayCollapse),
            "timer" => Some(AppCommand::TimerToggle),
            "annotate" => Some(AppCommand::AnnotateStart),
            "open_config" => Some(AppCommand::OpenConfigDir),
            "quit" => Some(AppCommand::Quit),
            _ => None,
        };
        if let Some(command) = command {
            let _ = menu_tx.send(command);
            menu_ctx.request_repaint();
        }
    })));

    let tray_tx = tx;
    let tray_ctx = ctx;
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tray_tx.send(AppCommand::TrayToggle);
            tray_ctx.request_repaint();
        }
    }));

    let icon = Icon::from_rgba(icon_art::rgba(32, 32), 32, 32).context("creating tray icon")?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("WinSide 触控侧边栏")
        .with_icon(icon)
        .with_menu_on_left_click(false)
        .build()
        .context("creating tray icon")?;

    info!("tray icon created");
    Ok(Tray { _icon: tray })
}
