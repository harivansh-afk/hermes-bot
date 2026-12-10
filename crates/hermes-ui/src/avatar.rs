use gpui_kit::*;
use hermes_avatar::{Eye, Pose, Vec2};

const PILL_KAPPA: f32 = 0.64;
const MIN_OPEN_RY: f32 = 0.004;

#[derive(IntoElement)]
pub struct Avatar {
    pose: Pose,
    size: Pixels,
}

impl Avatar {
    pub fn new(pose: Pose, size: Pixels) -> Self {
        Self { pose, size }
    }
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let pose = self.pose;
        let size = self.size;
        let [r, g, b] = pose.color.rgb();
        let hex = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        canvas(
            move |bounds, _, _| build_avatar_path(&pose, bounds),
            move |_, path, window, _| {
                if let Some(path) = path {
                    window.paint_path(path, rgb(hex));
                }
            },
        )
        .w(size)
        .h(size)
    }
}

fn map_point(v: Vec2, bounds: Bounds<Pixels>) -> Point<Pixels> {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    point(bounds.origin.x + px(v.x * w), bounds.origin.y + px(v.y * h))
}

fn build_avatar_path(pose: &Pose, bounds: Bounds<Pixels>) -> Option<Path> {
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    builder.move_to(map_point(pose.body.start, bounds));
    for seg in &pose.body.segments {
        builder.cubic_bezier_to(
            map_point(seg.to, bounds),
            map_point(seg.c1, bounds),
            map_point(seg.c2, bounds),
        );
    }
    builder.close();
    for eye in &pose.eyes {
        add_eye_hole(&mut builder, *eye, bounds);
    }
    builder.build().ok()
}

fn add_eye_hole(builder: &mut PathBuilder, eye: Eye, bounds: Bounds<Pixels>) {
    let open = (1.0 - eye.lid).clamp(0.0, 1.0);
    let ry = eye.ry * open;
    if ry <= MIN_OPEN_RY || eye.rx <= MIN_OPEN_RY {
        return;
    }
    let cx = eye.center.x;
    let cy = eye.center.y;
    let rx = eye.rx;
    let kx = rx * PILL_KAPPA;
    let ky = ry * PILL_KAPPA;
    let top = map_point(Vec2::new(cx, cy - ry), bounds);
    let left = map_point(Vec2::new(cx - rx, cy), bounds);
    let bottom = map_point(Vec2::new(cx, cy + ry), bounds);
    let right = map_point(Vec2::new(cx + rx, cy), bounds);

    builder.move_to(top);
    builder.cubic_bezier_to(
        left,
        map_point(Vec2::new(cx - kx, cy - ry), bounds),
        map_point(Vec2::new(cx - rx, cy - ky), bounds),
    );
    builder.cubic_bezier_to(
        bottom,
        map_point(Vec2::new(cx - rx, cy + ky), bounds),
        map_point(Vec2::new(cx - kx, cy + ry), bounds),
    );
    builder.cubic_bezier_to(
        right,
        map_point(Vec2::new(cx + kx, cy + ry), bounds),
        map_point(Vec2::new(cx + rx, cy + ky), bounds),
    );
    builder.cubic_bezier_to(
        top,
        map_point(Vec2::new(cx + rx, cy - ky), bounds),
        map_point(Vec2::new(cx + kx, cy - ry), bounds),
    );
    builder.close();
}
