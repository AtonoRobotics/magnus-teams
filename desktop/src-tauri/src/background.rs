//! Magnus keeps working on this computer with its window closed. While this
//! computer is connected, closing the window hides it, and an icon in the
//! system tray opens it again or quits the app. The person may also have the
//! app start when they sign in to the computer, with its window hidden, so
//! Magnus can use the computer when they ask from their phone or the web.
//! Without a tray to come back through (a Linux desktop without one),
//! closing the window quits as it always did.
use crate::{local, App, Res};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window, WindowEvent};

/// What the app is started with at sign-in: start hidden, in the tray.
const BACKGROUND_ARG: &str = "--background";
const MAIN: &str = "main";

/// Whether the tray icon is there to open the window again.
#[derive(Default)]
pub struct Background {
    tray: AtomicBool,
}

/// At start: the tray icon, this computer's saved connection, and the window
/// hidden when the system started the app and the computer is connected.
pub fn start(app: &tauri::App) {
    let h = app.handle();
    // The tray library loads the system's at run time and panics when there
    // is none; the app goes on without a tray.
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray(h))).is_ok_and(|r| r.is_ok());
    app.manage(Background { tray: AtomicBool::new(made) });
    let connected = h.try_state::<App>().is_some_and(|a| local::resume(&a).is_ok() && local::connected(&a));
    if made && connected && std::env::args().any(|a| a == BACKGROUND_ARG) {
        if let Some(w) = h.get_webview_window(MAIN) {
            let _ = w.hide();
        }
    }
}

fn tray(h: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(h, "open", "Open Magnus", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(h, "quit", "Quit Magnus", true, None::<&str>)?;
    let menu = Menu::with_items(h, &[&open, &quit_item])?;
    let mut b = TrayIconBuilder::with_id("magnus")
        .menu(&menu)
        .tooltip("Magnus")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(t.app_handle());
            }
        });
    if let Some(icon) = h.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(h)?;
    Ok(())
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Quitting ends this computer's connection, which comes back when the app
/// starts again.
fn quit(app: &AppHandle) {
    if let Some(a) = app.try_state::<App>() {
        local::end(&a);
    }
    app.exit(0);
}

/// Closing the main window hides it while this computer is connected and
/// the tray can bring it back; otherwise the app closes as before.
pub fn on_window_event(w: &Window, e: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = e else { return };
    if w.label() != MAIN {
        return;
    }
    let h = w.app_handle();
    let tray = h.try_state::<Background>().is_some_and(|b| b.tray.load(Ordering::Relaxed));
    if keep_running(tray, h.try_state::<App>().is_some_and(|a| local::connected(&a))) {
        api.prevent_close();
        let _ = w.hide();
    }
}

fn keep_running(tray: bool, connected: bool) -> bool {
    tray && connected
}

/// The command that starts this app hidden: the AppImage's own file when it
/// runs from one (the program inside it moves at each start).
fn start_command() -> Res<PathBuf> {
    if let Some(p) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        return Ok(p);
    }
    std::env::current_exe().map_err(|e| format!("cannot find this app: {e}"))
}

/// Whether the app starts when the person signs in to this computer.
#[tauri::command]
pub fn login_start_state() -> Res<bool> {
    login::is_on()
}

#[tauri::command]
pub fn login_start_set(on: bool) -> Res<()> {
    if on {
        login::turn_on(&start_command()?)
    } else {
        login::turn_off()
    }
}

/// On Linux, an entry in the person's autostart folder (XDG Autostart).
#[cfg(target_os = "linux")]
mod login {
    use super::BACKGROUND_ARG;
    use crate::Res;
    use std::path::{Path, PathBuf};

    fn file() -> Res<PathBuf> {
        Ok(dirs::config_dir().ok_or("this computer has no settings folder")?.join("autostart").join("magnus-teams.desktop"))
    }

    /// A path as one argument of a desktop entry's Exec line. Inside the
    /// quotes `"`, `` ` ``, `$` and `\` take a backslash (the quoting rule),
    /// and every backslash is then doubled (the string escape rule, which is
    /// undone first): `\\"`, `\\$`, and four for a backslash.
    pub(super) fn quoted(p: &Path) -> String {
        let mut s = String::from("\"");
        for c in p.display().to_string().chars() {
            match c {
                '%' => s.push_str("%%"),
                '\\' => s.push_str("\\\\\\\\"),
                '"' | '`' | '$' => {
                    s.push_str("\\\\");
                    s.push(c);
                }
                _ => s.push(c),
            }
        }
        s.push('"');
        s
    }

    pub(super) fn entry(command: &Path) -> Res<String> {
        let raw = command.display().to_string();
        if raw.contains('\n') || raw.contains('\r') {
            return Err("the app path contains a line break".into());
        }
        Ok(format!(
            "[Desktop Entry]\nType=Application\nName=Magnus\nComment=Lets Magnus use this computer\nExec={} {BACKGROUND_ARG}\nX-GNOME-Autostart-enabled=true\n",
            quoted(command)
        ))
    }

    pub fn is_on() -> Res<bool> {
        Ok(file()?.is_file())
    }

    pub fn turn_on(command: &Path) -> Res<()> {
        let content = entry(command)?;
        let f = file()?;
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(f, content).map_err(|e| e.to_string())
    }

    pub fn turn_off() -> Res<()> {
        match std::fs::remove_file(file()?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// On Windows, a value under the person's Run key, set with the system's own
/// `reg` program.
#[cfg(target_os = "windows")]
mod login {
    use super::BACKGROUND_ARG;
    use crate::Res;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "Magnus Teams";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg(args: &[&str]) -> Res<bool> {
        let out = Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("cannot run reg: {e}"))?;
        Ok(out.status.success())
    }

    pub fn is_on() -> Res<bool> {
        reg(&["query", RUN_KEY, "/v", VALUE])
    }

    pub fn turn_on(command: &Path) -> Res<()> {
        let raw = command.display().to_string();
        if raw.contains('"') || raw.contains('\r') || raw.contains('\n') {
            return Err("the app path contains invalid characters".into());
        }
        let data = format!("\"{raw}\" {BACKGROUND_ARG}");
        if reg(&["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &data, "/f"])? {
            Ok(())
        } else {
            Err("Windows did not let Magnus start at sign-in.".into())
        }
    }

    pub fn turn_off() -> Res<()> {
        if !is_on()? || reg(&["delete", RUN_KEY, "/v", VALUE, "/f"])? {
            Ok(())
        } else {
            Err("Windows did not let Magnus stop starting at sign-in.".into())
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod login {
    use crate::Res;
    use std::path::Path;

    const UNSUPPORTED: &str = "Starting at sign-in is not available on this system yet.";

    pub fn is_on() -> Res<bool> {
        Ok(false)
    }

    pub fn turn_on(_: &Path) -> Res<()> {
        Err(UNSUPPORTED.into())
    }

    pub fn turn_off() -> Res<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_hides_only_when_the_tray_can_bring_it_back_and_the_computer_is_connected() {
        assert!(keep_running(true, true));
        assert!(!keep_running(false, true), "with no tray, a hidden window could never be opened again");
        assert!(!keep_running(true, false), "with nothing to do, closing the window quits");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_autostart_entry_starts_this_app_hidden_whatever_its_path() {
        // The Desktop Entry spec's Exec key: a literal `$` in a quoted
        // argument is `\\$`, a literal backslash four of them.
        let e = login::entry(std::path::Path::new("/home/ana/Apps/My \"Magnus\" $1 `x` a\\b %U.AppImage")).unwrap();
        assert!(e.contains(r#"Exec="/home/ana/Apps/My \\"Magnus\\" \\$1 \\`x\\` a\\\\b %%U.AppImage" --background"#), "{e}");
        assert!(e.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(login::entry(std::path::Path::new("/home/ana/bad\nExec=evil")).is_err());
        assert!(login::entry(std::path::Path::new("/home/ana/bad\rExec=evil")).is_err());
    }
}
