#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let Some(command @ ("--engine-template" | "--check-engine" | "--add-engine" | "--add-preset")) =
        command.as_ref().and_then(|s| s.to_str())
    else {
        inference_host_lib::run();
        return ExitCode::SUCCESS;
    };

    #[cfg(all(windows, not(debug_assertions)))]
    {
        // The Windows release is a GUI executable. Only join a console for
        // an explicit CLI command. Redirected output also works without one.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process_id: u32) -> i32;
        }
        // SAFETY: ATTACH_PARENT_PROCESS takes no pointers or owned resources.
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
    let args: Vec<_> = args.collect();
    let result = match (command, args.as_slice()) {
        ("--engine-template", [id, rest @ ..])
            if rest.is_empty() || (rest.len() == 1 && rest[0] == "--docker") =>
        {
            inference_host_lib::engine_template(&id.to_string_lossy(), !rest.is_empty())
        }
        ("--check-engine", [file]) => inference_host_lib::check_engine(Path::new(file)),
        ("--add-engine", [file]) => inference_host_lib::add_engine(Path::new(file)),
        ("--add-preset", [file]) => inference_host_lib::add_preset(Path::new(file)),
        _ => {
            eprintln!(
                "Usage: inference-host --engine-template <ID> [--docker]\n       inference-host --check-engine|--add-engine|--add-preset <file.json>"
            );
            return ExitCode::from(2);
        }
    };
    match result {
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
