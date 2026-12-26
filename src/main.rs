use bevy::prelude::AppExit;
use vpb::opening;

fn main() -> AppExit {
    let mut app = vpb::app();
    opening::full_screen(&mut app);
    app.add_plugins(opening::plugin).run()
}
