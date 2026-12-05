// zt-golden: window capture id lookup + PNG comparison for GPUI golden gates.
//   zt-golden winid <pid>                      -> prints first on-screen window id of pid
//   zt-golden compare <actual.png> <golden.png> <maxFraction>  -> exit 0 if differing-pixel fraction <= max
//   zt-golden stats <png>                      -> prints width height mean-luma distinct-colors(sampled)
import CoreGraphics
import Foundation
import ImageIO

func load(_ p: String) -> (Int, Int, [UInt8])? {
  guard let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: p) as CFURL, nil),
        let img = CGImageSourceCreateImageAtIndex(src, 0, nil) else { return nil }
  let w = img.width, h = img.height
  var buf = [UInt8](repeating: 0, count: w * h * 4)
  let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
  return (w, h, buf)
}
let a = CommandLine.arguments
switch a.count > 1 ? a[1] : "" {
case "winid":
  let pid = Int32(a[2])!
  let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
  for w in list where (w[kCGWindowOwnerPID as String] as? Int32) == pid && (w[kCGWindowLayer as String] as? Int) == 0 {
    print(w[kCGWindowNumber as String]!); exit(0)
  }
  exit(1)
case "compare":
  guard let (w1, h1, b1) = load(a[2]), let (w2, h2, b2) = load(a[3]) else { print("load failed"); exit(2) }
  if w1 != w2 || h1 != h2 { print("size mismatch \(w1)x\(h1) vs \(w2)x\(h2)"); exit(1) }
  var diff = 0
  for i in stride(from: 0, to: b1.count, by: 4) {
    let d = max(abs(Int(b1[i]) - Int(b2[i])), abs(Int(b1[i+1]) - Int(b2[i+1])), abs(Int(b1[i+2]) - Int(b2[i+2])))
    if d > 24 { diff += 1 }
  }
  let frac = Double(diff) / Double(w1 * h1)
  print(String(format: "diff_fraction=%.5f", frac))
  exit(frac <= Double(a[4])! ? 0 : 1)
case "stats":
  guard let (w, h, b) = load(a[2]) else { exit(2) }
  var sum = 0.0; var colors = Set<UInt32>()
  for i in stride(from: 0, to: b.count, by: 4) {
    sum += 0.2126 * Double(b[i]) + 0.7152 * Double(b[i+1]) + 0.0722 * Double(b[i+2])
    if (i / 4) % 7 == 0 { colors.insert(UInt32(b[i]) << 16 | UInt32(b[i+1]) << 8 | UInt32(b[i+2])) }
  }
  print("\(w) \(h) \(String(format: "%.1f", sum / Double(w * h))) \(colors.count)")
case "band":
  // band IMG Y0FRAC Y1FRAC -> mean luma of rows in [y0,y1) given as fractions of height
  guard let (w, h, b) = load(a[2]) else { exit(2) }
  let y0 = Int(Double(h) * Double(a[3])!), y1 = max(y0 + 1, Int(Double(h) * Double(a[4])!))
  var sum = 0.0
  for y in y0..<min(y1, h) { for x in 0..<w { let i = (y * w + x) * 4
    sum += 0.2126 * Double(b[i]) + 0.7152 * Double(b[i+1]) + 0.0722 * Double(b[i+2]) } }
  print(String(format: "%.1f", sum / Double(w * (min(y1, h) - y0))))
default:
  print("usage: zt-golden winid|compare|stats|band"); exit(2)
}
