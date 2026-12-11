use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage, NSImageView};
use objc2_foundation::NSData;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

const RASTER_PX: u32 = 512;
const TYPICAL_TILE_POINTS: u32 = 64;

pub(crate) fn show(svg_at: impl Fn(u32) -> String) {
    let mtm = MainThreadMarker::new().expect("gpui calls back on the main thread");
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    let svg = svg_at(TYPICAL_TILE_POINTS);
    let tree =
        Tree::from_data(svg.as_bytes(), &Options::default()).expect("the Dock icon is valid SVG");
    let scale = RASTER_PX as f32 / tree.size().width();
    let mut pixmap = Pixmap::new(RASTER_PX, RASTER_PX).expect("the Dock icon has a size");
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let png = pixmap.encode_png().expect("a pixmap encodes as PNG");
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))
        .expect("AppKit reads PNG");
    let view = NSImageView::imageViewWithImage(&image, mtm);
    view.setFrameSize(tile.size());
    tile.setContentView(Some(&view));
    tile.display();
}
