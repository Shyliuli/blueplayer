use gtk::{gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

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
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    controls.set_halign(gtk::Align::Center);
    controls.set_visible(false);
    content.append(&controls);
    content.append(&lyric);
    window.set_child(Some(&content));

    let previous = gtk::Button::with_label("[|<]");
    let toggle = gtk::Button::with_label(PLAY);
    let next = gtk::Button::with_label("[>|]");
    for (button, action) in [
        (&previous, "Previous"),
        (&toggle, "PlayPause"),
        (&next, "Next"),
    ] {
        button.set_focusable(false);
        button.set_cursor_from_name(Some("pointer"));
        controls.append(button);
        let bluez = bluez.clone();
        button.connect_clicked(move |_| {
            let player = player(&bluez).expect("No Bluetooth player");
            let method = match action {
                "PlayPause" if playing(&player) => "Pause",
                "PlayPause" => "Play",
                other => other,
            };
            player.call(
                method,
                None,
                gio::DBusCallFlags::NONE,
                -1,
                gio::Cancellable::NONE,
                move |result| {
                    if let Err(error) = result {
                        eprintln!("{method}: {error}");
                    }
                },
            );
        });
    }

    let motion = gtk::EventControllerMotion::new();
    let pointer = motion.clone();
    let refresh = move |bluez: &gio::DBusObjectManagerClient| {
        let Some(player) = player(bluez) else {
            lyric.set_label("未连接蓝牙播放器");
            controls.set_visible(false);
            return;
        };
        let active = playing(&player);
        controls.set_visible(!active || pointer.contains_pointer());
        toggle.set_label(if active { PAUSE } else { PLAY });
        let track = player.cached_property("Track");
        let title = glib::VariantDict::new(track.as_ref())
            .lookup::<String>("Title")
            .unwrap();
        lyric.set_label(title.as_deref().unwrap_or("Blueplayer"));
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
        if proxy.interface_name() != PLAYER {
            return None;
        }
        let changed = glib::VariantDict::new(Some(&args[3].get().unwrap()));
        if changed.contains("Track") || changed.contains("Status") {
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
