use mods_core::GameLaunch;

#[cfg(windows)]
pub fn spawn_game(spec: &GameLaunch) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let mut cmd = std::process::Command::new(&spec.program);
    cmd.args(&spec.args);
    if let Some(dir) = &spec.work_dir {
        cmd.current_dir(dir);
    }
    match cmd.spawn() {
        Ok(_) => return Ok(()),
        Err(e) if e.raw_os_error() == Some(740) => {}
        Err(e) => return Err(format!("启动游戏失败：{e}")),
    }

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    let verb = wide(OsStr::new("runas"));
    let file = wide(spec.program.as_os_str());
    let parameters: Vec<u16> = if spec.args.is_empty() {
        Vec::new()
    } else {
        wide(OsStr::new(&spec.args.join(" ")))
    };
    let directory: Vec<u16> = spec
        .work_dir
        .as_deref()
        .map(|p| wide(p.as_os_str()))
        .unwrap_or_default();
    let parameters_ptr = if parameters.is_empty() {
        std::ptr::null()
    } else {
        parameters.as_ptr()
    };
    let directory_ptr = if directory.is_empty() {
        std::ptr::null()
    } else {
        directory.as_ptr()
    };

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters_ptr,
            directory_ptr,
            SW_SHOWNORMAL,
        )
    };
    let code = result as isize;
    if code > 32 {
        Ok(())
    } else if code == 5 {
        Err("启动游戏失败：已取消管理员授权（需要 UAC 提权）".to_string())
    } else {
        Err(format!("启动游戏失败：ShellExecute 错误码 {code}"))
    }
}

#[cfg(not(windows))]
pub fn spawn_game(spec: &GameLaunch) -> Result<(), String> {
    let mut cmd = std::process::Command::new(&spec.program);
    cmd.args(&spec.args);
    if let Some(dir) = &spec.work_dir {
        cmd.current_dir(dir);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("启动游戏失败：{e}"))
}
