import AppKit
import Foundation

let folder = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
  .filter { $0.pathExtension == "svg" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
for file in files {
  guard let image = NSImage(contentsOf: file),
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1600, pixelsHigh: 900,
          bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
          colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
        let context = NSGraphicsContext(bitmapImageRep: bitmap) else { fatalError("Cannot render \(file.path)") }
  NSGraphicsContext.saveGraphicsState()
  NSGraphicsContext.current = context
  image.draw(in: NSRect(x: 0, y: 0, width: 1600, height: 900))
  context.flushGraphics()
  NSGraphicsContext.restoreGraphicsState()
  guard let png = bitmap.representation(using: .png, properties: [:]) else { fatalError("Cannot encode \(file.path)") }
  try png.write(to: file.deletingPathExtension().appendingPathExtension("png"))
}
print("Exported \(files.count) PNGs")

let overview = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1600, pixelsHigh: 2250,
  bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
  colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
let overviewContext = NSGraphicsContext(bitmapImageRep: overview)!
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = overviewContext
for (index, file) in files.enumerated() {
  let pngFile = file.deletingPathExtension().appendingPathExtension("png")
  NSImage(contentsOf: pngFile)?.draw(in: NSRect(x: (index % 2) * 800,
    y: (4 - index / 2) * 450, width: 800, height: 450))
}
overviewContext.flushGraphics()
NSGraphicsContext.restoreGraphicsState()
try overview.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("00-uebersicht.png"))
