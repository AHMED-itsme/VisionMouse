use crate::gesture::Event;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub fn pause_key() -> bool {
    unsafe { GetAsyncKeyState(VK_F8 as i32) < 0 }
}
pub fn send(event: Event) -> bool {
    let make = |dx, dy, data, flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut inputs = Vec::with_capacity(2);
    match event {
        Event::Move(x, y) => inputs.push(make(
            x.round() as i32,
            y.round() as i32,
            0,
            MOUSEEVENTF_MOVE,
        )),
        Event::Scroll(delta) => inputs.push(make(0, 0, delta as u32, MOUSEEVENTF_WHEEL)),
        Event::Click | Event::RightClick => {
            let (down, up) = if event == Event::Click {
                (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
            } else {
                (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
            };
            inputs.extend([make(0, 0, 0, down), make(0, 0, 0, up)]);
        }
        Event::Pause => return true,
    }
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        ) == inputs.len() as u32
    }
}
