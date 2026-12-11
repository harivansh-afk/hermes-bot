use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage, NSImageView};
use objc2_foundation::NSData;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

pub(crate) fn show(svg: &[u8]) {
    let tree = Tree::from_data(svg, &Options::default()).expect("the Dock icon is valid SVG");
    let size = tree.size().to_int_size();
    let mut pixmap = Pixmap::new(size.width(), size.height()).expect("the Dock icon has a size");
    resvg::render(&tree, Transform::default(), &mut pixmap.as_mut());
    let png = pixmap.encode_png().expect("a pixmap encodes as PNG");
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))
        .expect("AppKit reads PNG");
    let mtm = MainThreadMarker::new().expect("gpui calls back on the main thread");
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    let view = NSImageView::imageViewWithImage(&image, mtm);
    view.setFrameSize(tile.size());
    tile.setContentView(Some(&view));
    tile.display();
}
