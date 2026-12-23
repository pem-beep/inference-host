#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--check-engine")) {
        inference_host_lib::run();
        return ExitCode::SUCCESS;
    }

    #[cfg(all(windows, not(debug_assertions)))]
    {
        // The Windows release is a GUI executable. Only join a console for
        // an explicit CLI check. Redirected output also works without one.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process_id: u32) -> i32;
        }
        // SAFETY: ATTACH_PARENT_PROCESS takes no pointers or owned resources.
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
    let (Some(file), None) = (args.next(), args.next()) else {
        eprintln!("Usage: inference-host --check-engine <file.json>");
        return ExitCode::from(2);
    };
    match inference_host_lib::check_engine(std::path::Path::new(&file)) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
