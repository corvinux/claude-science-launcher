use eframe::egui;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    Connect,
    OpenClaudeScience,
    Disconnect,
    Settings,
    About,
    Quit,
}

pub struct TrayHandle {
    /// Kept alive for as long as the tray icon should be shown.
    pub icon: TrayIcon,
    pub events: Receiver<TrayCommand>,
    state: RefCell<TrayState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrayState {
    connected: bool,
    connecting: bool,
    target: String,
}

pub fn create(ctx: &egui::Context, target: &str) -> anyhow::Result<TrayHandle> {
    let (tx, rx) = mpsc::channel();

    install_tray_event_handler(tx.clone(), ctx.clone());
    install_menu_event_handler(tx, ctx.clone());

    let icon = Icon::from_rgba(flask_icon(), 32, 32)
        .map_err(|err| anyhow::anyhow!("failed to create tray icon: {err}"))?;

    let builder = TrayIconBuilder::new()
        .with_id(crate::APP_ID)
        .with_guid(0x5343_4c41_554e_4348_4552_0000_0000_0001u128);
    // macOS draws menu-bar icons as templates so they follow the light/dark menu bar.
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);

    let tray_icon = builder
        .with_tooltip("Claude Science Launcher")
        .with_menu(Box::new(build_menu(false, false, target)))
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .build()
        .map_err(|err| anyhow::anyhow!("failed to create system tray icon: {err}"))?;

    Ok(TrayHandle {
        icon: tray_icon,
        events: rx,
        state: RefCell::new(TrayState {
            connected: false,
            connecting: false,
            target: target.to_owned(),
        }),
    })
}

impl TrayHandle {
    pub fn update_state(&self, connected: bool, connecting: bool, target: &str) {
        let mut state = self.state.borrow_mut();
        let new_state = TrayState {
            connected,
            connecting,
            target: target.to_owned(),
        };
        if *state == new_state {
            return;
        }
        self.icon
            .set_menu(Some(Box::new(build_menu(connected, connecting, target))));
        *state = new_state;
    }
}

fn build_menu(connected: bool, connecting: bool, target: &str) -> Menu {
    let menu = Menu::new();
    let status = MenuItem::with_id(
        "status",
        if connected {
            "● Connected"
        } else if connecting {
            "◌ Connecting…"
        } else {
            "○ Disconnected"
        },
        false,
        None,
    );
    let target_item = MenuItem::with_id("target", target, false, None);
    let show = MenuItem::with_id("show", "Show Launcher", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "Quit", true, None);

    let _ = menu.append(&status);
    let _ = menu.append(&target_item);
    let _ = menu.append(&PredefinedMenuItem::separator());

    if connected {
        let open = MenuItem::with_id("open", "Open Claude Science", true, None);
        let disconnect = MenuItem::with_id("disconnect", "Disconnect", true, None);
        let _ = menu.append(&open);
        let _ = menu.append(&show);
        let _ = menu.append(&disconnect);
    } else if connecting {
        let _ = menu.append(&show);
    } else {
        let connect = MenuItem::with_id("connect", "Connect", true, None);
        let _ = menu.append(&connect);
        let _ = menu.append(&show);
    }

    let _ = menu.append(&separator);
    let settings = MenuItem::with_id("settings", "Settings", true, None);
    let about = MenuItem::with_id("about", "About", true, None);
    let _ = menu.append(&settings);
    let _ = menu.append(&about);
    let _ = menu.append(&quit);

    menu
}

fn install_tray_event_handler(tx: Sender<TrayCommand>, ctx: egui::Context) {
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tx.send(TrayCommand::Show);
            ctx.request_repaint();
        }
    }));
}

fn install_menu_event_handler(tx: Sender<TrayCommand>, ctx: egui::Context) {
    // muda 0.22 takes a shared handler; the previously installed one is not needed.
    let _previous = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let command = match event.id().0.as_str() {
            "show" => TrayCommand::Show,
            "connect" => TrayCommand::Connect,
            "open" => TrayCommand::OpenClaudeScience,
            "disconnect" => TrayCommand::Disconnect,
            "settings" => TrayCommand::Settings,
            "about" => TrayCommand::About,
            "quit" => TrayCommand::Quit,
            _ => return,
        };
        let _ = tx.send(command);
        ctx.request_repaint();
    })));
}

fn flask_icon() -> Vec<u8> {
    const N: i32 = 32;
    let mut pixels = vec![[0u8; 4]; (N * N) as usize];

    let set = |pixels: &mut Vec<[u8; 4]>, x: i32, y: i32, rgba: [u8; 4]| {
        if (0..N).contains(&x) && (0..N).contains(&y) {
            let index =
                usize::try_from(y * N + x).expect("index is non-negative inside the bounds");
            pixels[index] = rgba;
        }
    };

    let fg = [230, 236, 244, 255];
    let accent = [68, 142, 255, 255];

    for y in 5..12 {
        for dx in -1..=1 {
            set(&mut pixels, 14 + dx, y, fg);
        }
        for dx in -1..=1 {
            set(&mut pixels, 17 + dx, y, fg);
        }
    }

    for x in 13..20 {
        set(&mut pixels, x, 4, fg);
        set(&mut pixels, x, 5, fg);
    }
    for y in 11..14 {
        for x in 10..23 {
            set(&mut pixels, x, y, fg);
        }
    }
    for x in 9..24 {
        set(&mut pixels, x, 14, fg);
        set(&mut pixels, x, 22, fg);
    }
    for y in 15..22 {
        set(&mut pixels, 9, y, fg);
        set(&mut pixels, 23, y, fg);
        set(&mut pixels, 10, y, [0, 0, 0, 0]);
        set(&mut pixels, 22, y, [0, 0, 0, 0]);
    }
    for y in 22..25 {
        for x in 11..22 {
            set(&mut pixels, x, y, fg);
        }
    }

    for y in 18..22 {
        for x in 11..22 {
            set(&mut pixels, x, y, accent);
        }
    }
    for x in 12..21 {
        set(&mut pixels, x, 17, accent);
    }

    pixels.into_iter().flatten().collect()
}
