# Virtual Paper Boy

Deliver newspapers by pedalling a smart trainer, in the spirit of the arcade
game Paperboy. The faster you pedal, and the higher the gear, the faster the
bike goes and the harder the trainer gets. Zwift workouts can become hills.

![Riding](docs/ride.png)

![Riding at night, with a dog behind](docs/night.png)

## Running it

You need [Rust](https://rustup.rs/). On Linux, also install the libraries Bevy
and Bluetooth use. On Debian and Ubuntu:

```sh
sudo apt install pkg-config libasound2-dev libudev-dev libdbus-1-dev libwayland-dev libxkbcommon-dev
```

Then:

```sh
cargo run
```

The game fills the whole screen. Choose **Quit** in the menu to leave it.
**Credits** lists all the libraries it uses and their licences. After changing
`Cargo.lock`, update that list and the full texts with `scripts/licenses.py`.

The first build takes a while. Plain `cargo run` is already optimised enough to
play. Add `--release` for a build to keep.

## Trainer and sensors

Choose **Trainer and sensors** in the menu, pick what to connect (trainer,
power, cadence, heart rate or Zwift Ride) and then one of the devices found for it. Pedal a
few turns or put on the strap to wake a sensor up.

- **Trainers** need the standard Fitness Machine Service (FTMS), over Bluetooth
  or over WiFi with Wahoo's Direct Connect protocol. A trainer reachable both
  ways is listed twice.
- **Power, cadence and heart rate** sensors use the standard Bluetooth services.
  Without separate sensors, power and cadence come from the trainer.
- Most trainers accept one app at a time, so close other training apps first.
- The game remembers what you chose and connects to it again the next time. The
  main menu shows how many of them are connected, and it keeps searching for the
  rest, also while you ride. Choose **Forget it** for one you no longer use.

**Trainer mode** in the menu decides how the trainer feels:

- **Hills and gears**: the game works out what the road would demand at your
  cadence, gear and hill, and sets that, between 25 and 600 W.
- **ERG, steady power**: the trainer holds the workout's power, whatever your
  cadence. Where no workout decides it, it holds the **ERG power** from the menu.
  The shifters change it, 5 % at a time, up to half as much again. The speed comes from the power
  and the hill, and pedalling faster than you usually do gives some extra.

**Trainer resistance** scales the load, but not the ERG power from the menu.

### Zwift Ride

The buttons of a Zwift Ride's handlebars can steer the game and its menus. Press
one to wake it up, and choose it for **Zwift Ride** under **Trainer and
sensors**. That screen shows the names of the buttons you press.

Close Zwift first, as it takes one program at a time. With firmware 1.3 or newer,
Zwift locks the buttons for other programs until the Ride has been used in Zwift,
which is said to last for about a day.

Without a trainer or sensor, you can play with the keyboard or a controller.

## Hills from Zwift workouts

Without a workout the road is flat. Choose **Hills** in the menu to pick a Zwift
workout file (`.zwo`) and set your FTP. Hard parts become uphills, easy parts
downhills, and an easy endurance pace is flat. There is a workout to try in
[examples/hills.zwo](examples/hills.zwo).

- Hills make the trainer harder or easier, like the gears do. Shift down on the
  way up and up on the way down, until your power matches the target shown.
- Each hill is as long as it takes to ride at the target. If you ride slower or
  faster than that, its time changes.
- **Interval left** counts down to the next change in the workout. It is the time at
  the target, so it goes slower if you do.
- The workout is spread over the seven days, so a long one gives longer streets.
- A dog that chases you takes you off the target. **Dogs during the workout** in
  the same menu turns them off.
- A crash costs points instead of a life, so that you can always finish.
- The hills look steeper than the percentages say, to be easy to see.

**Recent workouts** in the same menu lists the latest ones.

Your workouts, FTP, trainer mode, ERG power, trainer resistance, light, trainer and
sensors are remembered between games, in `vpb/settings.txt` in your configuration
folder (`~/.config` on Linux).

## Day and night

**Light** in the menu switches between day and night. By day, a zeppelin
passes now and then. At night the street lamps
and headlights are lit, and customers have a light by the door. Reaching
the goal at night is celebrated with fireworks.

## Playing

| Key | Controller | Zwift Ride | |
|---|---|---|---|
| Left / Right (or A / D) | Left stick or D-pad | Paddles outwards, or left / right | Steer |
| Up / Down | RB / LB | Right / left shifters | Shift up / down |
| Space | A or RT | Z or the bolts | Throw a paper to the left |
| E | X | Y | Throw hard, at a window |
| Shift | LT (gradual) or B | Paddles inwards (gradual) | Brake |
| Esc or P | Start | B | Pause |
| W / S | Right stick | Up / down | Pedal faster / slower, only without a trainer or sensor |

In the menus, a controller uses the stick or D-pad, A to choose and B to go back.
So does a Zwift Ride, with the arrow buttons. The controller's names are those of an Xbox controller; on others it is the buttons in the
same places. It can be connected at any time.

- Customers have a red mat and a mailbox with a red flag. They turn blue when
  the paper has arrived. The mailbox gives 250 points and the mat 100.
- The paper keeps the bike's speed, so throw early. From the left lane it
  reaches the mat. From the right lane it falls short, and from the pavement it
  can go through the window.
- Throw hard to break a window from the road too. Somebody will be angry! It
  gives 50 points, but a customer cancels instead.
- Customers who get no paper, or a broken window, cancel. Serve everybody and
  you get new ones.
- Boxes on the road have more papers.
- A dog waits by a few of the houses, and runs after you once you have passed.
  Ride faster than the speed shown for about seven seconds, by pedalling faster
  or shifting up, and it gets tired: 200 points. Keep your usual pace, and it
  catches you, which counts as a crash.
- Some houses have a cat, which strolls around the house and minds its own
  business.
- Without a workout, crashing costs a life. There are seven days, each with more in the way.

## Development

```sh
cargo test
cargo run --example scan                 # Lists the trainers and sensors it finds
cargo run --example zwift_ride           # Shows which buttons are pressed on a Zwift Ride
cargo run --example benchmark -- 1920x1080 night   # Measures how fast the game is drawn
cargo run --example fake_trainer         # A pretend WiFi trainer with a rider
cargo run --example autoplay -- /tmp "Fake trainer" examples/hills.zwo   # Plays a day, saves screenshots; add "night" for a night, "erg" for ERG mode,
                                         # "controller" or "zwift" to use a pretend one,
                                         # "settings=<file>" to remember choices there
```

- `src/sensors/`: Bluetooth (btleplug), WiFi (`dircon.rs`) decoding, and the Zwift
  Ride (`ride.rs`). Runs on
  its own thread.
- `src/game/`: the street's rules, workouts and hills, speed and load, graphics
  and HUD.
- `src/game/view.rs` picks the resolution the street is drawn in, so that the
  computer keeps up, and `shading.rs` replaces Bevy's lighting with a quicker one.
- `src/controls.rs`: the keyboard, controllers and Zwift Ride.
- `src/menu.rs`: the menus.

## Licence

GPL-3.0-or-later. The models and sounds are CC0, by Kay Lousberg and Kenney; see
[assets/CREDITS.md](assets/CREDITS.md). The WiFi protocol was implemented from
the [unofficial specification](https://github.com/elfrances/wahoo-fitness-tnp).
How a Zwift Ride talks was learnt from
[BikeControl](https://github.com/OpenBikeControl/bikecontrol),
[RideToWoosh](https://github.com/TheInGoF/RideToWoosh) and
[zwiftControlsOnMyWhoosh](https://github.com/hermanvest/zwiftControlsOnMyWhoosh);
no code is copied from them. The lighting in `src/game/shading.wesl` partly
follows [Bevy](https://github.com/bevyengine/bevy)'s shaders, which are MIT or
Apache-2.0.

[assets/LICENSES.txt](assets/LICENSES.txt) has the full licence texts of all
libraries. Keep it, `LICENSE` and the `assets` folder with the program if you
pass on a built copy, and say where its source code is.
