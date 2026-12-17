use eframe::egui::{self, Color32, Id, Stroke};
use std::collections::HashMap;
use std::hash::Hash;

#[derive(Default, Clone)]
struct DraftMap(HashMap<Id, String>);

#[derive(Default, Clone)]
struct EyedropperState {
    active_target: Option<Id>,
    picked_result: Option<(Id, [u8; 3])>,
}

fn draft_map_id() -> Id {
    Id::new("grub_studio_hex_drafts")
}

fn eyedropper_id() -> Id {
    Id::new("grub_studio_eyedropper_state")
}

/// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (case-insensitive, leading `#` optional).
pub fn parse_hex_rgba(input: &str) -> Option<[u8; 4]> {
    let s = input.trim().trim_start_matches('#');
    match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()?;
            let g = u8::from_str_radix(&s[1..2], 16).ok()?;
            let b = u8::from_str_radix(&s[2..3], 16).ok()?;
            Some([r * 17, g * 17, b * 17, 255])
        }
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

/// Formats RGBA as `#RRGGBB` when opaque (or `allow_alpha == false`), else `#RRGGBBAA`.
pub fn format_hex_rgba(c: [u8; 4], allow_alpha: bool) -> String {
    if allow_alpha && c[3] != 255 {
        format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])
    } else {
        format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    }
}

pub fn is_eyedropper_active(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<EyedropperState>(eyedropper_id())
            .and_then(|s| s.active_target)
            .is_some()
    })
}

pub fn complete_eyedropper(ctx: &egui::Context, rgb: [u8; 3]) {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<EyedropperState>(eyedropper_id());
        if let Some(target) = state.active_target.take() {
            state.picked_result = Some((target, rgb));
        }
    });
}

pub fn cancel_eyedropper(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<EyedropperState>(eyedropper_id());
        state.active_target = None;
    });
}

fn take_picked_color(ctx: &egui::Context, id: Id) -> Option<[u8; 3]> {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<EyedropperState>(eyedropper_id());
        if let Some((target, rgb)) = state.picked_result {
            if target == id {
                state.picked_result = None;
                return Some(rgb);
            }
        }
        None
    })
}

fn is_this_eyedropper_active(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| {
        d.get_temp::<EyedropperState>(eyedropper_id())
            .and_then(|s| s.active_target)
            == Some(id)
    })
}

fn toggle_eyedropper(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<EyedropperState>(eyedropper_id());
        if state.active_target == Some(id) {
            state.active_target = None;
        } else {
            state.active_target = Some(id);
            state.picked_result = None;
        }
    });
}

/// Shared Color Picker + Hex Input (`#RGB`/`#RRGGBB`/`#RRGGBBAA`) + Eyedropper button.
/// Uses a per-`egui::Id` temporary draft buffer so typing/deleting never resets mid-edit.
pub fn color_picker_rgba(
    ui: &mut egui::Ui,
    id_salt: impl Hash,
    label: &str,
    rgba: &mut [u8; 4],
) -> bool {
    let widget_id = ui.make_persistent_id(id_salt);
    let ctx = ui.ctx().clone();
    let mut changed = false;

    if let Some([r, g, b]) = take_picked_color(&ctx, widget_id) {
        rgba[0] = r;
        rgba[1] = g;
        rgba[2] = b;
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<DraftMap>(draft_map_id())
                .0
                .remove(&widget_id);
        });
        changed = true;
    }

    ui.horizontal(|ui| {
        if !label.is_empty() {
            ui.label(label);
        }

        if ui.color_edit_button_srgba_unmultiplied(rgba).changed() {
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<DraftMap>(draft_map_id())
                    .0
                    .remove(&widget_id);
            });
            changed = true;
        }

        let mut draft = ctx.data(|d| {
            d.get_temp::<DraftMap>(draft_map_id())
                .and_then(|m| m.0.get(&widget_id).cloned())
        }).unwrap_or_else(|| format_hex_rgba(*rgba, true));

        let is_valid = parse_hex_rgba(&draft).is_some();

        let prev_stroke = ui.visuals().widgets.inactive.bg_stroke;
        let prev_active = ui.visuals().widgets.active.bg_stroke;
        if !is_valid {
            ui.visuals_mut().widgets.inactive.bg_stroke =
                Stroke::new(1.5_f32, Color32::from_rgb(248, 113, 113));
            ui.visuals_mut().widgets.active.bg_stroke =
                Stroke::new(1.5_f32, Color32::from_rgb(248, 113, 113));
        }

        let resp = ui.add(
            egui::TextEdit::singleline(&mut draft)
                .id(widget_id.with("hex_input"))
                .desired_width(82.0)
                .font(egui::TextStyle::Monospace),
        );

        ui.visuals_mut().widgets.inactive.bg_stroke = prev_stroke;
        ui.visuals_mut().widgets.active.bg_stroke = prev_active;

        if resp.changed() {
            if let Some(parsed) = parse_hex_rgba(&draft) {
                *rgba = parsed;
                changed = true;
            }
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<DraftMap>(draft_map_id())
                    .0
                    .insert(widget_id, draft.clone());
            });
        } else if resp.gained_focus() {
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<DraftMap>(draft_map_id())
                    .0
                    .insert(widget_id, draft.clone());
            });
        }

        let committed = resp.lost_focus()
            || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if committed {
            if let Some(parsed) = parse_hex_rgba(&draft) {
                *rgba = parsed;
                changed = true;
            }
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<DraftMap>(draft_map_id())
                    .0
                    .remove(&widget_id);
            });
        }

        let active = is_this_eyedropper_active(&ctx, widget_id);
        let btn = ui
            .selectable_label(active, "⌖")
            .on_hover_text("Eyedropper (Esc to cancel)");
        if btn.clicked() {
            toggle_eyedropper(&ctx, widget_id);
        }
    });

    changed
}

/// Shared Color Picker + Hex Input + Eyedropper for `#RRGGBB` string fields.
pub fn color_picker_hex_str(
    ui: &mut egui::Ui,
    id_salt: impl Hash,
    label: &str,
    hex: &mut String,
) -> bool {
    let mut rgba = parse_hex_rgba(hex).unwrap_or([255, 255, 255, 255]);
    if color_picker_rgba(ui, id_salt, label, &mut rgba) {
        *hex = format_hex_rgba(rgba, false);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hex_rgba_variants() {
        assert_eq!(parse_hex_rgba("#f0a"), Some([255, 0, 170, 255]));
        assert_eq!(parse_hex_rgba("f0a"), Some([255, 0, 170, 255]));
        assert_eq!(parse_hex_rgba("#FF00AA"), Some([255, 0, 170, 255]));
        assert_eq!(parse_hex_rgba("  #ff00aa  "), Some([255, 0, 170, 255]));
        assert_eq!(parse_hex_rgba("#FF00AA80"), Some([255, 0, 170, 128]));
        assert_eq!(parse_hex_rgba("FF00AA00"), Some([255, 0, 170, 0]));

        assert_eq!(parse_hex_rgba(""), None);
        assert_eq!(parse_hex_rgba("#"), None);
        assert_eq!(parse_hex_rgba("#12"), None);
        assert_eq!(parse_hex_rgba("#12345"), None);
        assert_eq!(parse_hex_rgba("#ZZZZZZ"), None);
        assert_eq!(parse_hex_rgba("#123456789"), None);
    }

    #[test]
    fn test_format_hex_rgba() {
        assert_eq!(format_hex_rgba([255, 0, 170, 255], true), "#FF00AA");
        assert_eq!(format_hex_rgba([255, 0, 170, 128], true), "#FF00AA80");
        assert_eq!(format_hex_rgba([255, 0, 170, 128], false), "#FF00AA");
    }
}
