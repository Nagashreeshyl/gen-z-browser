// Draws the Gen Z app icon: a black glass squircle with a white rounded "Z".
// Run: swiftc -O make-icon.swift -o /tmp/make-icon && /tmp/make-icon AppIcon.png
// It follows Apple's macOS icon grid: a 1024 pt canvas with an 824 pt body.

import AppKit
import SwiftUI

let size: CGFloat = 1024
let body = CGRect(x: 100, y: 100, width: 824, height: 824)
let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "AppIcon.png"

let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8,
                    bytesPerRow: 0, space: space,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!

func gray(_ w: CGFloat, _ a: CGFloat = 1) -> CGColor { CGColor(srgbRed: w, green: w, blue: w, alpha: a) }

// The squircle: SwiftUI's continuous-corner rounded rectangle, the same curve macOS uses.
let shape = RoundedRectangle(cornerRadius: 186, style: .continuous).path(in: body).cgPath

// Soft drop shadow under the body.
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 30, color: gray(0, 0.45))
ctx.addPath(shape)
ctx.setFillColor(gray(0))
ctx.fillPath()
ctx.restoreGState()

// Body: graphite at the top fading to black.
ctx.saveGState()
ctx.addPath(shape)
ctx.clip()
let bodyGradient = CGGradient(colorsSpace: space, colors: [gray(0.20), gray(0.02)] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(bodyGradient, start: CGPoint(x: 0, y: body.maxY), end: CGPoint(x: 0, y: body.minY), options: [])
// Glass sheen: a faint light across the upper half.
let sheen = CGGradient(colorsSpace: space, colors: [gray(1, 0.13), gray(1, 0)] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(sheen, start: CGPoint(x: 0, y: body.maxY), end: CGPoint(x: 0, y: body.midY), options: [])
ctx.restoreGState()

// Hairline edge, like the glass in the app.
ctx.addPath(shape)
ctx.setStrokeColor(gray(1, 0.16))
ctx.setLineWidth(3)
ctx.strokePath()

// The mark: a heavy rounded "Z", white with a faint fall-off to silver.
let font = NSFont.systemFont(ofSize: 560, weight: .heavy)
let rounded = NSFont(descriptor: font.fontDescriptor.withDesign(.rounded)!, size: 560)!
let text = NSAttributedString(string: "Z", attributes: [.font: rounded, .foregroundColor: NSColor.white])
let line = CTLineCreateWithAttributedString(text)
let glyphBounds = CTLineGetImageBounds(line, ctx)
let origin = CGPoint(x: body.midX - glyphBounds.width / 2 - glyphBounds.minX,
                     y: body.midY - glyphBounds.height / 2 - glyphBounds.minY)

// Draw the letter as a mask, then fill the mask with the white-to-silver gradient.
ctx.saveGState()
ctx.setTextDrawingMode(.clip)
ctx.textPosition = origin
CTLineDraw(line, ctx)
let ink = CGGradient(colorsSpace: space, colors: [gray(1), gray(0.80)] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(ink, start: CGPoint(x: 0, y: origin.y + glyphBounds.maxY),
                       end: CGPoint(x: 0, y: origin.y + glyphBounds.minY), options: [])
ctx.restoreGState()

let image = ctx.makeImage()!
let rep = NSBitmapImageRep(cgImage: image)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
print("wrote \(out)")
