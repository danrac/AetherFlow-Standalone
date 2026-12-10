import Foundation
import CoreGraphics
import ImageIO
import Darwin

// Bounded PDF-compatible Illustrator adapter. Geometry and paint state are
// scalar data; the Rust host turns the result into SVG and rasterizes on GPU.
private struct VectorStroke: Encodable {
    var color: [Double]
    var width: Double
    var hairline: Bool
    var cap: String
    var join: String
    var miterLimit: Double
    var dash: [Double]
    var dashPhase: Double
}
private struct VectorClip: Encodable { var d: String; var rule: String }
private struct VectorImage: Encodable {
    var href: String?
    var rawSamples: String?
    var sampleWidth: Int?
    var sampleHeight: Int?
    var rawPayloadOffset: Int?
    var rawPayloadLength: Int?
    var rawRowBytes: Int?
    var rawPixelFormat: String?
    var pdfColorSpace: String
    var opacity: Double
    var transform: [Double]
    var interpolate: Bool
    var clips: [VectorClip]
}
private struct VectorAxialShading: Encodable {
    var id: String
    var d: String
    var coords: [Double]
    var domain: [Double]
    var functionDomain: [Double]
    var c0: [Double]
    var c1: [Double]
    var exponent: Double
    var extend: [Bool]
    var inverse: [Double]
    var opacity: Double
    var functionRange: [Double]?
    var bbox: [Double]?
    var clips: [VectorClip]
}
private struct QuartzOutlineProbe { var d: String; var color: [Double] }
private struct VectorPath: Encodable {
    var d: String
    var strokeD: String?
    var strokeTransform: [Double]?
    var fillColor: [Double]?
    var fillRule: String
    var stroke: VectorStroke?
    var clips: [VectorClip]
}
private struct VectorDocument: Encodable {
    var width: Int
    var height: Int
    var paths: [VectorPath]
    var images: [VectorImage]
    var axialShadings: [VectorAxialShading]
    var paintOrder: [String]
    var imagePayloadVersion: Int?
    var imagePayloadBytes: Int?
}

private struct GraphicsState {
    var matrix: CGAffineTransform
    var fill = [0.0, 0.0, 0.0, 1.0]
    var stroke = [0.0, 0.0, 0.0, 1.0]
    var fillAlpha = 1.0
    var strokeAlpha = 1.0
    var lineWidth = 1.0
    var lineCap = 0
    var lineJoin = 0
    var miterLimit = 10.0
    var dash: [Double] = []
    var dashPhase = 0.0
    var clips: [VectorClip] = []
}

private final class UnsupportedExtGStateParameter {
    var found = false
}

private final class UnsupportedPdfDecodeParameter {
    var found = false
}

private final class VectorScan {
    var state: GraphicsState
    var stack: [GraphicsState] = []
    var currentPath = ""
    var currentStrokePath = ""
    var hasCurrentPoint = false
    var lastPoint: [Double]?
    var lastStrokePoint: [Double]?
    var subpathStart: [Double]?
    var strokeSubpathStart: [Double]?
    var pendingClipRule: String?
    var paths: [VectorPath] = []
    var images: [VectorImage] = []
    var axialShadings: [VectorAxialShading] = []
    var paintOrder: [String] = []
    var encodedImageBytes = 0
    var decodedJpegBytes = 0
    var imagePayload = Data()
    let capturesRawJpegPayload: Bool
    var expandedFormCount = 0
    var operatorTable: CGPDFOperatorTableRef?
    var quartzOutlineProbes: [QuartzOutlineProbe] = []
    var failure: String?
    let bounds: CGRect
    let capturesQuartzOutlineProbes: Bool

    init(
        _ bounds: CGRect,
        pageToSvg: CGAffineTransform = .identity,
        capturesQuartzOutlineProbes: Bool = false,
        capturesRawJpegPayload: Bool = false
    ) {
        self.bounds = bounds
        self.capturesQuartzOutlineProbes = capturesQuartzOutlineProbes
        self.capturesRawJpegPayload = capturesRawJpegPayload
        state = GraphicsState(matrix: pageToSvg)
    }

    private func number(_ value: Double) -> String {
        String(format: "%.17g", locale: Locale(identifier: "en_US_POSIX"), value)
    }

    private func point(_ x: Double, _ y: Double) -> [Double] {
        let p = CGPoint(x: x, y: y).applying(state.matrix)
        return [p.x, p.y]
    }

    private func strokePoint(_ x: Double, _ y: Double) -> [Double] {
        [x - bounds.minX, bounds.maxY - y]
    }

    private func pointString(_ p: [Double]) -> String { "\(number(p[0])) \(number(p[1]))" }

    private func pair(_ value: [Double]) -> String {
        let p = point(value[0], value[1])
        return "\(number(p[0])) \(number(p[1]))"
    }

    private func append(_ command: String, strokeCommand: String? = nil) {
        if !currentPath.isEmpty { currentPath += " " }
        currentPath += command
        if let strokeCommand {
            if !currentStrokePath.isEmpty { currentStrokePath += " " }
            currentStrokePath += strokeCommand
        }
        if currentPath.utf8.count > 32_768 || currentStrokePath.utf8.count > 32_768 {
            failure = "Path data exceeds the bounded limit"
        }
    }

    private func operands(_ count: Int, _ scanner: CGPDFScannerRef) -> [Double]? {
        var values: [Double] = []
        values.reserveCapacity(count)
        for _ in 0..<count {
            var value: CGPDFReal = 0
            guard CGPDFScannerPopNumber(scanner, &value), value.isFinite else {
                failure = "Invalid path operand"
                return nil
            }
            values.insert(Double(value), at: 0)
        }
        return values
    }

    private func deviceCmykToSrgb(_ values: [Double]) -> [Double]? {
        guard values.count == 4, values.allSatisfy({ $0.isFinite && (0.0...1.0).contains($0) }),
              let source = CGColor(
                colorSpace: CGColorSpaceCreateDeviceCMYK(),
                components: values.map { CGFloat($0) } + [1.0]
              ),
              let converted = source.converted(
                to: CGColorSpace(name: CGColorSpace.sRGB)!,
                intent: .relativeColorimetric,
                options: nil
              ),
              let components = converted.components,
              components.count >= 3 else { return nil }
        return [Double(components[0]), Double(components[1]), Double(components[2]), 1.0]
    }

    private func strokeTransform() -> [Double]? {
        let m = state.matrix
        let a = Double(m.a)
        let b = Double(m.b)
        let c = Double(m.c)
        let d = Double(m.d)
        let tx = Double(m.tx)
        let ty = Double(m.ty)
        let values = [a, b, c, d, tx, ty]
        return values.allSatisfy(\.isFinite) ? values : nil
    }

    private func pathInPaintSpace(_ transform: [Double]) -> String? {
        guard transform.count == 6 else { return nil }
        let a = transform[0]
        let b = transform[1]
        let c = transform[2]
        let d = transform[3]
        let e = transform[4]
        let f = transform[5]
        let determinant = a * d - b * c
        guard determinant.isFinite, abs(determinant) > 1e-15 else { return nil }
        let inverse = [d / determinant, -b / determinant, -c / determinant, a / determinant,
                       (c * f - d * e) / determinant, (b * e - a * f) / determinant]
        let tokens = currentPath.split(whereSeparator: \.isWhitespace).map(String.init)
        var result: [String] = []
        result.reserveCapacity(tokens.count)
        var index = 0
        while index < tokens.count {
            let command = tokens[index]
            index += 1
            result.append(command)
            let count: Int
            switch command {
            case "M", "L": count = 2
            case "Q": count = 4
            case "C": count = 6
            case "Z": count = 0
            default: return nil
            }
            guard index + count <= tokens.count else { return nil }
            for pairStart in stride(from: 0, to: count, by: 2) {
                guard let x = Double(tokens[index + pairStart]), let y = Double(tokens[index + pairStart + 1]),
                      x.isFinite, y.isFinite else { return nil }
                let localX = inverse[0] * x + inverse[2] * y + inverse[4]
                let localY = inverse[1] * x + inverse[3] * y + inverse[5]
                guard localX.isFinite, localY.isFinite else { return nil }
                result.append(number(localX))
                result.append(number(localY))
            }
            index += count
        }
        return result.joined(separator: " ")
    }

    fileprivate static func cgPath(_ data: String) -> CGMutablePath? {
        let tokens = data.split(whereSeparator: \.isWhitespace).map(String.init)
        let path = CGMutablePath()
        var index = 0
        while index < tokens.count {
            let command = tokens[index]
            index += 1
            let count: Int
            switch command {
            case "M", "L": count = 2
            case "C": count = 6
            case "Z":
                path.closeSubpath()
                continue
            default: return nil
            }
            guard index + count <= tokens.count else { return nil }
            let values = tokens[index..<(index + count)].compactMap(Double.init)
            guard values.count == count, values.allSatisfy(\.isFinite) else { return nil }
            if command == "M" {
                path.move(to: CGPoint(x: values[0], y: values[1]))
            } else if command == "L" {
                path.addLine(to: CGPoint(x: values[0], y: values[1]))
            } else if command == "Q" {
                path.addQuadCurve(
                    to: CGPoint(x: values[2], y: values[3]),
                    control: CGPoint(x: values[0], y: values[1])
                )
            } else {
                path.addCurve(
                    to: CGPoint(x: values[4], y: values[5]),
                    control1: CGPoint(x: values[0], y: values[1]),
                    control2: CGPoint(x: values[2], y: values[3])
                )
            }
            index += count
        }
        return path.isEmpty ? nil : path
    }

    private func svgPath(_ path: CGPath) -> String? {
        var result = ""
        var elementCount = 0
        path.applyWithBlock { pointer in
            guard result.utf8.count <= 32_768, elementCount <= 32_768 else { return }
            elementCount += 1
            let element = pointer.pointee
            func p(_ point: CGPoint) -> String {
                "\(number(Double(point.x))) \(number(Double(point.y)))"
            }
            switch element.type {
            case .moveToPoint:
                result += "M \(p(element.points[0])) "
            case .addLineToPoint:
                result += "L \(p(element.points[0])) "
            case .addQuadCurveToPoint:
                result += "Q \(p(element.points[0])) \(p(element.points[1])) "
            case .addCurveToPoint:
                result += "C \(p(element.points[0])) \(p(element.points[1])) \(p(element.points[2])) "
            case .closeSubpath:
                result += "Z "
            @unknown default:
                result = ""
                elementCount = 32_769
            }
        }
        guard !result.isEmpty, result.utf8.count <= 32_768, elementCount <= 32_768 else { return nil }
        return result
    }

    private func strokedOutline(hairline: Bool, paintTransform: [Double]?) -> String? {
        let geometry: String
        if hairline { geometry = currentPath }
        else if let paintTransform, let local = pathInPaintSpace(paintTransform) { geometry = local }
        else { return nil }
        guard let path = Self.cgPath(geometry) else { return nil }
        var paintPath: CGPath = path
        if !hairline && !state.dash.isEmpty {
            let dashed = paintPath.copy(
                dashingWithPhase: CGFloat(state.dashPhase),
                lengths: state.dash.map { CGFloat($0) }
            )
            paintPath = dashed
        }
        let rasterScale = min(1920.0 / Double(bounds.width), 1080.0 / Double(bounds.height), 1.0)
        let width = hairline ? 1.0 / rasterScale : state.lineWidth
        let caps: [CGLineCap] = [.butt, .round, .square]
        let joins: [CGLineJoin] = [.miter, .round, .bevel]
        let outline = paintPath.copy(
            strokingWithWidth: CGFloat(width),
            lineCap: caps[state.lineCap],
            lineJoin: joins[state.lineJoin],
            miterLimit: CGFloat(state.miterLimit)
        )
        let transformed: CGPath
        if hairline {
            transformed = outline
        } else if let paintTransform, paintTransform.count == 6 {
            var transform = CGAffineTransform(
                a: CGFloat(paintTransform[0]), b: CGFloat(paintTransform[1]),
                c: CGFloat(paintTransform[2]), d: CGFloat(paintTransform[3]),
                tx: CGFloat(paintTransform[4]), ty: CGFloat(paintTransform[5])
            )
            guard let output = outline.copy(using: &transform) else { return nil }
            transformed = output
        } else {
            return nil
        }
        guard let result = svgPath(transformed) else { return nil }
        if capturesQuartzOutlineProbes {
            quartzOutlineProbes.append(QuartzOutlineProbe(d: result, color: state.stroke))
        }
        return result
    }

    private func applyPendingClip() {
        guard let rule = pendingClipRule else { return }
        guard !currentPath.isEmpty else { failure = "Empty PDF clipping path"; return }
        guard state.clips.count < 64 else { failure = "PDF clipping state exceeds limit"; return }
        state.clips.append(VectorClip(d: currentPath, rule: rule))
        pendingClipRule = nil
    }

    private func addImageXObject(_ scanner: CGPDFScannerRef) {
        var rawName: UnsafePointer<CChar>?
        guard CGPDFScannerPopName(scanner, &rawName), let rawName else {
            failure = "PDF image resource is missing"
            return
        }
        let contentStream = CGPDFScannerGetContentStream(scanner)
        guard let object = CGPDFContentStreamGetResource(contentStream, "XObject", rawName) else {
            failure = "PDF image resource is missing"
            return
        }
        guard CGPDFObjectGetType(object) == .stream else {
            failure = "PDF XObject resource is not a stream"
            return
        }
        var stream: CGPDFStreamRef?
        guard CGPDFObjectGetValue(object, .stream, &stream), let stream,
              let dictionary = CGPDFStreamGetDictionary(stream) else {
            failure = "PDF XObject stream is invalid"
            return
        }
        var subtype: UnsafePointer<CChar>?
        guard CGPDFDictionaryGetName(dictionary, "Subtype", &subtype), let subtype else {
            failure = "PDF XObject subtype is missing"
            return
        }
        let subtypeName = String(cString: subtype)
        if subtypeName == "Form" {
            addFormXObject(stream, dictionary, contentStream)
            return
        }
        guard subtypeName == "Image" else { failure = "Unsupported PDF XObject subtype"; return }
        var width: CGPDFInteger = 0
        var height: CGPDFInteger = 0
        var bits: CGPDFInteger = 0
        var colorSpace: UnsafePointer<CChar>?
        var imageMask: CGPDFBoolean = 0
        if CGPDFDictionaryGetBoolean(dictionary, "ImageMask", &imageMask), imageMask != 0 {
            failure = "PDF image masks are outside the JPEG XObject profile"
            return
        }
        var interpolate: CGPDFBoolean = 0
        _ = CGPDFDictionaryGetBoolean(dictionary, "Interpolate", &interpolate)
        guard CGPDFDictionaryGetInteger(dictionary, "Width", &width),
              CGPDFDictionaryGetInteger(dictionary, "Height", &height),
              CGPDFDictionaryGetInteger(dictionary, "BitsPerComponent", &bits),
              CGPDFDictionaryGetName(dictionary, "ColorSpace", &colorSpace),
              let colorSpace,
              width > 0, height > 0, width <= 8192, height <= 8192, bits == 8,
              width.multipliedReportingOverflow(by: height).overflow == false,
              width * height <= 16_777_216,
              ["DeviceRGB", "DeviceGray"].contains(String(cString: colorSpace)) else {
            failure = "PDF image layout is outside the verified RGB/gray 8-bit profile"
            return
        }
        for unsupportedKey in ["SMask", "SMaskInData", "Mask", "Decode", "Intent", "Alternates", "OPI"] {
            var value: CGPDFObjectRef?
            if CGPDFDictionaryGetObject(dictionary, unsupportedKey, &value) {
                failure = "PDF image uses unsupported /\(unsupportedKey) decoding or masking"
                return
            }
        }
        var filter: UnsafePointer<CChar>?
        guard CGPDFDictionaryGetName(dictionary, "Filter", &filter), let filter else {
            failure = "PDF image must use an explicit DCT or Flate filter"
            return
        }
        let filterName = String(cString: filter)
        guard filterName == "DCTDecode" || filterName == "FlateDecode" else {
            failure = "PDF image filter is outside the verified DCT/Flate profile"
            return
        }
        var decodeParmsObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "DecodeParms", &decodeParmsObject) {
            var decodeParms: CGPDFDictionaryRef?
            guard filterName == "FlateDecode",
                  let decodeParmsObject,
                  CGPDFObjectGetType(decodeParmsObject) == .dictionary,
                  CGPDFObjectGetValue(decodeParmsObject, .dictionary, &decodeParms),
                  let decodeParms else {
                failure = "PDF image DecodeParms are unsupported for this filter"
                return
            }
            let keys = UnsupportedPdfDecodeParameter()
            CGPDFDictionaryApplyFunction(decodeParms, { key, _, info in
                guard let info else { return }
                if !["Predictor", "Colors", "BitsPerComponent", "Columns"].contains(String(cString: key)) {
                    Unmanaged<UnsupportedPdfDecodeParameter>.fromOpaque(info).takeUnretainedValue().found = true
                }
            }, Unmanaged.passUnretained(keys).toOpaque())
            guard !keys.found else {
                failure = "PDF image DecodeParms contain unsupported parameters"
                return
            }
            func integerParameter(_ key: String, default fallback: CGPDFInteger) -> CGPDFInteger? {
                var object: CGPDFObjectRef?
                guard CGPDFDictionaryGetObject(decodeParms, key, &object) else { return fallback }
                guard let object, CGPDFObjectGetType(object) == .integer else { return nil }
                var value: CGPDFInteger = 0
                guard CGPDFDictionaryGetInteger(decodeParms, key, &value) else { return nil }
                return value
            }
            guard integerParameter("Predictor", default: 1) == 2,
                  integerParameter("Colors", default: 1) == 3,
                  integerParameter("BitsPerComponent", default: 8) == 8,
                  integerParameter("Columns", default: 1) == width else {
                failure = "PDF Flate image supports TIFF Predictor 2 only for matching RGB8 rows"
                return
            }
        }
        let (sampleCount, sampleOverflow) = width.multipliedReportingOverflow(by: height)
        let (expectedBytes, byteOverflow) = sampleCount.multipliedReportingOverflow(by: 3)
        guard !sampleOverflow, !byteOverflow, expectedBytes > 0,
              (filterName == "DCTDecode" || expectedBytes <= 512 * 1024),
              images.count < 32 else {
            failure = "PDF image decoded RGB samples exceed the bounded profile"
            return
        }
        var format = CGPDFDataFormat.raw
        guard let data = CGPDFStreamCopyData(stream, &format),
              CFDataGetLength(data) > 0, CFDataGetLength(data) <= 512 * 1024 else {
            failure = "PDF image stream is empty or exceeds the bounded encoded limit"
            return
        }
        let encoded = data as Data
        let href: String?
        let rawSamples: String?
        let sampleWidth: Int?
        let sampleHeight: Int?
        let rawPayloadOffset: Int?
        let rawPayloadLength: Int?
        let rawRowBytes: Int?
        let rawPixelFormat: String?
        if filterName == "DCTDecode" {
            guard format == .jpegEncoded,
                  encodedImageBytes <= 512 * 1024 - CFDataGetLength(data) else {
                failure = "PDF DCT image stream could not be retained as bounded JPEG data"
                return
            }
            if capturesRawJpegPayload {
                let bytesPerPixel = String(cString: colorSpace) == "DeviceGray" ? 1 : 4
                let minimumRow = Int(width).multipliedReportingOverflow(by: bytesPerPixel)
                let minimumFrameBytes = minimumRow.partialValue
                    .multipliedReportingOverflow(by: Int(height))
                guard !minimumRow.overflow, !minimumFrameBytes.overflow,
                      minimumFrameBytes.partialValue > 0,
                      decodedJpegBytes <= 128 * 1024 * 1024 - minimumFrameBytes.partialValue else {
                    failure = "PDF decoded JPEG images exceed the bounded payload budget"
                    return
                }
                guard let decoded = imageIOJPEGProvider(encoded, width: Int(width), height: Int(height)) else {
                    failure = "PDF DCT image decoded to an unsupported ImageIO provider layout"
                    return
                }
                let nextDecodedBytes = decodedJpegBytes.addingReportingOverflow(decoded.bytes.count)
                guard !nextDecodedBytes.overflow,
                      nextDecodedBytes.partialValue <= 128 * 1024 * 1024,
                      decoded.bytes.count <= Int.max - imagePayload.count else {
                    failure = "PDF decoded JPEG images exceed the bounded payload budget"
                    return
                }
                // AFPDF1 header = 6-byte magic + 4-byte record count + 8-byte data length.
                let offset = 18.addingReportingOverflow(imagePayload.count)
                guard !offset.overflow else {
                    failure = "PDF image payload offset overflow"
                    return
                }
                rawPayloadOffset = offset.partialValue
                rawPayloadLength = decoded.bytes.count
                rawRowBytes = decoded.rowBytes
                rawPixelFormat = decoded.format
                imagePayload.append(decoded.bytes)
                decodedJpegBytes = nextDecodedBytes.partialValue
                // Keep the original JPEG as the parser-visible href. The GPU
                // PDF sidecar replaces its decoded source with these exact
                // ImageIO provider bytes; generic SVG decoding is unaffected.
                href = "data:image/jpeg;base64,\(encoded.base64EncodedString())"
                rawSamples = nil
                sampleWidth = Int(width)
                sampleHeight = Int(height)
            } else {
                href = "data:image/jpeg;base64,\(encoded.base64EncodedString())"
                rawSamples = nil
                sampleWidth = nil
                sampleHeight = nil
                rawPayloadOffset = nil
                rawPayloadLength = nil
                rawRowBytes = nil
                rawPixelFormat = nil
            }
        } else {
            guard String(cString: colorSpace) == "DeviceRGB" else {
                failure = "PDF Flate image supports DeviceRGB only"
                return
            }
            guard format == .raw, encoded.count == expectedBytes,
                  encodedImageBytes <= 512 * 1024 - encoded.count else {
                failure = "PDF Flate image must decode to exactly bounded row-major RGB8 samples"
                return
            }
            href = nil
            rawSamples = encoded.base64EncodedString()
            sampleWidth = Int(width)
            sampleHeight = Int(height)
            rawPayloadOffset = nil
            rawPayloadLength = nil
            rawRowBytes = nil
            rawPixelFormat = nil
        }
        let matrix = state.matrix
        let transform = [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty].map(Double.init)
        let determinant = transform[0] * transform[3] - transform[1] * transform[2]
        guard transform.allSatisfy(\.isFinite), determinant.isFinite, abs(determinant) > 1e-15,
              state.clips.count <= 64 else {
            failure = "PDF image transform or clip state is invalid"
            return
        }
        images.append(VectorImage(
            href: href,
            rawSamples: rawSamples,
            sampleWidth: sampleWidth,
            sampleHeight: sampleHeight,
            rawPayloadOffset: rawPayloadOffset,
            rawPayloadLength: rawPayloadLength,
            rawRowBytes: rawRowBytes,
            rawPixelFormat: rawPixelFormat,
            pdfColorSpace: String(cString: colorSpace),
            opacity: state.fillAlpha,
            transform: transform,
            interpolate: interpolate != 0,
            clips: state.clips
        ))
        paintOrder.append("image:\(images.count - 1)")
        encodedImageBytes += encoded.count
    }

    private func imageIOJPEGProvider(
        _ encoded: Data,
        width: Int,
        height: Int
    ) -> (bytes: Data, rowBytes: Int, format: String)? {
        guard let source = CGImageSourceCreateWithData(encoded as CFData, nil),
              CGImageSourceGetCount(source) == 1,
              let image = CGImageSourceCreateImageAtIndex(source, 0, [
                  kCGImageSourceShouldCache: false,
                  kCGImageSourceShouldCacheImmediately: true,
                  kCGImageSourceShouldAllowFloat: false,
              ] as CFDictionary),
              image.width == width, image.height == height,
              image.bitsPerComponent == 8,
              let provider = image.dataProvider?.data as Data? else {
            return nil
        }
        let rowBytes = image.bytesPerRow
        let expected = rowBytes.multipliedReportingOverflow(by: height)
        guard rowBytes > 0, !expected.overflow, provider.count == expected.partialValue else {
            return nil
        }
        let alpha = image.alphaInfo
        let bitmap = image.bitmapInfo.rawValue
        if image.colorSpace?.model == .rgb,
           image.bitsPerPixel == 32,
           alpha == .noneSkipLast,
           bitmap == alpha.rawValue,
           rowBytes >= width * 4 {
            return (provider, rowBytes, "Rgbx8")
        }
        if image.colorSpace?.model == .monochrome,
           image.bitsPerPixel == 8,
           alpha == .none,
           bitmap == alpha.rawValue,
           rowBytes >= width {
            return (provider, rowBytes, "Gray8")
        }
        return nil
    }

    private func pdfArray(
        _ dictionary: CGPDFDictionaryRef,
        _ key: String,
        count: Int
    ) -> [Double]? {
        var array: CGPDFArrayRef?
        guard CGPDFDictionaryGetArray(dictionary, key, &array), let array,
              CGPDFArrayGetCount(array) == count else { return nil }
        var values: [Double] = []
        values.reserveCapacity(count)
        for index in 0..<count {
            var value: CGPDFReal = 0
            guard CGPDFArrayGetNumber(array, index, &value), value.isFinite else { return nil }
            values.append(Double(value))
        }
        return values
    }

    private func optionalPdfArray(
        _ dictionary: CGPDFDictionaryRef,
        _ key: String,
        count: Int,
        fallback: [Double]
    ) -> [Double]? {
        var object: CGPDFObjectRef?
        guard CGPDFDictionaryGetObject(dictionary, key, &object) else { return fallback }
        return pdfArray(dictionary, key, count: count)
    }

    private func addAxialShading(_ scanner: CGPDFScannerRef) {
        var rawName: UnsafePointer<CChar>?
        guard CGPDFScannerPopName(scanner, &rawName), let rawName else {
            failure = "PDF axial shading resource name is missing"
            return
        }
        let contentStream = CGPDFScannerGetContentStream(scanner)
        guard let object = CGPDFContentStreamGetResource(contentStream, "Shading", rawName),
              CGPDFObjectGetType(object) == .dictionary else {
            failure = "PDF axial shading resource is missing or invalid"
            return
        }
        var dictionary: CGPDFDictionaryRef?
        guard CGPDFObjectGetValue(object, .dictionary, &dictionary), let dictionary else {
            failure = "PDF axial shading dictionary is invalid"
            return
        }
        var shadingType = 0
        var colorSpace: UnsafePointer<CChar>?
        guard CGPDFDictionaryGetInteger(dictionary, "ShadingType", &shadingType), shadingType == 2,
              CGPDFDictionaryGetName(dictionary, "ColorSpace", &colorSpace), let colorSpace,
              String(cString: colorSpace) == "DeviceRGB",
              let coords = pdfArray(dictionary, "Coords", count: 4) else {
            failure = "Only DeviceRGB axial PDF shadings with four finite coordinates are supported"
            return
        }
        var backgroundObject: CGPDFObjectRef?
        guard !CGPDFDictionaryGetObject(dictionary, "Background", &backgroundObject) else {
            failure = "PDF axial shading Background is not supported"
            return
        }
        var matrixObject: CGPDFObjectRef?
        guard !CGPDFDictionaryGetObject(dictionary, "Matrix", &matrixObject) else {
            failure = "PDF axial shading Matrix is unsupported for this shading type"
            return
        }
        var antiAliasObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "AntiAlias", &antiAliasObject) {
            var antiAlias: CGPDFBoolean = 0
            guard let antiAliasObject, CGPDFObjectGetType(antiAliasObject) == .boolean,
                  CGPDFDictionaryGetBoolean(dictionary, "AntiAlias", &antiAlias) else {
                failure = "PDF axial shading AntiAlias value is invalid"
                return
            }
            if antiAlias != 0 {
                failure = "PDF axial shading AntiAlias mode is not supported"
                return
            }
        }
        guard let domain = optionalPdfArray(dictionary, "Domain", count: 2, fallback: [0, 1]),
              domain.allSatisfy(\.isFinite), domain[0] < domain[1] else {
            failure = "PDF axial shading domain is invalid"
            return
        }
        var functionObject: CGPDFObjectRef?
        var functionDictionary: CGPDFDictionaryRef?
        guard CGPDFDictionaryGetObject(dictionary, "Function", &functionObject),
              let functionObject, CGPDFObjectGetType(functionObject) == .dictionary,
              CGPDFObjectGetValue(functionObject, .dictionary, &functionDictionary),
              let functionDictionary else {
            failure = "Only a single Type 2 PDF axial shading function is supported"
            return
        }
        var functionType = 0
        guard CGPDFDictionaryGetInteger(functionDictionary, "FunctionType", &functionType),
              functionType == 2 else {
            failure = "Only Type 2 PDF axial shading functions are supported"
            return
        }
        guard let functionDomain = optionalPdfArray(functionDictionary, "Domain", count: 2, fallback: [0, 1]),
              let c0 = optionalPdfArray(functionDictionary, "C0", count: 3, fallback: [0, 0, 0]),
              let c1 = optionalPdfArray(functionDictionary, "C1", count: 3, fallback: [1, 1, 1]) else {
            failure = "PDF axial shading Type 2 function arrays are invalid"
            return
        }
        var exponent: CGPDFReal = 0
        guard CGPDFDictionaryGetNumber(functionDictionary, "N", &exponent), exponent.isFinite,
              exponent > 0, functionDomain.allSatisfy(\.isFinite), functionDomain[0] < functionDomain[1],
              functionDomain[0] <= domain[0], functionDomain[1] >= domain[1],
              c0.allSatisfy({ $0.isFinite && (0...1).contains($0) }),
              c1.allSatisfy({ $0.isFinite && (0...1).contains($0) }) else {
            failure = "PDF axial shading Type 2 function parameters are invalid"
            return
        }
        let functionRange: [Double]?
        var rangeObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(functionDictionary, "Range", &rangeObject) {
            guard let range = pdfArray(functionDictionary, "Range", count: 6),
                  range.allSatisfy(\.isFinite),
                  stride(from: 0, to: range.count, by: 2).allSatisfy({ range[$0] <= range[$0 + 1] }) else {
                failure = "PDF axial shading Function Range is invalid"
                return
            }
            functionRange = range
        } else {
            functionRange = nil
        }
        var extend = [false, false]
        var extendObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "Extend", &extendObject) {
            var array: CGPDFArrayRef?
            guard let extendObject, CGPDFObjectGetType(extendObject) == .array,
                  CGPDFObjectGetValue(extendObject, .array, &array), let array,
                  CGPDFArrayGetCount(array) == 2 else {
                failure = "PDF axial shading Extend must contain two booleans"
                return
            }
            for index in 0..<2 {
                var value: CGPDFBoolean = 0
                guard CGPDFArrayGetBoolean(array, index, &value) else {
                    failure = "PDF axial shading Extend must contain two booleans"
                    return
                }
                extend[index] = value != 0
            }
        }
        // Type 2 Coords live in the current PDF user space. Apply the graphics
        // state CTM once in the emitted page geometry and invert it for sampling.
        let transform = state.matrix
        let determinant = transform.a * transform.d - transform.b * transform.c
        guard [transform.a, transform.b, transform.c, transform.d, transform.tx, transform.ty]
            .allSatisfy(\.isFinite), determinant.isFinite, abs(determinant) > 1e-15,
              state.clips.count < 64, axialShadings.count < 64 else {
            failure = "PDF axial shading transform or operation count is invalid"
            return
        }
        var clips = state.clips
        var shadingBBox: [Double]?
        var bboxObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "BBox", &bboxObject) {
            guard let bbox = pdfArray(dictionary, "BBox", count: 4), bbox[2] > bbox[0], bbox[3] > bbox[1] else {
                failure = "PDF axial shading BBox is invalid"
                return
            }
            shadingBBox = bbox
        }
        let pagePath = "M 0 0 L \(Int(ceil(bounds.width))) 0 L \(Int(ceil(bounds.width))) \(Int(ceil(bounds.height))) L 0 \(Int(ceil(bounds.height))) Z"
        let inverse = state.matrix.inverted()
        // PdfAxialShadingInput affine order is sx, kx, tx, ky, sy, ty.
        let inverseValues = [inverse.a, inverse.c, inverse.tx, inverse.b, inverse.d, inverse.ty].map(Double.init)
        guard inverseValues.allSatisfy(\.isFinite), clips.count <= 64 else {
            failure = "PDF axial shading inverse or clip count is invalid"
            return
        }
        axialShadings.append(VectorAxialShading(
            id: "pdf-shading-\(axialShadings.count)",
            d: pagePath,
            coords: coords,
            domain: domain,
            functionDomain: functionDomain,
            c0: c0,
            c1: c1,
            exponent: Double(exponent),
            extend: extend,
            inverse: inverseValues,
            opacity: state.fillAlpha,
            functionRange: functionRange,
            bbox: shadingBBox,
            clips: clips
        ))
        paintOrder.append("shading:\(axialShadings.count - 1)")
    }

    private func addFormXObject(
        _ stream: CGPDFStreamRef,
        _ dictionary: CGPDFDictionaryRef,
        _ parentContentStream: CGPDFContentStreamRef
    ) {
        guard expandedFormCount < 32, stack.count < 64, currentPath.isEmpty,
              let operatorTable else {
            failure = "PDF form nesting or content exceeds the bounded limit"
            return
        }
        for unsupportedKey in ["Group", "OC", "SMask", "Metadata"] {
            var value: CGPDFObjectRef?
            if CGPDFDictionaryGetObject(dictionary, unsupportedKey, &value) {
                failure = "PDF form uses unsupported /\(unsupportedKey) state"
                return
            }
        }
        var bbox: CGPDFArrayRef?
        guard CGPDFDictionaryGetArray(dictionary, "BBox", &bbox), let bbox,
              CGPDFArrayGetCount(bbox) == 4 else {
            failure = "PDF form XObject has no valid bounding box"
            return
        }
        var bounds = [Double](repeating: 0, count: 4)
        for index in 0..<4 {
            var value: CGPDFReal = 0
            guard CGPDFArrayGetNumber(bbox, index, &value), value.isFinite else {
                failure = "PDF form bounding box is invalid"
                return
            }
            bounds[index] = Double(value)
        }
        guard bounds[2] > bounds[0], bounds[3] > bounds[1] else {
            failure = "PDF form bounding box is empty"
            return
        }
        var formMatrix = CGAffineTransform.identity
        var matrix: CGPDFArrayRef?
        if CGPDFDictionaryGetArray(dictionary, "Matrix", &matrix) {
            guard let matrix, CGPDFArrayGetCount(matrix) == 6 else {
                failure = "PDF form matrix is invalid"
                return
            }
            var values = [CGFloat](repeating: 0, count: 6)
            for index in 0..<6 {
                var value: CGPDFReal = 0
                guard CGPDFArrayGetNumber(matrix, index, &value), value.isFinite else {
                    failure = "PDF form matrix is invalid"
                    return
                }
                values[index] = CGFloat(value)
            }
            formMatrix = CGAffineTransform(
                a: values[0], b: values[1], c: values[2], d: values[3],
                tx: values[4], ty: values[5]
            )
        }
        let determinant = formMatrix.a * formMatrix.d - formMatrix.b * formMatrix.c
        guard [formMatrix.a, formMatrix.b, formMatrix.c, formMatrix.d, formMatrix.tx, formMatrix.ty]
            .allSatisfy(\.isFinite), determinant.isFinite, abs(determinant) > 1e-15 else {
            failure = "PDF form matrix is not finite"
            return
        }
        var resources: CGPDFDictionaryRef?
        guard CGPDFDictionaryGetDictionary(dictionary, "Resources", &resources), let resources else {
            failure = "PDF form resources are missing"
            return
        }
        let nested = CGPDFContentStreamCreateWithStream(stream, resources, parentContentStream)
        defer { CGPDFContentStreamRelease(nested) }
        let savedState = state
        let savedStack = stack
        let savedPath = currentPath
        let savedStrokePath = currentStrokePath
        state.matrix = formMatrix.concatenating(state.matrix)
        let corners = [
            point(bounds[0], bounds[1]), point(bounds[2], bounds[1]),
            point(bounds[2], bounds[3]), point(bounds[0], bounds[3])
        ]
        let bboxPath = "M \(pointString(corners[0])) L \(pointString(corners[1])) L \(pointString(corners[2])) L \(pointString(corners[3])) Z"
        guard state.clips.count < 64 else {
            state = savedState
            stack = savedStack
            failure = "PDF form clip stack exceeds the limit"
            return
        }
        state.clips.append(VectorClip(d: bboxPath, rule: "nonzero"))
        expandedFormCount += 1
        let scanner = CGPDFScannerCreate(nested, operatorTable, Unmanaged.passUnretained(self).toOpaque())
        let scanned = CGPDFScannerScan(scanner)
        CGPDFScannerRelease(scanner)
        if !scanned || stack.count != savedStack.count || !currentPath.isEmpty {
            failure = "PDF form content is invalid or unbalanced"
        }
        state = savedState
        stack = savedStack
        currentPath = savedPath
        currentStrokePath = savedStrokePath
        hasCurrentPoint = false
        lastPoint = nil
        lastStrokePoint = nil
        subpathStart = nil
        strokeSubpathStart = nil
        pendingClipRule = nil
    }

    private func applyExtGState(_ scanner: CGPDFScannerRef) {
        var rawName: UnsafePointer<CChar>?
        guard CGPDFScannerPopName(scanner, &rawName), let rawName else {
            failure = "PDF graphics state resource is missing"
            return
        }
        let contentStream = CGPDFScannerGetContentStream(scanner)
        guard let object = CGPDFContentStreamGetResource(contentStream, "ExtGState", rawName),
              CGPDFObjectGetType(object) == .dictionary else {
            failure = "PDF graphics state resource is invalid"
            return
        }
        var dictionary: CGPDFDictionaryRef?
        guard CGPDFObjectGetValue(object, .dictionary, &dictionary), let dictionary else {
            failure = "PDF graphics state dictionary is invalid"
            return
        }
        var blendObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "BM", &blendObject) {
            var blendMode: UnsafePointer<CChar>?
            guard let blendObject, CGPDFObjectGetType(blendObject) == .name,
                  CGPDFDictionaryGetName(dictionary, "BM", &blendMode), let blendMode,
                  String(cString: blendMode) == "Normal" else {
                failure = "PDF graphics state blend modes other than Normal are unsupported"
                return
            }
        }
        var softMask: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "SMask", &softMask) {
            failure = "PDF graphics state soft masks are unsupported"
            return
        }
        var fillAlpha = state.fillAlpha
        var strokeAlpha = state.strokeAlpha
        var alpha: CGPDFReal = 0
        var alphaObject: CGPDFObjectRef?
        if CGPDFDictionaryGetObject(dictionary, "ca", &alphaObject) {
            guard CGPDFDictionaryGetNumber(dictionary, "ca", &alpha) else {
                failure = "PDF nonstroking alpha is not numeric"
                return
            }
            guard alpha.isFinite, (0.0...1.0).contains(Double(alpha)) else {
                failure = "PDF nonstroking alpha is invalid"
                return
            }
            fillAlpha = Double(alpha)
        }
        if CGPDFDictionaryGetObject(dictionary, "CA", &alphaObject) {
            guard CGPDFDictionaryGetNumber(dictionary, "CA", &alpha) else {
                failure = "PDF stroking alpha is not numeric"
                return
            }
            guard alpha.isFinite, (0.0...1.0).contains(Double(alpha)) else {
                failure = "PDF stroking alpha is invalid"
                return
            }
            strokeAlpha = Double(alpha)
        }
        let unsupported = UnsupportedExtGStateParameter()
        CGPDFDictionaryApplyFunction(dictionary, { key, _, info in
            guard let info else { return }
            let name = String(cString: key)
            if !["Type", "BM", "ca", "CA"].contains(name) {
                Unmanaged<UnsupportedExtGStateParameter>.fromOpaque(info).takeUnretainedValue().found = true
            }
        }, Unmanaged.passUnretained(unsupported).toOpaque())
        guard !unsupported.found else {
            failure = "PDF graphics state contains unsupported parameters"
            return
        }
        state.fillAlpha = fillAlpha
        state.strokeAlpha = strokeAlpha
        state.fill[3] = fillAlpha
        state.stroke[3] = strokeAlpha
    }

    private func finishPath(fill: Bool, stroke: Bool, rule: String = "nonzero") {
        guard !currentPath.isEmpty else { failure = "Empty painted path"; return }
        let pathClips = state.clips
        let outputCount = (fill ? 1 : 0) + (stroke ? 1 : 0)
        guard paths.count + outputCount <= 128 else {
            failure = "PDF artwork exceeds the bounded painted-path limit"
            return
        }
        if fill {
            paths.append(VectorPath(
                d: currentPath,
                strokeD: nil,
                strokeTransform: nil,
                fillColor: state.fill,
                fillRule: rule,
                stroke: nil,
                clips: pathClips
            ))
            paintOrder.append("path:\(paths.count - 1)")
        }
        if stroke {
            let hairline = state.lineWidth == 0
            if hairline {
                paths.append(VectorPath(
                    d: currentPath,
                    strokeD: nil,
                    strokeTransform: nil,
                    fillColor: nil,
                    fillRule: "nonzero",
                    stroke: VectorStroke(
                        color: state.stroke,
                        width: 0,
                        hairline: true,
                        cap: ["butt", "round", "square"][state.lineCap],
                        join: ["miter", "round", "bevel"][state.lineJoin],
                        miterLimit: state.miterLimit,
                        dash: state.dash,
                        dashPhase: state.dashPhase
                    ),
                    clips: pathClips
                ))
                paintOrder.append("path:\(paths.count - 1)")
                applyPendingClip()
                resetPath()
                return
            }
            let paintTransform = strokeTransform()
            guard paintTransform != nil else {
                failure = "PDF stroke transform is not finite"
                return
            }
            guard let outline = strokedOutline(hairline: false, paintTransform: paintTransform) else {
                failure = "PDF stroke outline cannot be constructed"
                return
            }
            paths.append(VectorPath(
                d: outline,
                strokeD: nil,
                strokeTransform: nil,
                fillColor: state.stroke,
                fillRule: "nonzero",
                stroke: nil,
                clips: pathClips
            ))
            paintOrder.append("path:\(paths.count - 1)")
        }
        applyPendingClip()
        resetPath()
    }

    private func resetPath() {
        currentPath = ""
        currentStrokePath = ""
        hasCurrentPoint = false
        lastPoint = nil
        lastStrokePoint = nil
        subpathStart = nil
        strokeSubpathStart = nil
    }

    func run(_ op: String, _ scanner: CGPDFScannerRef) {
        guard failure == nil else { return }
        switch op {
        case "q":
            if stack.count >= 64 { failure = "Graphics state nesting exceeds limit" }
            else { stack.append(state) }
        case "Q":
            if let saved = stack.popLast() { state = saved }
            else { failure = "Unbalanced graphics state" }
        case "gs":
            applyExtGState(scanner)
        case "cm":
            if let v = operands(6, scanner) {
                state.matrix = CGAffineTransform(a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5]).concatenating(state.matrix)
            }
        case "rg", "RG":
            if let v = operands(3, scanner) {
                let color = v + [op == "rg" ? state.fillAlpha : state.strokeAlpha]
                if op == "rg" { state.fill = color } else { state.stroke = color }
            }
        case "g", "G":
            if let v = operands(1, scanner) {
                let alpha = op == "g" ? state.fillAlpha : state.strokeAlpha
                let color = [v[0], v[0], v[0], alpha]
                if op == "g" { state.fill = color } else { state.stroke = color }
            }
        case "k", "K":
            guard let values = operands(4, scanner), let color = deviceCmykToSrgb(values) else {
                if failure == nil { failure = "Invalid or unsupported DeviceCMYK paint" }
                return
            }
            if op == "k" {
                var fill = color
                fill[3] = state.fillAlpha
                state.fill = fill
            } else {
                var stroke = color
                stroke[3] = state.strokeAlpha
                state.stroke = stroke
            }
        case "w":
            if let v = operands(1, scanner) {
                guard v[0] >= 0 else { failure = "Negative PDF line width"; return }
                state.lineWidth = v[0]
            }
        case "J":
            if let v = operands(1, scanner), v[0] == floor(v[0]), v[0] >= 0, v[0] <= 2 { state.lineCap = Int(v[0]) }
            else if failure == nil { failure = "Unsupported PDF line cap" }
        case "j":
            if let v = operands(1, scanner), v[0] == floor(v[0]), v[0] >= 0, v[0] <= 2 { state.lineJoin = Int(v[0]) }
            else if failure == nil { failure = "Unsupported PDF line join" }
        case "M":
            if let v = operands(1, scanner) {
                guard v[0] >= 1 else { failure = "Invalid PDF miter limit"; return }
                state.miterLimit = v[0]
            }
        case "d":
            var phase: CGPDFReal = 0
            var object: CGPDFObjectRef?
            guard CGPDFScannerPopNumber(scanner, &phase), phase.isFinite,
                  CGPDFScannerPopObject(scanner, &object), let object,
                  CGPDFObjectGetType(object) == .array else { failure = "Invalid PDF dash pattern"; return }
            var array: CGPDFArrayRef?
            guard CGPDFObjectGetValue(object, .array, &array), let array else { failure = "Invalid PDF dash array"; return }
            let count = CGPDFArrayGetCount(array)
            guard count <= 32 else { failure = "PDF dash pattern exceeds limit"; return }
            var dash: [Double] = []
            for index in 0..<count {
                var value: CGPDFReal = 0
                guard CGPDFArrayGetNumber(array, index, &value), value.isFinite, value >= 0 else { failure = "Invalid PDF dash element"; return }
                dash.append(Double(value))
            }
            guard dash.isEmpty || dash.contains(where: { $0 > 0 }) else { failure = "PDF dash pattern cannot be all zero"; return }
            state.dash = dash
            state.dashPhase = Double(phase)
        case "m":
            guard let v = operands(2, scanner) else { return }
            let p = point(v[0], v[1])
            let local = strokePoint(v[0], v[1])
            append("M \(pointString(p))", strokeCommand: "M \(pointString(local))")
            hasCurrentPoint = true
            lastPoint = p
            lastStrokePoint = local
            subpathStart = p
            strokeSubpathStart = local
        case "l":
            guard hasCurrentPoint, let v = operands(2, scanner) else { failure = "Path has no initial point"; return }
            let p = point(v[0], v[1])
            let local = strokePoint(v[0], v[1])
            append("L \(pointString(p))", strokeCommand: "L \(pointString(local))")
            lastPoint = p
            lastStrokePoint = local
        case "c", "v", "y":
            guard hasCurrentPoint, let current = lastPoint, let localCurrent = lastStrokePoint else { failure = "Path has no initial point"; return }
            let count = op == "c" ? 6 : 4
            guard let v = operands(count, scanner) else { return }
            let p1: [Double]
            let p2: [Double]
            let end: [Double]
            let localP1: [Double]
            let localP2: [Double]
            let localEnd: [Double]
            if op == "c" {
                p1 = point(v[0], v[1]); p2 = point(v[2], v[3]); end = point(v[4], v[5])
                localP1 = strokePoint(v[0], v[1]); localP2 = strokePoint(v[2], v[3]); localEnd = strokePoint(v[4], v[5])
            } else if op == "v" {
                p1 = current; p2 = point(v[0], v[1]); end = point(v[2], v[3])
                localP1 = localCurrent; localP2 = strokePoint(v[0], v[1]); localEnd = strokePoint(v[2], v[3])
            } else {
                p1 = point(v[0], v[1]); p2 = point(v[2], v[3]); end = p2
                localP1 = strokePoint(v[0], v[1]); localP2 = strokePoint(v[2], v[3]); localEnd = localP2
            }
            let globalCommand = "C \(pointString(p1)) \(pointString(p2)) \(pointString(end))"
            let localCommand = "C \(pointString(localP1)) \(pointString(localP2)) \(pointString(localEnd))"
            append(globalCommand, strokeCommand: localCommand)
            lastPoint = end
            lastStrokePoint = localEnd
        case "re":
            guard let v = operands(4, scanner) else { return }
            let sourceCorners = [[v[0], v[1]], [v[0] + v[2], v[1]], [v[0] + v[2], v[1] + v[3]], [v[0], v[1] + v[3]]]
            let corners = sourceCorners.map { point($0[0], $0[1]) }
            let localCorners = sourceCorners.map { strokePoint($0[0], $0[1]) }
            append("M \(pointString(corners[0]))", strokeCommand: "M \(pointString(localCorners[0]))")
            for (p, local) in zip(corners.dropFirst(), localCorners.dropFirst()) {
                append("L \(pointString(p))", strokeCommand: "L \(pointString(local))")
            }
            append("Z", strokeCommand: "Z")
            hasCurrentPoint = true
            lastPoint = corners[0]
            lastStrokePoint = localCorners[0]
            subpathStart = corners[0]
            strokeSubpathStart = localCorners[0]
        case "h":
            guard hasCurrentPoint, let start = subpathStart, let localStart = strokeSubpathStart else { failure = "Path has no subpath to close"; return }
            append("Z", strokeCommand: "Z")
            lastPoint = start
            lastStrokePoint = localStart
        case "W": pendingClipRule = "nonzero"
        case "W*": pendingClipRule = "evenodd"
        case "f", "F": finishPath(fill: true, stroke: false)
        case "f*": finishPath(fill: true, stroke: false, rule: "evenodd")
        case "S": finishPath(fill: false, stroke: true)
        case "s":
            guard hasCurrentPoint else { failure = "Empty stroked path"; return }
            append("Z", strokeCommand: "Z")
            finishPath(fill: false, stroke: true)
        case "B": finishPath(fill: true, stroke: true)
        case "B*": finishPath(fill: true, stroke: true, rule: "evenodd")
        case "b":
            guard hasCurrentPoint else { failure = "Empty stroked path"; return }
            append("Z", strokeCommand: "Z")
            finishPath(fill: true, stroke: true)
        case "b*":
            guard hasCurrentPoint else { failure = "Empty stroked path"; return }
            append("Z", strokeCommand: "Z")
            finishPath(fill: true, stroke: true, rule: "evenodd")
        case "n": applyPendingClip(); resetPath()
        case "Do": addImageXObject(scanner)
        case "sh": addAxialShading(scanner)
        default: failure = "Artwork uses unsupported \(op) operations; use flattened import"
        }
        if currentPath.utf8.count > 32_768 || paths.count > 128 { failure = "Artwork exceeds the bounded path limit" }
    }
}

func gpuVectorArtwork(
    _ source: URL,
    outlineRasterOutput: URL? = nil,
    imagePayloadOutput: URL? = nil
) throws {
    let size = try source.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
    try demand(size <= 128 * 1024 * 1024, "Artwork exceeds 128 MiB")
    guard let pdf = CGPDFDocument(source as CFURL), !pdf.isEncrypted, let page = pdf.page(at: 1) else {
        throw Failure("Editable Illustrator import requires PDF-compatible saving")
    }
    let bounds = page.getBoxRect(.cropBox)
    let rotation = page.rotationAngle
    try demand(rotation % 90 == 0 && bounds.width > 0 && bounds.height > 0 && bounds.width <= 8192 && bounds.height <= 8192, "Unsupported page dimensions or rotation")
    let outputWidth = Int(ceil(bounds.width))
    let outputHeight = Int(ceil(bounds.height))
    let outputRect = CGRect(x: 0, y: 0, width: outputWidth, height: outputHeight)
    let pageToQuartz = page.getDrawingTransform(.cropBox, rect: outputRect, rotate: 0, preserveAspectRatio: true)
    let quartzToSvg = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: CGFloat(outputHeight))
    let pageToSvg = pageToQuartz.concatenating(quartzToSvg)
    let state = VectorScan(
        bounds,
        pageToSvg: pageToSvg,
        capturesQuartzOutlineProbes: outlineRasterOutput != nil,
        capturesRawJpegPayload: imagePayloadOutput != nil
    )
    guard let table = CGPDFOperatorTableCreate() else { throw Failure("Cannot create vector reader") }
    defer { CGPDFOperatorTableRelease(table) }
    let supported = ["q", "Q", "cm", "rg", "RG", "g", "G", "k", "K", "gs", "w", "J", "j", "M", "d", "l", "c", "v", "y", "re", "h", "W", "W*", "f", "F", "f*", "S", "s", "B", "B*", "b", "b*", "n", "Do", "sh"]
    CGPDFOperatorTableSetCallback(table, "q", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("q", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Q", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Q", scanner) } })
    CGPDFOperatorTableSetCallback(table, "cm", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("cm", scanner) } })
    CGPDFOperatorTableSetCallback(table, "rg", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("rg", scanner) } })
    CGPDFOperatorTableSetCallback(table, "RG", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("RG", scanner) } })
    CGPDFOperatorTableSetCallback(table, "g", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("g", scanner) } })
    CGPDFOperatorTableSetCallback(table, "G", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("G", scanner) } })
    CGPDFOperatorTableSetCallback(table, "k", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("k", scanner) } })
    CGPDFOperatorTableSetCallback(table, "K", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("K", scanner) } })
    CGPDFOperatorTableSetCallback(table, "gs", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("gs", scanner) } })
    CGPDFOperatorTableSetCallback(table, "w", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("w", scanner) } })
    CGPDFOperatorTableSetCallback(table, "J", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("J", scanner) } })
    CGPDFOperatorTableSetCallback(table, "j", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("j", scanner) } })
    CGPDFOperatorTableSetCallback(table, "M", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("M", scanner) } })
    CGPDFOperatorTableSetCallback(table, "d", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("d", scanner) } })
    CGPDFOperatorTableSetCallback(table, "m", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("m", scanner) } })
    CGPDFOperatorTableSetCallback(table, "l", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("l", scanner) } })
    CGPDFOperatorTableSetCallback(table, "c", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("c", scanner) } })
    CGPDFOperatorTableSetCallback(table, "v", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("v", scanner) } })
    CGPDFOperatorTableSetCallback(table, "y", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("y", scanner) } })
    CGPDFOperatorTableSetCallback(table, "re", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("re", scanner) } })
    CGPDFOperatorTableSetCallback(table, "h", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("h", scanner) } })
    CGPDFOperatorTableSetCallback(table, "W", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("W", scanner) } })
    CGPDFOperatorTableSetCallback(table, "W*", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("W*", scanner) } })
    CGPDFOperatorTableSetCallback(table, "f", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("f", scanner) } })
    CGPDFOperatorTableSetCallback(table, "F", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("F", scanner) } })
    CGPDFOperatorTableSetCallback(table, "f*", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("f*", scanner) } })
    CGPDFOperatorTableSetCallback(table, "S", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("S", scanner) } })
    CGPDFOperatorTableSetCallback(table, "s", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("s", scanner) } })
    CGPDFOperatorTableSetCallback(table, "B", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("B", scanner) } })
    CGPDFOperatorTableSetCallback(table, "B*", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("B*", scanner) } })
    CGPDFOperatorTableSetCallback(table, "b", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("b", scanner) } })
    CGPDFOperatorTableSetCallback(table, "b*", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("b*", scanner) } })
    CGPDFOperatorTableSetCallback(table, "n", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("n", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Do", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Do", scanner) } })
    CGPDFOperatorTableSetCallback(table, "sh", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("sh", scanner) } })
    // Reject operators whose content is outside this bounded geometry/paint subset.
    CGPDFOperatorTableSetCallback(table, "BT", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("BT", scanner) } })
    CGPDFOperatorTableSetCallback(table, "ET", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("ET", scanner) } })
    CGPDFOperatorTableSetCallback(table, "BI", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("BI", scanner) } })
    CGPDFOperatorTableSetCallback(table, "ID", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("ID", scanner) } })
    CGPDFOperatorTableSetCallback(table, "EI", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("EI", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tc", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tc", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tw", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tw", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tz", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tz", scanner) } })
    CGPDFOperatorTableSetCallback(table, "TL", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("TL", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tf", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tf", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tr", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tr", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Ts", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Ts", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Td", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Td", scanner) } })
    CGPDFOperatorTableSetCallback(table, "TD", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("TD", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tm", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tm", scanner) } })
    CGPDFOperatorTableSetCallback(table, "T*", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("T*", scanner) } })
    CGPDFOperatorTableSetCallback(table, "Tj", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("Tj", scanner) } })
    CGPDFOperatorTableSetCallback(table, "TJ", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("TJ", scanner) } })
    CGPDFOperatorTableSetCallback(table, "'", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("'", scanner) } })
    CGPDFOperatorTableSetCallback(table, "\"", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("\"", scanner) } })
    CGPDFOperatorTableSetCallback(table, "CS", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("CS", scanner) } })
    CGPDFOperatorTableSetCallback(table, "SC", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("SC", scanner) } })
    CGPDFOperatorTableSetCallback(table, "SCN", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("SCN", scanner) } })
    CGPDFOperatorTableSetCallback(table, "cs", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("cs", scanner) } })
    CGPDFOperatorTableSetCallback(table, "sc", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("sc", scanner) } })
    CGPDFOperatorTableSetCallback(table, "scn", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("scn", scanner) } })
    CGPDFOperatorTableSetCallback(table, "BMC", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("BMC", scanner) } })
    CGPDFOperatorTableSetCallback(table, "BDC", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("BDC", scanner) } })
    CGPDFOperatorTableSetCallback(table, "EMC", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("EMC", scanner) } })
    CGPDFOperatorTableSetCallback(table, "MP", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("MP", scanner) } })
    CGPDFOperatorTableSetCallback(table, "DP", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("DP", scanner) } })
    CGPDFOperatorTableSetCallback(table, "BX", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("BX", scanner) } })
    CGPDFOperatorTableSetCallback(table, "EX", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("EX", scanner) } })
    CGPDFOperatorTableSetCallback(table, "ri", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("ri", scanner) } })
    CGPDFOperatorTableSetCallback(table, "i", { scanner, info in if let info { Unmanaged<VectorScan>.fromOpaque(info).takeUnretainedValue().run("i", scanner) } })
    state.operatorTable = table
    let stream = CGPDFContentStreamCreateWithPage(page)
    defer { CGPDFContentStreamRelease(stream) }
    let scanner = CGPDFScannerCreate(stream, table, Unmanaged.passUnretained(state).toOpaque())
    defer { CGPDFScannerRelease(scanner) }
    try demand(CGPDFScannerScan(scanner), "Cannot scan vector artwork")
    if let failure = state.failure { throw Failure(failure) }
    try demand((!state.paths.isEmpty || !state.images.isEmpty || !state.axialShadings.isEmpty) && state.stack.isEmpty, "No supported filled paths or unbalanced graphics state")
    let result = VectorDocument(
        width: outputWidth,
        height: outputHeight,
        paths: state.paths,
        images: state.images,
        axialShadings: state.axialShadings,
        paintOrder: state.paintOrder,
        imagePayloadVersion: imagePayloadOutput == nil ? nil : 1,
        imagePayloadBytes: imagePayloadOutput == nil ? nil : state.imagePayload.count
    )
    if let outlineRasterOutput {
        let width = result.width
        let height = result.height
        try demand(width > 0 && height > 0 && width * height <= 4_194_304,
                   "PDF outline diagnostic exceeds the pixel bound")
        var pixels = Data(count: width * height * 4)
        let rendered = pixels.withUnsafeMutableBytes { raw -> Bool in
            guard let context = CGContext(
                data: raw.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: 1, y: -1)
            for outline in state.quartzOutlineProbes {
                guard let path = VectorScan.cgPath(outline.d), outline.color.count == 4,
                      let color = CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: outline.color.map { CGFloat($0) }) else {
                    return false
                }
                context.addPath(path)
                context.setFillColor(color)
                context.drawPath(using: .fill)
            }
            return true
        }
        try demand(rendered, "Cannot render the Quartz stroke-outline diagnostic")
        try pixels.write(to: outlineRasterOutput, options: .atomic)
    }
    let encodedResult = try JSONEncoder().encode(result)
    try demand(encodedResult.count <= 1_048_576, "PDF vector result exceeds the 1 MiB transfer limit")
    if let imagePayloadOutput {
        var payload = Data("AFPDF1".utf8)
        var recordCount = UInt32(state.images.filter { $0.rawPayloadLength != nil }.count).bigEndian
        var payloadLength = UInt64(state.imagePayload.count).bigEndian
        withUnsafeBytes(of: &recordCount) { payload.append(contentsOf: $0) }
        withUnsafeBytes(of: &payloadLength) { payload.append(contentsOf: $0) }
        payload.append(state.imagePayload)
        try demand(payload.count <= 128 * 1024 * 1024 + 18,
                   "PDF image payload exceeds the bounded output limit")
        try writeExclusivePayload(payload, to: imagePayloadOutput)
    }
    FileHandle.standardOutput.write(encodedResult)
}

private func writeExclusivePayload(_ payload: Data, to url: URL) throws {
    let descriptor = url.path.withCString { path in
        Darwin.open(path, O_WRONLY | O_CREAT | O_EXCL, mode_t(0o600))
    }
    try demand(descriptor >= 0, "Cannot exclusively create PDF image payload")
    var succeeded = false
    defer {
        _ = Darwin.close(descriptor)
        if !succeeded { _ = url.path.withCString { Darwin.unlink($0) } }
    }
    try payload.withUnsafeBytes { bytes in
        guard let base = bytes.baseAddress else {
            if payload.isEmpty { return }
            throw Failure("PDF image payload has no storage")
        }
        var written = 0
        while written < bytes.count {
            let count = Darwin.write(descriptor, base.advanced(by: written), bytes.count - written)
            if count < 0 {
                if errno == EINTR { continue }
                throw Failure("Cannot write PDF image payload")
            }
            guard count > 0 else { throw Failure("PDF image payload write made no progress") }
            written += count
        }
    }
    succeeded = true
}

// Frozen compatibility producer for the pre-existing editable-shape import.
// PDF-compatible Illustrator baseline: simple filled cubic paths, no execution.
private struct LegacyVectorPath: Encodable { var points: [[Double]]; var color: [Double] }
private struct LegacyVectorDocument: Encodable { var width: Int; var height: Int; var paths: [LegacyVectorPath] }
private final class LegacyVectorScan {
    var matrix = CGAffineTransform.identity
    var color = [0.0,0.0,0.0,1.0]
    var stack: [(CGAffineTransform,[Double])] = []
    var points: [[Double]] = []
    var paths: [LegacyVectorPath] = []
    var failure: String?
    let bounds: CGRect
    init(_ bounds: CGRect) { self.bounds = bounds }
    func point(_ x: Double, _ y: Double) -> [Double] {
        let p = CGPoint(x:x,y:y).applying(matrix)
        return [p.x-bounds.minX,bounds.maxY-p.y]
    }
    func run(_ op: String, _ scanner: CGPDFScannerRef) {
        guard failure == nil else { return }
        func numbers(_ count: Int) -> [Double]? {
            var values = [Double]()
            for _ in 0..<count { var n: CGPDFReal=0; guard CGPDFScannerPopNumber(scanner,&n),n.isFinite else { failure="Invalid path operand"; return nil }; values.insert(Double(n),at:0) }
            return values
        }
        switch op {
        case "q": if stack.count >= 64 { failure="Graphics state nesting exceeds limit" } else { stack.append((matrix,color)) }
        case "Q": if let state=stack.popLast() { (matrix,color)=state } else { failure="Unbalanced graphics state" }
        case "cm": if let v=numbers(6) { matrix=CGAffineTransform(a:v[0],b:v[1],c:v[2],d:v[3],tx:v[4],ty:v[5]).concatenating(matrix) }
        case "rg": if let v=numbers(3) { color=v+[1] }
        case "g": if let v=numbers(1) { color=[v[0],v[0],v[0],1] }
        case "m":
            guard points.isEmpty else { failure="Compound paths require flattened import"; return }
            if let v=numbers(2) { let p=point(v[0],v[1]);points=[p,p,p] }
        case "l":
            guard !points.isEmpty else { failure="Path has no initial point";return }
            if let v=numbers(2) { let p=point(v[0],v[1]);points += [p,p,p] }
        case "c":
            guard !points.isEmpty else { failure="Path has no initial point";return }
            if let v=numbers(6) { points[points.count-1]=point(v[0],v[1]);let p=point(v[4],v[5]);points += [p,point(v[2],v[3]),p] }
        case "v":
            guard !points.isEmpty else { failure="Path has no initial point";return }
            if let v=numbers(4) { let p=point(v[2],v[3]);points += [p,point(v[0],v[1]),p] }
        case "y":
            guard !points.isEmpty else { failure="Path has no initial point";return }
            if let v=numbers(4) { points[points.count-1]=point(v[0],v[1]);let p=point(v[2],v[3]);points += [p,p,p] }
        case "re":
            guard points.isEmpty else { failure="Compound paths require flattened import";return }
            if let v=numbers(4) { for p in [point(v[0],v[1]),point(v[0]+v[2],v[1]),point(v[0]+v[2],v[1]+v[3]),point(v[0],v[1]+v[3])] { points += [p,p,p] } }
        case "h": break // Filled paths close implicitly in the native shape model.
        case "f","F","f*":
            guard points.count >= 6 else { failure="Empty filled path";return }
            paths.append(LegacyVectorPath(points:points,color:color));points=[]
        case "n": points=[]
        default: failure="Artwork uses unsupported \(op) operations; use flattened import"
        }
        if points.count>768 || paths.count>128 { failure="Artwork exceeds 128 paths or 256 points per path" }
    }
}
func editableArtwork(_ source: URL) throws {
    let size=try source.resourceValues(forKeys:[.fileSizeKey]).fileSize ?? 0
    try demand(size <= 128*1024*1024,"Artwork exceeds 128 MiB")
    guard let pdf=CGPDFDocument(source as CFURL), !pdf.isEncrypted,let page=pdf.page(at:1) else { throw Failure("Editable Illustrator import requires PDF-compatible saving") }
    let bounds=page.getBoxRect(.cropBox)
    try demand(page.rotationAngle == 0 && bounds.width>0 && bounds.height>0 && bounds.width<=8192 && bounds.height<=8192,"Unsupported page dimensions or rotation")
    let state=LegacyVectorScan(bounds)
    guard let table=CGPDFOperatorTableCreate() else { throw Failure("Cannot create vector reader") }
    defer { CGPDFOperatorTableRelease(table) }
    CGPDFOperatorTableSetCallback(table,"q",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("q",scanner) } })
    CGPDFOperatorTableSetCallback(table,"Q",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("Q",scanner) } })
    CGPDFOperatorTableSetCallback(table,"cm",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("cm",scanner) } })
    CGPDFOperatorTableSetCallback(table,"rg",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("rg",scanner) } })
    CGPDFOperatorTableSetCallback(table,"g",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("g",scanner) } })
    CGPDFOperatorTableSetCallback(table,"m",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("m",scanner) } })
    CGPDFOperatorTableSetCallback(table,"l",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("l",scanner) } })
    CGPDFOperatorTableSetCallback(table,"c",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("c",scanner) } })
    CGPDFOperatorTableSetCallback(table,"v",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("v",scanner) } })
    CGPDFOperatorTableSetCallback(table,"y",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("y",scanner) } })
    CGPDFOperatorTableSetCallback(table,"re",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("re",scanner) } })
    CGPDFOperatorTableSetCallback(table,"h",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("h",scanner) } })
    CGPDFOperatorTableSetCallback(table,"f",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("f",scanner) } })
    CGPDFOperatorTableSetCallback(table,"F",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("F",scanner) } })
    CGPDFOperatorTableSetCallback(table,"f*",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("f*",scanner) } })
    CGPDFOperatorTableSetCallback(table,"n",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("n",scanner) } })
    CGPDFOperatorTableSetCallback(table,"S",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("S",scanner) } })
    CGPDFOperatorTableSetCallback(table,"s",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("s",scanner) } })
    CGPDFOperatorTableSetCallback(table,"B",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("B",scanner) } })
    CGPDFOperatorTableSetCallback(table,"B*",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("B*",scanner) } })
    CGPDFOperatorTableSetCallback(table,"b",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("b",scanner) } })
    CGPDFOperatorTableSetCallback(table,"b*",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("b*",scanner) } })
    CGPDFOperatorTableSetCallback(table,"W",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("W",scanner) } })
    CGPDFOperatorTableSetCallback(table,"W*",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("W*",scanner) } })
    CGPDFOperatorTableSetCallback(table,"Do",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("Do",scanner) } })
    CGPDFOperatorTableSetCallback(table,"sh",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("sh",scanner) } })
    CGPDFOperatorTableSetCallback(table,"BT",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("BT",scanner) } })
    CGPDFOperatorTableSetCallback(table,"BI",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("BI",scanner) } })
    CGPDFOperatorTableSetCallback(table,"gs",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("gs",scanner) } })
    CGPDFOperatorTableSetCallback(table,"k",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("k",scanner) } })
    CGPDFOperatorTableSetCallback(table,"cs",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("cs",scanner) } })
    CGPDFOperatorTableSetCallback(table,"sc",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("sc",scanner) } })
    CGPDFOperatorTableSetCallback(table,"scn",{ scanner, info in if let info=info { Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("scn",scanner) } })
    // Register operators that must never be silently skipped by the bounded
    // path adapter. CoreGraphics ignores operators without callbacks, which
    // would otherwise let a page containing text, strokes, or alternate color
    // spaces produce an incomplete vector document.
    for op in ["ET","Tc","Tw","Tz","TL","Tf","Tr","Ts","Td","TD","Tm","T*","Tj","TJ","'","\"","G","RG","K","CS","SC","SCN","w","J","j","M","d","ri","i"] {
        CGPDFOperatorTableSetCallback(table,op,{ scanner, info in
            if let info=info {
                Unmanaged<LegacyVectorScan>.fromOpaque(info).takeUnretainedValue().run("unsupported PDF operator",scanner)
            }
        })
    }
    let stream=CGPDFContentStreamCreateWithPage(page)
    defer { CGPDFContentStreamRelease(stream) }
    let scanner=CGPDFScannerCreate(stream,table,Unmanaged.passUnretained(state).toOpaque())
    defer { CGPDFScannerRelease(scanner) }
    try demand(CGPDFScannerScan(scanner),"Cannot scan vector artwork")
    if let failure=state.failure { throw Failure(failure) }
    try demand(!state.paths.isEmpty && state.stack.isEmpty,"No supported filled paths or unbalanced graphics state")
    let result=LegacyVectorDocument(width:Int(ceil(bounds.width)),height:Int(ceil(bounds.height)),paths:state.paths)
    FileHandle.standardOutput.write(try JSONEncoder().encode(result))
}
