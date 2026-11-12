use std::sync::mpsc::Sender;

use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, Orientation, ToolTip};

use crate::icon;

pub struct DimTray {
    pub level: u8,
    pub step: u8,
    pub min: u8,
    pub invert: bool,
    pub backends: Vec<String>,
    pub tx: Sender<u8>,
    /// Level to return to when left-click toggles back from 100 %.
    pub restore: u8,
}

impl DimTray {
    fn set_level(&mut self, level: i32) {
        let level = level.clamp(i32::from(self.min), 100) as u8;
        if level != self.level {
            self.level = level;
            // The worker coalesces bursts, so sending every step is fine.
            let _ = self.tx.send(level);
        }
    }

    fn preset(&self, percent: u8) -> MenuItem<Self> {
        let percent = percent.max(self.min);
        StandardItem {
            label: format!("{percent} %"),
            icon_name: if percent == self.level { "object-select-symbolic".into() } else { String::new() },
            activate: Box::new(move |t: &mut Self| t.set_level(percent.into())),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for DimTray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }

    fn title(&self) -> String {
        format!("WayDimmer – {} %", self.level)
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        icon::render(self.level, &[16, 22, 24, 32, 48, 64])
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: format!("Helligkeit: {} %", self.level),
            description: format!(
                "Mausrad: heller/dunkler · Klick: 100 % ↔ {} %\n{}",
                self.restore,
                self.backends.join("\n")
            ),
            ..Default::default()
        }
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        if orientation != Orientation::Vertical || delta == 0 {
            return;
        }
        log::debug!("scroll delta={delta}");
        // waybar & most GTK hosts send negative deltas for "wheel up".
        let up = (delta < 0) != self.invert;
        let step = i32::from(self.step);
        self.set_level(i32::from(self.level) + if up { step } else { -step });
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if self.level < 100 {
            self.restore = self.level;
            self.set_level(100);
        } else {
            self.set_level(self.restore.into());
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem {
                label: format!("Helligkeit: {} %", self.level),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        items.extend([100, 75, 50, 25, 0].into_iter().map(|p| self.preset(p)));
        items.push(MenuItem::Separator);
        items.extend(self.backends.iter().map(|b| {
            StandardItem { label: b.replace('_', "__"), enabled: false, ..Default::default() }.into()
        }));
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Beenden".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}
