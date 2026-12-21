use gtk::{gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::Cell, fs, path::Path, rc::Rc};

const PLAYER: &str = "org.bluez.MediaPlayer1";
const PLAY: &str = "[ > ]";
const PAUSE: &str = "[||]";

fn player(bluez: &gio::DBusObjectManagerClient) -> Option<gio::DBusProxy> {
    bluez.objects().iter().find_map(|object| {
        let interface = DBusObjectExt::interface(object, PLAYER)?;
        Some(interface.downcast().unwrap())
    })
}

fn playing(player: &gio::DBusProxy) -> bool {
    player
        .cached_property("Status")
        .as_ref()
        .and_then(|status| status.str())
        == Some("playing")
}

fn setting(player: &gio::DBusProxy, key: &str) -> Option<String> {
    player.cached_property(key)?.get()
}

fn update_time(player: &gio::DBusProxy, label: &gtk::Label) {
    let track = player.cached_property("Track");
    let duration = glib::VariantDict::new(track.as_ref())
        .lookup::<u32>("Duration")
        .unwrap()
        .unwrap_or(0);
    if duration == 0 {
        label.set_label("--:--");
        return;
    }
    let label = label.clone();
    player.call(
        "org.freedesktop.DBus.Properties.Get",
        Some(&(PLAYER, "Position").to_variant()),
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
        move |result| {
            let reply = match result {
                Ok(reply) => reply,
                Err(error) => {
                    eprintln!("Position: {error}");
                    label.set_label("--:--");
                    return;
                }
            };
            let position = reply
                .child_get::<glib::Variant>(0)
                .get::<u32>()
                .unwrap()
                .min(duration);
            let elapsed = (u64::from(position) * 22 / u64::from(duration)) as usize;
            let clock = |ms: u32| format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60);
            label.set_label(&format!(
                "{}  {}{}  {}",
                clock(position),
                "━".repeat(elapsed),
                "─".repeat(22 - elapsed),
                clock(duration)
            ));
        },
    );
}

fn enable_drag(window: &gtk::ApplicationWindow, directory: &Path) {
    let file = directory.join("position");
    let center = Rc::new(Cell::new(None));
    if file.exists() {
        let saved = fs::read_to_string(&file).unwrap();
        let (horizontal, bottom) = saved.split_once(' ').unwrap();
        center.set(Some(horizontal.parse::<i32>().unwrap()));
        window.set_margin(Edge::Bottom, bottom.parse().unwrap());
    }

    let position = center.clone();
    window.connect_realize(move |window| {
        let surface = window.surface().unwrap();
        let window = window.clone();
        let position = position.clone();
        surface.connect_layout(move |surface, width, height| {
            let Some(horizontal) = position.get() else {
                return;
            };
            let Some(monitor) = surface.display().monitor_at_surface(surface) else {
                return;
            };
            let screen = monitor.geometry();
            window.set_anchor(Edge::Left, true);
            window.set_margin(
                Edge::Left,
                (horizontal - width / 2).clamp(0, (screen.width() - width).max(0)),
            );
            window.set_margin(
                Edge::Bottom,
                window
                    .margin(Edge::Bottom)
                    .min((screen.height() - height - 24).max(0)),
            );
        });
    });

    window.set_cursor_from_name(Some("move"));
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let start = Rc::new(Cell::new((0, 0)));
    let origin = start.clone();
    let overlay = window.clone();
    let position = center.clone();
    drag.connect_drag_begin(move |_, _, _| {
        let surface = overlay.surface().unwrap();
        let screen = surface
            .display()
            .monitor_at_surface(&surface)
            .unwrap()
            .geometry();
        origin.set((
            position.get().unwrap_or(screen.width() / 2),
            overlay.margin(Edge::Bottom),
        ));
    });
    let overlay = window.clone();
    let position = center.clone();
    drag.connect_drag_update(move |drag, dx, dy| {
        if dx.abs() < 3.0 && dy.abs() < 3.0 {
            return;
        }
        drag.set_state(gtk::EventSequenceState::Claimed);
        let surface = overlay.surface().unwrap();
        let screen = surface
            .display()
            .monitor_at_surface(&surface)
            .unwrap()
            .geometry();
        let half = overlay.width() / 2;
        let (horizontal, initial_bottom) = start.get();
        let left = (horizontal - half + dx.round() as i32)
            .clamp(0, (screen.width() - overlay.width()).max(0));
        let bottom = (initial_bottom - dy.round() as i32)
            .clamp(0, (screen.height() - overlay.height() - 24).max(0));
        position.set(Some(left + half));
        overlay.set_anchor(Edge::Left, true);
        overlay.set_margin(Edge::Left, left);
        overlay.set_margin(Edge::Bottom, bottom);
    });
    let overlay = window.clone();
    drag.connect_drag_end(move |_, _, _| {
        if let Some(horizontal) = center.get() {
            fs::write(
                &file,
                format!("{horizontal} {}", overlay.margin(Edge::Bottom)),
            )
            .unwrap();
        }
    });
    window.add_controller(drag);
}

fn activate(app: &gtk::Application) {
    if !app.windows().is_empty() {
        app.quit();
        return;
    }

    let bluez = gio::DBusObjectManagerClient::for_bus_sync(
        gio::BusType::System,
        gio::DBusObjectManagerClientFlags::NONE,
        "org.bluez",
        "/",
        gio::Cancellable::NONE,
    )
    .expect("Cannot connect to BlueZ");

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .resizable(false)
        .build();
    window.init_layer_shell();
    window.set_namespace(Some("blueplayer"));
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 44);

    let css = gtk::CssProvider::new();
    css.load_from_data(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(&window),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let lyric = gtk::Label::builder()
        .max_width_chars(46)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .justify(gtk::Justification::Center)
        .build();
    lyric.add_css_class("lyric");
    let directory = glib::user_data_dir().join("blueplayer");
    fs::create_dir_all(&directory).unwrap();
    enable_drag(&window, &directory);

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    panel.add_css_class("panel");
    panel.set_visible(false);
    let history_file = directory.join("history.txt");
    let history = gtk::Label::new(None);
    history.add_css_class("history");
    history.set_visible(false);
    if history_file.exists() {
        history.set_label(&fs::read_to_string(&history_file).unwrap());
    }
    let song = gtk::Label::new(None);
    song.add_css_class("song");
    for label in [&history, &song] {
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(42);
        panel.append(label);
    }
    let info = gtk::Label::new(None);
    let time = gtk::Label::new(None);
    time.add_css_class("time");
    panel.append(&info);
    panel.append(&time);
    let options = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    options.set_halign(gtk::Align::Center);
    panel.append(&options);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    controls.set_halign(gtk::Align::Center);
    panel.append(&controls);
    content.append(&panel);
    content.append(&lyric);
    window.set_child(Some(&content));

    let previous = gtk::Button::with_label("[|<]");
    let toggle = gtk::Button::with_label(PLAY);
    let next = gtk::Button::with_label("[>|]");
    let repeat = gtk::Button::new();
    let shuffle = gtk::Button::new();
    let recent = gtk::Button::with_label("[历史]");
    let list = history.clone();
    recent.connect_clicked(move |_| list.set_visible(!list.is_visible()));
    for button in [&previous, &toggle, &next, &repeat, &shuffle, &recent] {
        button.set_focusable(false);
        button.set_cursor_from_name(Some("pointer"));
    }
    for button in [&repeat, &shuffle, &recent] {
        button.add_css_class("mode");
        options.append(button);
    }
    for button in [&previous, &toggle, &next] {
        controls.append(button);
    }
    let error = gtk::Label::new(None);
    error.add_css_class("error");
    error.set_visible(false);
    panel.prepend(&error);
    for (button, action) in [
        (&previous, "Previous"),
        (&toggle, "PlayPause"),
        (&next, "Next"),
        (&repeat, "Repeat"),
        (&shuffle, "Shuffle"),
    ] {
        let bluez = bluez.clone();
        let message = error.clone();
        button.connect_clicked(move |button| {
            let player = player(&bluez).expect("No Bluetooth player");
            let before = (setting(&player, "Repeat"), setting(&player, "Shuffle"));
            let (method, parameters) = match action {
                "Repeat" | "Shuffle" => {
                    let value = match (action, setting(&player, action).as_deref()) {
                        (_, Some("off")) => "alltracks",
                        ("Repeat", Some("alltracks")) => "singletrack",
                        _ => "off",
                    };
                    (
                        "org.freedesktop.DBus.Properties.Set",
                        Some((PLAYER, action, value.to_variant()).to_variant()),
                    )
                }
                "PlayPause" if playing(&player) => ("Pause", None),
                "PlayPause" => ("Play", None),
                other => (other, None),
            };
            message.set_visible(false);
            let mode = matches!(action, "Repeat" | "Shuffle");
            if mode {
                button.set_sensitive(false);
                message.set_label("等待蓝牙确认…");
                message.set_visible(true);
            }
            let button = button.clone();
            let message = message.clone();
            let source = player.clone();
            player.call(
                method,
                parameters.as_ref(),
                gio::DBusCallFlags::NONE,
                4000,
                gio::Cancellable::NONE,
                move |result| {
                    if !mode {
                        if let Err(error) = result {
                            eprintln!("{action}: {error}");
                            message.set_label(&format!("{action} 失败"));
                            message.set_visible(true);
                        }
                        return;
                    }
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(400),
                        move || {
                            button.set_sensitive(true);
                            let after = (setting(&source, "Repeat"), setting(&source, "Shuffle"));
                            message.set_visible(before == after);
                            if before == after {
                                if let Err(error) = result {
                                    eprintln!("{action}: {error}");
                                }
                                message.set_label(if action == "Repeat" {
                                    "未确认循环模式变更"
                                } else {
                                    "未确认随机模式变更"
                                });
                            }
                        },
                    );
                },
            );
        });
    }

    let timer = Cell::new(None::<glib::SourceId>);
    let manager = bluez.clone();
    let clock = time.clone();
    panel.connect_visible_notify(move |panel| {
        if !panel.is_visible() {
            timer.take().unwrap().remove();
            return;
        }
        let manager = manager.clone();
        let clock = clock.clone();
        timer.set(Some(glib::timeout_add_seconds_local(1, move || {
            if let Some(player) = player(&manager).filter(playing) {
                update_time(&player, &clock);
            }
            glib::ControlFlow::Continue
        })));
    });

    let motion = gtk::EventControllerMotion::new();
    let pointer = motion.clone();
    let refresh = move |bluez: &gio::DBusObjectManagerClient| {
        let Some(player) = player(bluez) else {
            lyric.set_label("未连接蓝牙播放器");
            panel.set_visible(false);
            return;
        };
        let active = playing(&player);
        panel.set_visible(!active || pointer.contains_pointer());
        toggle.set_label(if active { PAUSE } else { PLAY });
        let track = player.cached_property("Track");
        let track = glib::VariantDict::new(track.as_ref());
        let title = track.lookup::<String>("Title").unwrap();
        lyric.set_label(title.as_deref().unwrap_or("Blueplayer"));
        let artist = track
            .lookup::<String>("Artist")
            .unwrap()
            .unwrap_or_default();
        let name = match artist.split_once('-') {
            Some((name, artist)) => format!("{name} · {artist}"),
            None => format!("{} · {artist}", title.as_deref().unwrap_or("Blueplayer")),
        }
        .replace(['\n', '\r'], " ");
        song.set_label(&name);
        if active && !artist.is_empty() && history.label().lines().next() != Some(&name) {
            let entries = history.label();
            let recent = std::iter::once(name.as_str())
                .chain(entries.lines())
                .take(6)
                .collect::<Vec<_>>()
                .join("\n");
            fs::write(&history_file, &recent).unwrap();
            history.set_label(&recent);
        }
        if !panel.is_visible() {
            return;
        }
        let number = track.lookup::<u32>("TrackNumber").unwrap();
        let total = track.lookup::<u32>("NumberOfTracks").unwrap();
        let mut details = Vec::new();
        if let (Some(number), Some(total)) = (number, total) {
            details.push(format!("{number}/{total}"));
        }
        let device = player.cached_property("Device").unwrap();
        if let Some(battery) =
            DBusObjectManagerExt::interface(bluez, device.str().unwrap(), "org.bluez.Battery1")
        {
            let battery = battery.downcast::<gio::DBusProxy>().unwrap();
            let percent = battery
                .cached_property("Percentage")
                .unwrap()
                .get::<u8>()
                .unwrap();
            details.push(format!("手机 {percent}%"));
        }
        info.set_label(&details.join("    "));
        info.set_visible(!details.is_empty());
        for (button, key) in [(&repeat, "Repeat"), (&shuffle, "Shuffle")] {
            let state = setting(&player, key);
            button.set_visible(state.is_some());
            button.set_label(match (key, state.as_deref()) {
                ("Repeat", Some("off")) => "[循环:关]",
                ("Repeat", Some("singletrack")) => "[循环:单曲]",
                ("Repeat", _) => "[循环:列表]",
                ("Shuffle", Some("off")) => "[随机:关]",
                _ => "[随机:开]",
            });
        }
        update_time(&player, &time);
    };
    refresh(&bluez);
    let hover = refresh.clone();
    let manager = bluez.clone();
    motion.connect_contains_pointer_notify(move |_| hover(&manager));
    content.add_controller(motion);
    let added = refresh.clone();
    bluez.connect_object_added(move |bluez, _| added(bluez));
    let removed = refresh.clone();
    bluez.connect_object_removed(move |bluez, _| removed(bluez));
    bluez.connect_local("interface-proxy-properties-changed", false, move |args| {
        let proxy = args[2].get::<gio::DBusProxy>().unwrap();
        let changed = glib::VariantDict::new(Some(&args[3].get().unwrap()));
        if changed.contains("Repeat") || changed.contains("Shuffle") {
            error.set_visible(false);
        }
        if proxy.interface_name() == "org.bluez.Battery1"
            || (proxy.interface_name() == PLAYER
                && ["Track", "Status", "Repeat", "Shuffle"]
                    .iter()
                    .any(|key| changed.contains(key)))
        {
            refresh(&args[0].get().unwrap());
        }
        None
    });
    window.set_visible(true);
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("io.github.Shyliuli.Blueplayer")
        .build();
    app.connect_activate(activate);
    app.run()
}
