use eframe::egui::{
    self, Color32, Context, Id, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Icon(usize);

include!("../../assets/iconly/frames.rs");

#[derive(Clone)]
struct Atlas {
    texture: TextureHandle,
    size: Vec2,
}

const ATLAS: &str = "iconly-atlas";

pub(super) fn install(ctx: &Context) {
    let png = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/iconly/atlas.png"))
        .expect("The embedded Iconly atlas is a PNG");
    let size = [png.width as usize, png.height as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &png.rgba);
    let texture = ctx.load_texture("Iconly", pixels, TextureOptions::LINEAR);
    ctx.data_mut(|data| {
        data.insert_temp(
            Id::unique(ATLAS),
            Atlas {
                texture,
                size: egui::vec2(png.width as f32, png.height as f32),
            },
        );
    });
}

pub(super) fn paint(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    let Some(atlas) = ui
        .ctx()
        .data(|data| data.get_temp::<Atlas>(Id::unique(ATLAS)))
    else {
        return;
    };
    let x = (icon.0 % TILES_PER_ROW * TILE_STRIDE + TILE_PADDING) as f32;
    let y = (icon.0 / TILES_PER_ROW * TILE_STRIDE + TILE_PADDING) as f32;
    let uv = Rect::from_min_max(
        pos2(x / atlas.size.x, y / atlas.size.y),
        pos2(
            (x + TILE_SIDE as f32) / atlas.size.x,
            (y + TILE_SIDE as f32) / atlas.size.y,
        ),
    );
    ui.painter().image(atlas.texture.id(), rect, uv, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_icon_holds_its_shape_and_position_on_hover() {
        let ctx = Context::default();
        install(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.15);
        let texture = ctx
            .data(|data| data.get_temp::<Atlas>(Id::unique(ATLAS)))
            .unwrap()
            .texture
            .id();
        let draw = |time, events, target: &mut Rect| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(100.0))),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
                    *target = rect;
                    paint(ui, rect, Icon::PLAY, Color32::WHITE);
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        Some((mesh.vertices[0].pos, mesh.vertices[0].uv))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let mut target = Rect::NOTHING;
        let rest = draw(0.0, vec![], &mut target);
        let enter = egui::Event::PointerMoved(target.center());
        assert_eq!(draw(0.1, vec![enter], &mut target), rest);
        assert_eq!(draw(1.0, vec![], &mut target), rest);
        assert_eq!(draw(1.1, vec![egui::Event::PointerGone], &mut target), rest);
    }
}
