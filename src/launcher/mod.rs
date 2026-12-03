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
    pub name_lower: String,
    pub description: String,
    pub description_lower: String,
    pub target: LaunchTarget,
}

impl LauncherItem {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        target: LaunchTarget,
    ) -> Self {
        let name = name.into();
        let description = description.into();
        let name_lower = name.to_lowercase();
        let description_lower = description.to_lowercase();
        Self {
            name,
            name_lower,
            description,
            description_lower,
            target,
        }
    }
}

pub fn default_items() -> Vec<LauncherItem> {
    vec![
        LauncherItem::new(
            "Notepad",
            "Windows Text Editor",
            LaunchTarget::Command {
                program: "notepad.exe".to_string(),
                args: Vec::new(),
            },
        ),
        LauncherItem::new(
            "Calculator",
            "Windows Calculator",
            LaunchTarget::Command {
                program: "calc.exe".to_string(),
                args: Vec::new(),
            },
        ),
        LauncherItem::new(
            "File Explorer",
            "Browse files and folders",
            LaunchTarget::Command {
                program: "explorer.exe".to_string(),
                args: Vec::new(),
            },
        ),
        LauncherItem::new(
            "Command Prompt",
            "Windows command-line shell",
            LaunchTarget::Command {
                program: "cmd.exe".to_string(),
                args: Vec::new(),
            },
        ),
        LauncherItem::new(
            "PowerShell",
            "Windows PowerShell",
            LaunchTarget::Command {
                program: "powershell.exe".to_string(),
                args: Vec::new(),
            },
        ),
        LauncherItem::new(
            "Task Manager",
            "Inspect processes and performance",
            LaunchTarget::Command {
                program: "taskmgr.exe".to_string(),
                args: Vec::new(),
            },
        ),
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
