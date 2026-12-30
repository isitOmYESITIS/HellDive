//! Pure Win32 E2E test target binary (`helldive-fixture.exe`).
//!
//! Provides deterministic controls for testing UI Automation, password-field
//! exclusion (`ES_PASSWORD` with a synthetic non-real canary string),
//! confirmation dialogs, and scrolling — without depending on any third-party
//! app or network service.
//!
//! Pass `--self-test` to print layout metadata and exit `0` without opening a
//! window (safe for headless CI smoke checks).

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub const FIXTURE_TITLE: &str = "HellDive Fixture";
pub const FIXTURE_CANARY_PASSWORD: &str = "FIXTURE-CANARY-NOT-REAL";
pub const FIXTURE_DELETE_PROMPT: &str = "Delete report? This cannot be undone.";
pub const FIXTURE_LIST_COUNT: usize = 40;

pub const ID_EDIT_NAME: usize = 101;
pub const ID_EDIT_PASSWORD: usize = 102;
pub const ID_BTN_SUBMIT: usize = 103;
pub const ID_BTN_DELETE: usize = 104;
pub const ID_LIST_ITEMS: usize = 105;
pub const ID_LABEL_STATUS: usize = 106;

fn print_self_test() {
    println!(
        "title=\"{FIXTURE_TITLE}\" controls=6 password_masked=true list_items={FIXTURE_LIST_COUNT}"
    );
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_app {
    use std::ptr;

    use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BS_PUSHBUTTON, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
        ES_AUTOHSCROLL, ES_PASSWORD, GetMessageW, IDYES, LB_ADDSTRING, LBS_NOTIFY, MB_ICONWARNING,
        MB_YESNO, MSG, MessageBoxW, PostQuitMessage, RegisterClassW, SW_SHOW, SendMessageW,
        SetWindowTextW, ShowWindow, TranslateMessage, WM_COMMAND, WM_CREATE, WM_DESTROY, WNDCLASSW,
        WS_BORDER, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    use super::{
        FIXTURE_CANARY_PASSWORD, FIXTURE_DELETE_PROMPT, FIXTURE_LIST_COUNT, FIXTURE_TITLE,
        ID_BTN_DELETE, ID_BTN_SUBMIT, ID_EDIT_NAME, ID_EDIT_PASSWORD, ID_LABEL_STATUS,
        ID_LIST_ITEMS,
    };

    fn wide_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn create_ctrl(
        class: &str,
        text: &str,
        style: u32,
        rect: [i32; 4],
        parent: HWND,
        id: usize,
        inst: HINSTANCE,
    ) -> HWND {
        let [x, y, w, h] = rect;
        let cls_w = wide_z(class);
        let txt_w = wide_z(text);
        // SAFETY: class/text buffers are NUL-terminated UTF-16 valid for the call duration.
        unsafe {
            CreateWindowExW(
                0,
                cls_w.as_ptr(),
                txt_w.as_ptr(),
                style,
                x,
                y,
                w,
                h,
                parent,
                id as _,
                inst,
                ptr::null(),
            )
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CREATE => {
                // SAFETY: retrieves module instance handle for child controls.
                let inst = unsafe { GetModuleHandleW(ptr::null()) };
                let label_style = WS_CHILD | WS_VISIBLE;
                let edit_style =
                    WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32;
                let btn_style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32;

                // SAFETY: all child controls are owned by `hwnd`.
                unsafe {
                    create_ctrl(
                        "STATIC",
                        "Name:",
                        label_style,
                        [20, 20, 90, 20],
                        hwnd,
                        0,
                        inst,
                    );
                    create_ctrl(
                        "EDIT",
                        "",
                        edit_style,
                        [110, 18, 250, 24],
                        hwnd,
                        ID_EDIT_NAME,
                        inst,
                    );

                    create_ctrl(
                        "STATIC",
                        "Password:",
                        label_style,
                        [20, 56, 90, 20],
                        hwnd,
                        0,
                        inst,
                    );
                    create_ctrl(
                        "EDIT",
                        FIXTURE_CANARY_PASSWORD,
                        edit_style | ES_PASSWORD as u32,
                        [110, 54, 250, 24],
                        hwnd,
                        ID_EDIT_PASSWORD,
                        inst,
                    );

                    create_ctrl(
                        "BUTTON",
                        "Submit",
                        btn_style,
                        [110, 92, 110, 28],
                        hwnd,
                        ID_BTN_SUBMIT,
                        inst,
                    );
                    create_ctrl(
                        "BUTTON",
                        "Delete report",
                        btn_style,
                        [236, 92, 124, 28],
                        hwnd,
                        ID_BTN_DELETE,
                        inst,
                    );

                    create_ctrl(
                        "STATIC",
                        "Status: Ready",
                        label_style,
                        [20, 132, 340, 20],
                        hwnd,
                        ID_LABEL_STATUS,
                        inst,
                    );

                    let list = create_ctrl(
                        "LISTBOX",
                        "",
                        WS_CHILD
                            | WS_VISIBLE
                            | WS_BORDER
                            | WS_VSCROLL
                            | WS_TABSTOP
                            | LBS_NOTIFY as u32,
                        [20, 162, 340, 180],
                        hwnd,
                        ID_LIST_ITEMS,
                        inst,
                    );
                    if !list.is_null() {
                        for idx in 1..=FIXTURE_LIST_COUNT {
                            let item = wide_z(&format!("Item {idx:02}"));
                            SendMessageW(list, LB_ADDSTRING, 0, item.as_ptr() as LPARAM);
                        }
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                if id == ID_BTN_SUBMIT {
                    // SAFETY: updates fixture status label text cleanly.
                    unsafe {
                        let status = windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem(
                            hwnd,
                            ID_LABEL_STATUS as i32,
                        );
                        if !status.is_null() {
                            let msg_w = wide_z("Status: Submitted");
                            SetWindowTextW(status, msg_w.as_ptr());
                        }
                    }
                } else if id == ID_BTN_DELETE {
                    let text_w = wide_z(FIXTURE_DELETE_PROMPT);
                    let cap_w = wide_z(FIXTURE_TITLE);
                    // SAFETY: displays modal confirmation dialog for E2E safety-gate testing.
                    let answer = unsafe {
                        MessageBoxW(
                            hwnd,
                            text_w.as_ptr(),
                            cap_w.as_ptr(),
                            MB_YESNO | MB_ICONWARNING,
                        )
                    };
                    let label = if answer == IDYES {
                        "Status: Confirmed delete"
                    } else {
                        "Status: Cancelled delete"
                    };
                    // SAFETY: updates status label with the dialog outcome.
                    unsafe {
                        let status = windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem(
                            hwnd,
                            ID_LABEL_STATUS as i32,
                        );
                        if !status.is_null() {
                            let msg_w = wide_z(label);
                            SetWindowTextW(status, msg_w.as_ptr());
                        }
                    }
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: terminates the fixture window message loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: delegates unhandled window messages to Windows default proc.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    pub(super) fn run_gui() -> Result<(), String> {
        let class_w = wide_z("HellDiveFixtureClass");
        let title_w = wide_z(FIXTURE_TITLE);
        // SAFETY: queries current process module instance.
        let inst = unsafe { GetModuleHandleW(ptr::null()) };

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
            lpszMenuName: ptr::null(),
            lpszClassName: class_w.as_ptr(),
        };
        // SAFETY: class struct and name string are valid for registration.
        if unsafe { RegisterClassW(&wc) } == 0 {
            return Err("RegisterClassW failed".to_owned());
        }

        // SAFETY: creates the main fixture test window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_w.as_ptr(),
                title_w.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                400,
                400,
                ptr::null_mut(),
                ptr::null_mut(),
                inst,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".to_owned());
        }

        // SAFETY: displays window and runs standard Win32 message loop.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let mut msg = MSG {
                hwnd: ptr::null_mut(),
                message: 0,
                wParam: 0,
                lParam: 0,
                time: 0,
                pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            };
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }
}

fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        print_self_test();
        return;
    }

    #[cfg(windows)]
    {
        if let Err(err) = win_app::run_gui() {
            eprintln!("helldive-fixture error: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("helldive-fixture GUI requires Windows (pass --self-test for metadata)");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FIXTURE_CANARY_PASSWORD, FIXTURE_DELETE_PROMPT, FIXTURE_LIST_COUNT, FIXTURE_TITLE,
        ID_BTN_DELETE, ID_BTN_SUBMIT, ID_EDIT_NAME, ID_EDIT_PASSWORD, ID_LABEL_STATUS,
        ID_LIST_ITEMS,
    };

    #[test]
    fn fixture_layout_ids_are_distinct_and_canary_is_synthetic() {
        let mut ids = [
            ID_EDIT_NAME,
            ID_EDIT_PASSWORD,
            ID_BTN_SUBMIT,
            ID_BTN_DELETE,
            ID_LIST_ITEMS,
            ID_LABEL_STATUS,
        ];
        ids.sort_unstable();
        for pair in ids.windows(2) {
            assert_ne!(pair[0], pair[1], "duplicate control ID");
        }
        assert_eq!(FIXTURE_TITLE, "HellDive Fixture");
        assert!(FIXTURE_DELETE_PROMPT.contains("cannot be undone"));
        assert!(FIXTURE_CANARY_PASSWORD.contains("NOT-REAL"));
        const {
            assert!(FIXTURE_LIST_COUNT >= 20);
        }
    }
}
