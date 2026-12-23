//! What runs in a terminal when no screen of the fixture fits.

use std::io::Write;

/// Terminal program with a light background, for the scene of that name.
pub fn light() {
    use windows_sys::Win32::System::Console::*;
    // SAFETY: plain console configuration calls.
    unsafe {
        SetConsoleOutputCP(65001);
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        GetConsoleMode(out, &mut mode);
        SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN);
    }
    let text = "\x1b[48;2;250;250;247m\x1b[38;2;40;42;46m\x1b[2J\x1b[H\
        \x1b[1mAPI reference\x1b[22m\r\n\r\n\
        \x1b[38;2;9;105;218mGET\x1b[38;2;40;42;46m  /invoices/{id}\r\n\
        \x1b[38;2;26;127;55mPOST\x1b[38;2;40;42;46m /invoices\r\n\
        \x1b[38;2;207;34;46mDELETE\x1b[38;2;40;42;46m /invoices/{id}\r\n\r\n\
        \x1b[48;2;221;244;255m  Returns the invoice, or 404 when it does not exist.  \
        \x1b[48;2;250;250;247m\r\n\r\n\
        \x1b[38;2;140;149;159mPage 1 of 12\x1b[38;2;40;42;46m\r\n";
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    std::thread::sleep(std::time::Duration::from_secs(36_000));
}
