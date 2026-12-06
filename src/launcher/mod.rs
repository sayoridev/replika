use std::ffi::OsStr;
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
    StoreApp { aumid: String },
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
        LaunchTarget::StoreApp { aumid } => {
            let shell_uri = format!("shell:AppsFolder\\{aumid}");
            shell_execute_verb(OsStr::new("open"), OsStr::new(&shell_uri), None)
        }
    }
}

pub fn launch_item_elevated(item: &LauncherItem) -> io::Result<()> {
    match &item.target {
        LaunchTarget::Command { program, args } => {
            let params = if args.is_empty() {
                None
            } else {
                Some(join_windows_args(args))
            };
            shell_execute_verb(OsStr::new("runas"), OsStr::new(program), params.as_deref())
        }
        LaunchTarget::Shortcut(path) => {
            shell_execute_verb(OsStr::new("runas"), path.as_os_str(), None)
        }
        LaunchTarget::StoreApp { aumid } => {
            let shell_uri = format!("shell:AppsFolder\\{aumid}");
            shell_execute_verb(OsStr::new("runas"), OsStr::new(&shell_uri), None)
        }
    }
}

fn join_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains([' ', '\t', '"']) {
                format!("\"{}\"", arg.replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn encode_os_wide(s: &OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn shell_execute_verb(verb: &OsStr, file: &OsStr, params: Option<&str>) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb_w = encode_os_wide(verb);
    let file_w = encode_os_wide(file);
    let params_w = params.map(|p| encode_os_wide(OsStr::new(p)));
    let params_ptr = params_w.as_ref().map_or(std::ptr::null(), Vec::as_ptr);

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_ptr,
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    let code = result as isize;
    if code > 32 {
        Ok(())
    } else {
        let os_err = io::Error::last_os_error();
        if os_err.raw_os_error().is_some_and(|c| c != 0) {
            Err(os_err)
        } else {
            Err(io::Error::other(format!(
                "ShellExecuteW failed with code {code}"
            )))
        }
    }
}

#[cfg(not(windows))]
fn shell_execute_verb(_verb: &OsStr, _file: &OsStr, _params: Option<&str>) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "ShellExecuteW is only supported on Windows",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_windows_arguments_with_quoting() {
        let args = vec![
            "-NoExit".to_string(),
            "C:\\Program Files\\App".to_string(),
            "plain".to_string(),
        ];
        assert_eq!(
            join_windows_args(&args),
            "-NoExit \"C:\\Program Files\\App\" plain"
        );
    }
}
