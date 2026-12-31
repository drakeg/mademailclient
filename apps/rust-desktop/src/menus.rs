#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct NativeMenus {
    _menu: muda::Menu,
    read: muda::MenuItem,
    star: muda::MenuItem,
    move_folder: muda::MenuItem,
    reply: muda::MenuItem,
    reply_all: muda::MenuItem,
    forward: muda::MenuItem,
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub struct NativeMenus;

impl NativeMenus {
    pub fn update_message(
        &self,
        enabled: bool,
        unread: bool,
        flagged: bool,
        movable: bool,
        replyable: bool,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.read
                .set_text(if unread { "Mark Read" } else { "Mark Unread" });
            self.star.set_text(if flagged { "Unstar" } else { "Star" });
            self.read.set_enabled(enabled);
            self.star.set_enabled(enabled);
            self.move_folder.set_enabled(movable);
            self.reply.set_enabled(replyable);
            self.reply_all.set_enabled(replyable);
            self.forward.set_enabled(replyable);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (enabled, unread, flagged, movable, replyable);
    }

    pub fn install(
        _cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            use muda::accelerator::{Accelerator, Code, Modifiers};
            use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};
            let command = if cfg!(target_os = "macos") {
                Modifiers::META
            } else {
                Modifiers::CONTROL
            };
            let menu = Menu::new();
            #[cfg(target_os = "macos")]
            {
                let app = Submenu::new("Made Mail", true);
                app.append_items(&[
                    &MenuItem::with_id("about", "About Made Mail", true, None),
                    &MenuItem::with_id("accounts", "Accounts…", true, None),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::services(None),
                    &PredefinedMenuItem::hide(None),
                    &PredefinedMenuItem::hide_others(None),
                    &PredefinedMenuItem::show_all(None),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::quit(None),
                ])?;
                menu.append(&app)?;
            }
            let file = Submenu::new("File", true);
            file.append_items(&[
                &MenuItem::with_id(
                    "compose",
                    "New Message / Draft…",
                    true,
                    Some(Accelerator::new(command, Code::KeyN)),
                ),
                &MenuItem::with_id("accounts", "Add Account…", true, None),
                &PredefinedMenuItem::close_window(None),
            ])?;
            menu.append(&file)?;
            let edit = Submenu::new("Edit", true);
            edit.append_items(&[
                &MenuItem::with_id(
                    "copy",
                    "Copy",
                    true,
                    Some(Accelerator::new(command, Code::KeyC)),
                ),
                &MenuItem::with_id(
                    "select-all",
                    "Select All",
                    true,
                    Some(Accelerator::new(command, Code::KeyA)),
                ),
            ])?;
            menu.append(&edit)?;
            let view = Submenu::new("View", true);
            view.append(&MenuItem::with_id("all-inboxes", "All Inboxes", true, None))?;
            menu.append(&view)?;
            let mailbox = Submenu::new("Mailbox", true);
            mailbox.append_items(&[
                &MenuItem::with_id(
                    "refresh",
                    "Refresh Current Folder",
                    true,
                    Some(Accelerator::new(command, Code::KeyR)),
                ),
                &MenuItem::new("Rules…", false, None),
                &MenuItem::new("Empty Junk…", false, None),
                &MenuItem::new("Empty Deleted Items…", false, None),
            ])?;
            menu.append(&mailbox)?;
            let message = Submenu::new("Message", true);
            let read = MenuItem::with_id("toggle-read", "Mark Read", false, None);
            let star = MenuItem::with_id("toggle-star", "Star", false, None);
            let move_folder = MenuItem::with_id("move-folder", "Move to Folder…", false, None);
            let reply = MenuItem::with_id("reply", "Reply", false, None);
            let reply_all = MenuItem::with_id("reply-all", "Reply All", false, None);
            let forward = MenuItem::with_id("forward", "Forward", false, None);
            message.append_items(&[
                &reply,
                &reply_all,
                &forward,
                &PredefinedMenuItem::separator(),
                &read,
                &star,
                &move_folder,
            ])?;
            menu.append(&message)?;
            let window = Submenu::new("Window", true);
            window.append_items(&[
                &PredefinedMenuItem::minimize(None),
                &PredefinedMenuItem::maximize(None),
            ])?;
            menu.append(&window)?;
            #[cfg(target_os = "macos")]
            {
                window.set_as_windows_menu_for_nsapp();
                menu.init_for_nsapp();
            }
            #[cfg(target_os = "windows")]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let RawWindowHandle::Win32(handle) = _cc.window_handle()?.as_raw() {
                    // SAFETY: eframe owns a live Win32 window on this thread. Menu outlives attachment.
                    unsafe {
                        menu.init_for_hwnd(handle.hwnd.get() as _)?;
                    }
                } else {
                    return Err("Expected a Win32 window".into());
                }
            }
            Ok(Self {
                _menu: menu,
                read,
                star,
                move_folder,
                reply,
                reply_all,
                forward,
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        Ok(Self)
    }
}
pub fn next_command() -> Option<String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        muda::MenuEvent::receiver()
            .try_recv()
            .ok()
            .map(|event| event.id.0)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}
