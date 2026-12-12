import AppKit

let directory = URL(fileURLWithPath: CommandLine.arguments[1])
for scale in [1, 2] {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 520 * scale,
                                  pixelsHigh: 320 * scale, bitsPerSample: 8,
                                  samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                  colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!.cgContext
    context.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
    context.translateBy(x: 260, y: -204)
    context.setFillColor(CGColor(srgbRed: 0.98, green: 0.98, blue: 0.976, alpha: 1))
    context.fill(CGRect(x: -260, y: -116, width: 520, height: 320))
    context.setLineWidth(2.5)
    context.setLineCap(.round)
    context.setLineJoin(.round)
    for (index, opacity) in [0.14, 0.3, 0.52].enumerated() {
        let x = CGFloat(index * 13 - 16)
        context.setStrokeColor(CGColor(gray: 0, alpha: opacity))
        context.addLines(between: [CGPoint(x: x, y: -6), CGPoint(x: x + 6, y: 0), CGPoint(x: x, y: 6)])
        context.strokePath()
    }
    let name = scale == 1 ? "background.png" : "background@2x.png"
    try bitmap.representation(using: .png, properties: [:])!.write(to: directory.appendingPathComponent(name))
}
