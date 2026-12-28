use std::process::{Command, Stdio};

use anyhow::{Context as _, Result};

use crate::ui::icons::Icon;

pub struct QuickAction {
    pub label: &'static str,
    pub icon: Icon,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

pub const ACTIONS: &[QuickAction] = &[
    QuickAction {
        label: "任务管理器",
        icon: Icon::TaskManager,
        program: "taskmgr.exe",
        args: &[],
    },
    QuickAction {
        label: "记事本",
        icon: Icon::Notepad,
        program: "notepad.exe",
        args: &[],
    },
    QuickAction {
        label: "计算器",
        icon: Icon::Calculator,
        program: "calc.exe",
        args: &[],
    },
    QuickAction {
        label: "画图",
        icon: Icon::Paint,
        program: "mspaint.exe",
        args: &[],
    },
    QuickAction {
        label: "资源管理器",
        icon: Icon::Folder,
        program: "explorer.exe",
        args: &[],
    },
    QuickAction {
        label: "系统设置",
        icon: Icon::Settings,
        program: "explorer.exe",
        args: &["ms-settings:"],
    },
];

pub fn launch(action: &QuickAction) -> Result<()> {
    let mut command = Command::new(action.program);
    command.args(action.args);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .with_context(|| format!("无法启动 {}", action.program))?;
    Ok(())
}
