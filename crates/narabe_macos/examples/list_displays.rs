//! Lists the displays of the Mac and their brightness. The example changes
//! nothing.

use std::collections::BTreeMap;

use narabe_core::{SizeRange, complete_names, labels};
use narabe_macos::{BrightnessControl, Error, displays};

fn main() -> Result<(), Error> {
    let mut displays = displays()?;
    complete_names(&mut displays, &BTreeMap::new());
    for (display, label) in displays.iter().zip(labels(&displays)) {
        let placement = &display.placement;
        let mode = placement.mode;
        println!("{label}");
        println!("  identifier: {} ({})", display.id, display.key.0);
        println!(
            "  main: {}, built-in: {}, mirrors: {:?}",
            display.is_main(),
            display.is_builtin,
            placement.mirrors
        );
        println!("  panel: {:?}", display.physical_size);
        println!(
            "  desktop: {} at {} (sharp: {}), position ({}, {})",
            mode.size,
            mode.refresh_rate,
            mode.size.is_sharp(),
            placement.origin.x,
            placement.origin.y
        );
        println!(
            "  millimeters per point: {:?}",
            display.millimeters_per_point(mode.size)
        );
        let sizes = display.sizes(SizeRange::Recommended);
        let sizes: Vec<_> = sizes.iter().map(ToString::to_string).collect();
        println!(
            "  recommended sizes: {} (of {} sizes and {} modes)",
            sizes.join(", "),
            display.sizes(SizeRange::All).len(),
            display.modes.len()
        );
        let mut brightness = BrightnessControl::new(display);
        println!("  brightness: {:?} with {brightness:?}", brightness.level());
    }
    Ok(())
}
