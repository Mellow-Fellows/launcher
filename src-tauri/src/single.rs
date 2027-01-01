// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
pub fn acquire(again: impl Fn() + Send + Sync + 'static) -> bool {
    system::acquire(Box::new(again))
}

pub fn release() {
    system::release();
}

type Again = Box<dyn Fn() + Send + Sync>;

#[cfg(not(windows))]
mod system {
    use std::sync::Mutex;

    use zbus::blocking::{Connection, connection::Builder};

    const NAME: &str = "eu.mellow-fellows.launcher.SingleInstance";
    const PATH: &str = "/eu/mellow_fellows/launcher/SingleInstance";
    const INTERFACE: &str = "org.SingleInstance.DBus";

    static HELD: Mutex<Option<Connection>> = Mutex::new(None);

    struct Instance(super::Again);

    #[zbus::interface(name = "org.SingleInstance.DBus")]
    impl Instance {
        fn execute_callback(&self, _args: Vec<String>, _dir: String) {
            (self.0)();
        }
    }

    pub fn acquire(again: super::Again) -> bool {
        let connect = || {
            Builder::session()?
                .name(NAME)?
                .replace_existing_names(false)
                .allow_name_replacements(false)
                .serve_at(PATH, Instance(again))?
                .build()
        };
        match connect() {
            Ok(connection) => {
                *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(connection);
                true
            }
            Err(zbus::Error::NameTaken) => {
                let args = (Vec::<String>::new(), "");
                let told = Connection::session()
                    .and_then(|c| c.call_method(Some(NAME), PATH, Some(INTERFACE), "ExecuteCallback", &args));
                if let Err(e) = told {
                    log!("the launcher already running couldn't be told: {e}");
                }
                false
            }
            Err(e) => {
                log!("can't tell whether the launcher runs already: {e}");
                true
            }
        }
    }

    pub fn release() {
        if let Some(connection) = HELD.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = connection.release_name(NAME);
        }
    }
}

#[cfg(windows)]
mod system {
    use std::ptr::null;
    use std::sync::{Mutex, OnceLock};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW,
        GetWindowThreadProcessId, MSG, RegisterClassExW, SMTO_NORMAL, SendMessageTimeoutW, WM_COPYDATA, WNDCLASSEXW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
    };
    use windows_sys::w;

    const MUTEX: *const u16 = w!("eu.mellow-fellows.launcher-sim");
    const CLASS: *const u16 = w!("eu.mellow-fellows.launcher-sic");
    const WINDOW: *const u16 = w!("eu.mellow-fellows.launcher-siw");
    const STARTED_AGAIN: usize = 1543;

    static AGAIN: OnceLock<super::Again> = OnceLock::new();
    static HELD: Mutex<Option<isize>> = Mutex::new(None);

    pub fn acquire(again: super::Again) -> bool {
        let (mutex, taken) = unsafe {
            let mutex = CreateMutexW(null(), 1, MUTEX);
            (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if taken {
            unsafe { CloseHandle(mutex) };
            tell();
            return false;
        }
        *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(mutex as isize);
        let _ = AGAIN.set(again);
        std::thread::spawn(|| {
            unsafe {
                let class = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(message),
                    hInstance: GetModuleHandleW(null()),
                    lpszClassName: CLASS,
                    ..std::mem::zeroed()
                };
                RegisterClassExW(&class);
                let none = std::ptr::null_mut();
                let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
                CreateWindowExW(
                    style,
                    CLASS,
                    WINDOW,
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    none,
                    none,
                    class.hInstance,
                    null(),
                );
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, none, 0, 0) > 0 {
                    DispatchMessageW(&msg);
                }
            }
        });
        true
    }

    fn tell() {
        for _ in 0..40 {
            unsafe {
                let window = FindWindowW(CLASS, WINDOW);
                if !window.is_null() {
                    let mut process = 0;
                    GetWindowThreadProcessId(window, &mut process);
                    AllowSetForegroundWindow(process);
                    let text = b"\0";
                    let data = COPYDATASTRUCT {
                        dwData: STARTED_AGAIN,
                        cbData: text.len() as u32,
                        lpData: text.as_ptr() as _,
                    };
                    let data = &raw const data as LPARAM;
                    SendMessageTimeoutW(window, WM_COPYDATA, 0, data, SMTO_NORMAL, 10_000, std::ptr::null_mut());
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        log!("the launcher already running couldn't be told");
    }

    unsafe extern "system" fn message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_COPYDATA {
            if let Some(again) = AGAIN.get() {
                again();
            }
            return 1;
        }
        unsafe { DefWindowProcW(window, message, w, l) }
    }

    pub fn release() {
        if let Some(mutex) = HELD.lock().unwrap_or_else(|e| e.into_inner()).take() {
            unsafe { CloseHandle(mutex as _) };
        }
    }
}
