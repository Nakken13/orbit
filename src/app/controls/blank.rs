//! What a panel shows when it has no content.

use eframe::egui::{Color32, Frame, Margin, RichText, Sense, Ui, Vec2};

use super::Button;
use crate::icons::{self, Icon};
use crate::theme::{self, icon, space};

/// What a panel shows instead of its content, in one form for all of them. Nothing moves in it: an
/// animation would draw frames for as long as the panel is open.
pub struct Blank<'a> {
    sign: Option<(Icon, Color32)>,
    words: &'a str,
    ink: Color32,
    button: Option<&'a str>,
}

impl<'a> Blank<'a> {
    /// There is nothing yet.
    pub fn empty(words: &'a str) -> Self {
        Self { sign: None, words, ink: theme::SECONDARY, button: None }
    }

    pub fn loading(words: &'a str) -> Self {
        Self { sign: Some((Icon::Clock, theme::SECONDARY)), ..Self::empty(words) }
    }

    /// It failed, for this reason.
    pub fn error(words: &'a str) -> Self {
        Self { sign: Some((Icon::Alert, theme::ERROR)), ink: theme::TEXT, ..Self::empty(words) }
    }

    /// It cannot be there, for this reason, and nothing went wrong.
    pub fn unavailable(words: &'a str) -> Self {
        Self { sign: Some((Icon::Unknown, theme::SECONDARY)), ..Self::empty(words) }
    }

    /// The one thing to do about it.
    pub fn button(self, label: &'a str) -> Self {
        Self { button: Some(label), ..self }
    }

    /// Returns whether the button was pressed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let content = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = space::S;
            if let Some((sign, color)) = self.sign {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(icon::BAR), Sense::hover());
                icons::draw(ui.painter(), sign, r, color);
            }
            ui.label(RichText::new(self.words).color(self.ink));
            self.button.is_some_and(|label| Button::new(label).show(ui).clicked())
        };
        let room = Frame::new().inner_margin(Margin::symmetric(0, space::S as i8));
        room.show(ui, |ui| ui.vertical_centered(content).inner).inner
    }
}
