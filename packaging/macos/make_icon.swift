// Renders the Zenterm app icon (1024x1024 PNG) with CoreGraphics. Usage: make_icon OUT.png
// Motif: macOS squircle in the canvas palette, the two-layer chrome silhouette (L1 accent card
// joined to the L2 row), and a prompt chevron + cursor in the focus blue.
import AppKit
import CoreGraphics

let size = 1024.0
let out = CommandLine.arguments[1]
let cs = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0,
                    space: cs, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
func rgb(_ h: UInt32, _ a: CGFloat = 1) -> CGColor {
  CGColor(srgbRed: CGFloat((h >> 16) & 255) / 255, green: CGFloat((h >> 8) & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: a)
}
// flip to top-left origin
ctx.translateBy(x: 0, y: size); ctx.scaleBy(x: 1, y: -1)
let inset = 100.0, body = CGRect(x: inset, y: inset, width: size - 2 * inset, height: size - 2 * inset)
let squircle = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)
// drop shadow
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 36, color: rgb(0x000000, 0.45))
ctx.addPath(squircle); ctx.setFillColor(rgb(0x1d1e21)); ctx.fillPath()
ctx.restoreGState()
// body gradient
ctx.saveGState(); ctx.addPath(squircle); ctx.clip()
let g = CGGradient(colorsSpace: cs, colors: [rgb(0x26282d), rgb(0x16181b)] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(g, start: CGPoint(x: 0, y: body.minY), end: CGPoint(x: 0, y: body.maxY), options: [])
// L1 strip
let l1 = CGRect(x: body.minX, y: body.minY, width: body.width, height: 150)
ctx.setFillColor(rgb(0x121417)); ctx.fill(l1)
// L2 row
let l2 = CGRect(x: body.minX, y: l1.maxY, width: body.width, height: 110)
ctx.setFillColor(rgb(0x18191d)); ctx.fill(l2)
// connected active card (L1 -> L2 silhouette)
let card = CGMutablePath()
let cx = body.minX + 120, cw = 330.0, top = l1.minY + 52
card.move(to: CGPoint(x: cx - 26, y: l1.maxY))
card.addQuadCurve(to: CGPoint(x: cx, y: l1.maxY - 26), control: CGPoint(x: cx, y: l1.maxY))
card.addLine(to: CGPoint(x: cx, y: top + 26))
card.addQuadCurve(to: CGPoint(x: cx + 26, y: top), control: CGPoint(x: cx, y: top))
card.addLine(to: CGPoint(x: cx + cw - 26, y: top))
card.addQuadCurve(to: CGPoint(x: cx + cw, y: top + 26), control: CGPoint(x: cx + cw, y: top))
card.addLine(to: CGPoint(x: cx + cw, y: l1.maxY - 26))
card.addQuadCurve(to: CGPoint(x: cx + cw + 26, y: l1.maxY), control: CGPoint(x: cx + cw, y: l1.maxY))
card.closeSubpath()
ctx.addPath(card); ctx.setFillColor(rgb(0x18191d)); ctx.fillPath()
// accent stripe + dot on the active card, muted dots on inactive cards
ctx.setFillColor(rgb(0x4fb3a9)); ctx.fill(CGRect(x: cx + 26, y: top, width: cw - 52, height: 9))
ctx.fillEllipse(in: CGRect(x: cx + 46, y: top + 34, width: 30, height: 30))
for (i, c) in [0x7a9cf0, 0xd9a24a].enumerated() {
  ctx.setFillColor(rgb(UInt32(c), 0.85))
  ctx.fillEllipse(in: CGRect(x: cx + cw + 70 + Double(i) * 150, y: top + 34, width: 30, height: 30))
}
// L2 branch pill
let pill = CGPath(roundedRect: CGRect(x: cx + 60, y: l2.minY + 32, width: 200, height: 46), cornerWidth: 23, cornerHeight: 23, transform: nil)
ctx.addPath(pill); ctx.setStrokeColor(rgb(0x4fb3a9, 0.7)); ctx.setLineWidth(5); ctx.strokePath()
// prompt chevron + cursor
let base = l2.maxY + 170
ctx.setStrokeColor(rgb(0x6aa7f4)); ctx.setLineWidth(46); ctx.setLineCap(.round); ctx.setLineJoin(.round)
ctx.move(to: CGPoint(x: body.minX + 150, y: base)); ctx.addLine(to: CGPoint(x: body.minX + 290, y: base + 110))
ctx.addLine(to: CGPoint(x: body.minX + 150, y: base + 220)); ctx.strokePath()
ctx.setFillColor(rgb(0xe8e9ec)); ctx.fill(CGRect(x: body.minX + 360, y: base + 175, width: 190, height: 46))
// hairline highlight
ctx.restoreGState()
ctx.addPath(squircle); ctx.setStrokeColor(rgb(0xffffff, 0.08)); ctx.setLineWidth(3); ctx.strokePath()
let img = ctx.makeImage()!
let rep = NSBitmapImageRep(cgImage: img)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
