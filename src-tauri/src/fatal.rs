// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
use std::panic::PanicHookInfo;

pub fn watch() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info: &PanicHookInfo| {
        let place = info
            .location()
            .map(|l| format!(" ({}:{})", l.file(), l.line()))
            .unwrap_or_default();
        let reason = info.payload_as_str().unwrap_or("no reason given");
        log!("the launcher ended itself: {reason}{place}");
        before(info);
        if !cfg!(debug_assertions) {
            show(&format!(
                "Something went wrong and the launcher had to stop.\n\n{reason}{place}"
            ));
        }
    }));
}

pub fn no_window(reason: &str) -> ! {
    log!("no window: {reason}");
    show(&format!(
        "The launcher's window couldn't open. This is usually the graphics driver: install the newest one for your graphics \
         card, then try again.\n\nUntil then, version 1.0.2 works without it (decline its update): \
         https://github.com/Mellow-Fellows/launcher/releases/tag/v1.0.2\n\n{reason}"
    ));
    std::process::exit(1);
}

#[cfg(windows)]
fn show(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(&with_log(text)), wide("Mellow Fellows Launcher"));
    let shown = std::thread::Builder::new().spawn(move || {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            )
        };
    });
    if let Ok(shown) = shown {
        let _ = shown.join();
    }
}

#[cfg(not(windows))]
fn show(text: &str) {
    let text = with_log(text);
    eprintln!("{text}");
    let title = "Mellow Fellows Launcher";
    let ways: [(&str, &[&str]); 2] = [
        ("kdialog", &["--title", title, "--error", &text]),
        ("zenity", &["--error", "--no-markup", "--title", title, "--text", &text]),
    ];
    for (tool, args) in ways {
        if std::process::Command::new(tool).args(args).status().is_ok() {
            return;
        }
    }
}

fn with_log(text: &str) -> String {
    match crate::launcher::Launcher::data_dir() {
        Some(dir) => format!(
            "{text}\n\nMore in the launcher's log: {}",
            dir.join("launcher.log").display()
        ),
        None => text.into(),
    }
}
