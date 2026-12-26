import AppKit

let out = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
for size in [16, 32, 128, 256, 512] {
  for scale in [1, 2] {
    let px = size * scale
    let rep = NSBitmapImageRep(
      bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px,
      bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
      colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let transform = NSAffineTransform()
    transform.scale(by: CGFloat(px) / 1024)
    transform.concat()
    let tile = NSBezierPath(
      roundedRect: NSRect(x: 88, y: 88, width: 848, height: 848), xRadius: 198, yRadius: 198)
    NSGradient(
      starting: NSColor(srgbRed: 0.025, green: 0.19, blue: 0.57, alpha: 1),
      ending: NSColor(srgbRed: 0.12, green: 0.55, blue: 1, alpha: 1))!.draw(in: tile, angle: 75)
    let line = NSBezierPath()
    line.lineWidth = 66
    line.lineCapStyle = .round
    line.move(to: NSPoint(x: 370, y: 285))
    line.line(to: NSPoint(x: 370, y: 738))
    line.move(to: NSPoint(x: 370, y: 322))
    line.curve(
      to: NSPoint(x: 662, y: 618), controlPoint1: NSPoint(x: 372, y: 498),
      controlPoint2: NSPoint(x: 662, y: 399))
    NSColor.white.set()
    line.stroke()
    for (x, y) in [(370, 285), (370, 738), (662, 649)] {
      NSColor.white.set()
      NSBezierPath(ovalIn: NSRect(x: x - 102, y: y - 102, width: 204, height: 204)).fill()
      NSColor(srgbRed: 0.05, green: 0.32, blue: 0.79, alpha: 1).set()
      NSBezierPath(ovalIn: NSRect(x: x - 43, y: y - 43, width: 86, height: 86)).fill()
    }
    NSGraphicsContext.restoreGraphicsState()
    try rep.representation(using: .png, properties: [:])!.write(
      to: out.appendingPathComponent("icon_\(size)x\(size)\(scale == 2 ? "@2x" : "").png"))
  }
}
