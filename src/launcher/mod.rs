use std::io;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub enum LaunchTarget {
    Command { program: String, args: Vec<String> },
    Shortcut(PathBuf),
}

#[derive(Debug, Clone)]
pub struct LauncherItem {
    pub name: String,
    pub description: String,
    pub target: LaunchTarget,
}

pub fn default_items() -> Vec<LauncherItem> {
    vec![
        LauncherItem {
            name: "Notepad".to_string(),
            description: "Windows Text Editor".to_string(),
            target: LaunchTarget::Command {
                program: "notepad.exe".to_string(),
                args: Vec::new(),
            },
        },
        LauncherItem {
            name: "Calculator".to_string(),
            description: "Windows Calculator".to_string(),
            target: LaunchTarget::Command {
                program: "calc.exe".to_string(),
                args: Vec::new(),
            },
        },
        LauncherItem {
            name: "File Explorer".to_string(),
            description: "Browse files and folders".to_string(),
            target: LaunchTarget::Command {
                program: "explorer.exe".to_string(),
                args: Vec::new(),
            },
        },
        LauncherItem {
            name: "Command Prompt".to_string(),
            description: "Windows command-line shell".to_string(),
            target: LaunchTarget::Command {
                program: "cmd.exe".to_string(),
                args: Vec::new(),
            },
        },
        LauncherItem {
            name: "PowerShell".to_string(),
            description: "Windows PowerShell".to_string(),
            target: LaunchTarget::Command {
                program: "powershell.exe".to_string(),
                args: Vec::new(),
            },
        },
        LauncherItem {
            name: "Task Manager".to_string(),
            description: "Inspect processes and performance".to_string(),
            target: LaunchTarget::Command {
                program: "taskmgr.exe".to_string(),
                args: Vec::new(),
            },
        },
    ]
}

pub fn launch_item(item: &LauncherItem) -> io::Result<()> {
    match &item.target {
        LaunchTarget::Command { program, args } => {
            Command::new(program).args(args).spawn()?;
            Ok(())
        }
        LaunchTarget::Shortcut(path) => {
            let mut cmd = Command::new("cmd");
            cmd.args(["/C", "start", ""]).arg(path);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.spawn()?;
            Ok(())
        }
    }
}
