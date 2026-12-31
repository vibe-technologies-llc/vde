use vde_color::Primaries;
use vde_input::openable;
use vde_kms::{Card, Connector, cards};
use vde_pace::Refresh;
use vde_seat::{Permission, Seat};
use vde_vk::{Adapter, Instance, Priority, Standing};

use crate::{
    error::{Error, Result},
    screen::{Colours, Screen, best_mode},
};

pub fn report() -> Result<()> {
    let permission = Permission::taken_up();

    let checks = [seat(), adapters(), screens()];

    input();
    priority(&permission);

    match checks.iter().filter(|passed| !**passed).count() {
        0 => Ok(()),
        failed => Err(Error::CannotRunHere { failed }),
    }
}

fn seat() -> bool {
    match Seat::current() {
        Ok(seat) => {
            println!("seat      {} (session {})", seat.name, seat.session);
            true
        }

        Err(error) => {
            println!("seat      {error}");
            false
        }
    }
}

fn adapters() -> bool {
    let opened = Instance::open().and_then(|instance| Ok((instance.adapters()?, instance)));
    let (found, instance) = match opened {
        Ok(opened) => opened,

        Err(error) => {
            println!("adapter   {error}");
            return false;
        }
    };

    for adapter in &found {
        println!(
            "adapter   {} ({:?}, {})",
            adapter.name, adapter.kind, adapter.version
        );

        for missing in &adapter.missing {
            println!("          lacks {missing}");
        }

        if adapter.can_draw_the_desktop() {
            queue_of(&instance, adapter);
        }
    }

    found.iter().any(Adapter::can_draw_the_desktop)
}

fn queue_of(instance: &Instance, adapter: &Adapter) {
    match instance.device(adapter, Priority::High) {
        Ok(device) => println!("          {}", told_of(device.standing())),
        Err(error) => println!("          {error}"),
    }
}

const fn told_of(standing: Standing) -> &'static str {
    match standing {
        Standing::High => "screens are drawn before the work of other programs",
        Standing::Ordinary => "screens are drawn in turn with other programs",
        Standing::NotPermitted => "screens are drawn in turn: a high priority is not permitted",
        Standing::Refused => "screens are drawn in turn: the driver refuses a high priority",
        Standing::NotOffered => "screens are drawn in turn: the driver offers no priority",
    }
}

fn priority(permission: &vde_seat::Result<Option<Permission>>) {
    match permission {
        Ok(Some(_)) => {
            return println!("priority  the compositor is permitted to go first by itself");
        }

        Ok(None) => {}
        Err(error) => println!("priority  {error}"),
    }

    match vde_seat::nicest_offered() {
        Ok(nicest) => println!("priority  RealtimeKit answers, down to nice {nicest}"),
        Err(error) => println!("priority  {error}"),
    }
}

fn screens() -> bool {
    match connectors() {
        Ok(connectors) => {
            for connector in connectors.iter().filter(|found| found.is_connected) {
                let shown = best_mode(&connector.modes, None, &[])
                    .and_then(|at| Screen::on(connector, connector.modes[at]));

                match shown {
                    Some(screen) => describe(&connector.name, &screen),
                    None => println!("screen    {} without a mode", connector.name),
                }
            }

            connectors.iter().any(|found| found.is_connected)
        }

        Err(error) => {
            println!("screen    {error}");
            false
        }
    }
}

fn describe(connector: &str, screen: &Screen) {
    let Screen {
        model,
        mode,
        refresh,
        colours,
        hdr,
        scale,
        bits_of_a_colour,
    } = screen;
    let model = model.as_deref().unwrap_or("unnamed");

    println!(
        "screen    {connector} {model} {}x{}, scale {}",
        mode.width,
        mode.height,
        scale.factor()
    );

    match refresh {
        Refresh::Fixed { period } => println!("          every {period:.2?}"),

        Refresh::Variable { shortest, longest } => {
            println!("          variable, every {shortest:.2?} to {longest:.2?}");
        }
    }

    match colours {
        Colours::Told(display) => {
            let Primaries {
                red, green, blue, ..
            } = display.primaries;

            println!(
                "          red {:.3} {:.3}, green {:.3} {:.3}, blue {:.3} {:.3}, {:?}",
                red.x, red.y, green.x, green.y, blue.x, blue.y, display.transfer
            );
        }

        Colours::Assumed(why) => println!("          taken for sRGB: {why:?}"),
    }

    if let Some(correction) = colours.display().correction() {
        for [red, green, blue] in correction.0 {
            println!("          {red:8.4} {green:8.4} {blue:8.4}");
        }
    }

    println!("          takes {bits_of_a_colour} bits a colour");

    if let Some(hdr) = hdr.filter(|hdr| hdr.takes_pq) {
        match hdr.most_nits {
            Some(most) => println!("          HDR up to {most:.0} nits"),
            None => println!("          HDR"),
        }
    }
}

fn connectors() -> vde_kms::Result<Vec<Connector>> {
    let mut found = Vec::new();

    for path in cards()? {
        found.extend(Card::open(&path)?.connectors()?);
    }

    Ok(found)
}

fn input() {
    for found in openable() {
        println!("input     {} ({:?})", found.name, found.kind);
    }
}
