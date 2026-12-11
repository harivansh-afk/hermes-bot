fn main() {
    let px = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .expect("usage: dock_icon <pixels>");
    print!("{}", hermes_avatar::DockIcon::default().svg(px));
}
