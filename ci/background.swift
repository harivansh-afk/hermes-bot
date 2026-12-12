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
    context.setFillColor(CGColor(gray: 0.07, alpha: 1))
    for column in 0..<15 {
        let radius = 0.45 + CGFloat(column) * 0.12
        for row in -1...1 {
            let x = CGFloat(column * 4 - 36)
            let y = CGFloat(row * 4)
            context.fillEllipse(in: CGRect(x: x - radius, y: y - radius,
                                           width: 2 * radius, height: 2 * radius))
        }
    }
    context.addLines(between: [CGPoint(x: 22, y: -12), CGPoint(x: 38, y: 0), CGPoint(x: 22, y: 12)])
    context.fillPath()
    let name = scale == 1 ? "background.png" : "background@2x.png"
    try bitmap.representation(using: .png, properties: [:])!.write(to: directory.appendingPathComponent(name))
}
