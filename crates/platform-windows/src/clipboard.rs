use std::thread;
use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItemsResultStatus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

pub struct Item {
    pub id: String,
    pub body: String,
    pub source: String,
    pub time: String,
}
pub fn copy(text: &str) -> std::io::Result<()> {
    arboard::Clipboard::new()
        .and_then(|mut cb| cb.set_text(text))
        .map_err(std::io::Error::other)
}

// Keep all WinRT history objects on this STA worker until they are released.
fn with_history<T>(
    consume: impl FnOnce(
        &windows::ApplicationModel::DataTransfer::ClipboardHistoryItemsResult,
    ) -> windows::core::Result<T>,
) -> windows::core::Result<Option<T>> {
    let _apartment = crate::Apartment::init()?;
    if !Clipboard::IsHistoryEnabled()? {
        return Ok(None);
    }
    let result = Clipboard::GetHistoryItemsAsync()?.join()?;
    match result.Status()? {
        ClipboardHistoryItemsResultStatus::Success => consume(&result).map(Some),
        ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled => Ok(None),
        ClipboardHistoryItemsResultStatus::AccessDenied => {
            Err(windows::core::HRESULT(0x80070005u32 as i32).into())
        }
        _ => Err(windows::core::HRESULT(0x80004005u32 as i32).into()),
    }
}

fn read(
    result: &windows::ApplicationModel::DataTransfer::ClipboardHistoryItemsResult,
) -> windows::core::Result<Vec<Item>> {
    let list = result.Items()?;
    let mut rows = vec![];
    for i in 0..list.Size()?.min(25) {
        let item = list.GetAt(i)?;
        let Ok(content) = item.Content() else {
            continue;
        };
        let Ok(value) = content.GetTextAsync().and_then(|op| op.join()) else {
            continue;
        };
        if value.is_empty() || value.len() > 1_048_576 {
            continue;
        }
        let source = content
            .Properties()
            .and_then(|p| p.ApplicationName())
            .unwrap_or_default()
            .to_string();
        rows.push(Item {
            id: item.Id()?.to_string(),
            body: value.to_string(),
            source: if source.is_empty() {
                "Windows".into()
            } else {
                source
            },
            time: possu_core::time::stamp(item.Timestamp()?.UniversalTime as u64),
        });
    }
    Ok(rows)
}

pub fn history() -> windows::core::Result<Option<Vec<Item>>> {
    with_history(read)
}
#[derive(Clone, Copy, Default)]
pub struct PasteTarget {
    window: usize,
    owner: u32,
}
impl PasteTarget {
    pub fn is_empty(self) -> bool {
        self.window == 0
    }
}
pub fn paste_target() -> PasteTarget {
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != 0 && pid != std::process::id() {
        PasteTarget {
            window: hwnd as usize,
            owner: pid,
        }
    } else {
        PasteTarget::default()
    }
}
// Restore only the window that was active when the user invoked the palette.
pub fn paste(target: PasteTarget) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    if target.is_empty() {
        return;
    }
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(100));
        let hwnd = target.window as *mut _;
        unsafe {
            // A closed window's handle may already belong to a different process.
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != target.owner {
                return;
            }
            if GetForegroundWindow() != hwnd && SetForegroundWindow(hwnd) == 0 {
                return;
            }
            if GetForegroundWindow() != hwnd {
                return;
            }
            let keys = [
                (VK_CONTROL, 0),
                (VK_V, 0),
                (VK_V, KEYEVENTF_KEYUP),
                (VK_CONTROL, KEYEVENTF_KEYUP),
            ]
            .map(|(vk, flags)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
            SendInput(
                keys.len() as u32,
                keys.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    });
}

#[test]
#[ignore = "Requires Windows with clipboard history enabled"]
fn clipboard_access() -> windows::core::Result<()> {
    let count = with_history(|result| result.Items()?.Size())?;
    assert!(count.is_some(), "Clipboard history is disabled");
    Ok(())
}
