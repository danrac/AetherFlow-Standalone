// Bounded macOS encoding helper. No network, project mutation, or script evaluation.
// Legacy AVAssetWriter adaptor keeps the macOS 13 deployment target.
import Foundation
import AVFoundation
import VideoToolbox
import CoreGraphics
import CoreImage
import CoreVideo
import ImageIO
import Metal
import Darwin
import Dispatch

// Diagnostic only: decode one bounded JPEG through ImageIO and re-encode the
// resulting CGImage as PNG. This performs no CGContext draw or project color
// conversion; callers compare the decoded codes against independent paths.
func pdfJPEGImageIOPNG(_ source: URL) throws {
    let attributes = try FileManager.default.attributesOfItem(atPath: source.path)
    let sourceBytes = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
    try demand(sourceBytes > 0 && sourceBytes <= 512 * 1024, "JPEG diagnostic input exceeds its encoded-byte limit")
    guard let imageSource = CGImageSourceCreateWithURL(source as CFURL, nil),
          CGImageSourceGetCount(imageSource) == 1,
          let properties = CGImageSourceCopyPropertiesAtIndex(imageSource, 0, nil) as? [CFString: Any],
          let width = properties[kCGImagePropertyPixelWidth] as? Int,
          let height = properties[kCGImagePropertyPixelHeight] as? Int,
          width > 0, height > 0, width <= 8192, height <= 8192,
          width.multipliedReportingOverflow(by: height).overflow == false,
          width * height <= 16_777_216,
          let image = CGImageSourceCreateImageAtIndex(imageSource, 0, [
              kCGImageSourceShouldCache: false,
              kCGImageSourceShouldCacheImmediately: true,
              kCGImageSourceShouldAllowFloat: false,
          ] as CFDictionary),
          image.width == width, image.height == height else {
        throw Failure("ImageIO could not decode a bounded JPEG at its source dimensions")
    }
    let pngData = NSMutableData()
    guard let destination = CGImageDestinationCreateWithData(pngData, "public.png" as CFString, 1, nil) else {
        throw Failure("Cannot create a lossless ImageIO JPEG diagnostic PNG")
    }
    CGImageDestinationAddImage(destination, image, nil)
    try demand(CGImageDestinationFinalize(destination), "ImageIO JPEG diagnostic PNG encoding failed")
    try demand(pngData.length <= 1_000_000, "ImageIO JPEG diagnostic PNG exceeds its output limit")
    FileHandle.standardOutput.write(pngData as Data)
}

func pdfJPEGImageIOMetadata(_ source: URL) throws {
    let attributes = try FileManager.default.attributesOfItem(atPath: source.path)
    let sourceBytes = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
    try demand(sourceBytes > 0 && sourceBytes <= 512 * 1024, "JPEG metadata input exceeds its encoded-byte limit")
    guard let imageSource = CGImageSourceCreateWithURL(source as CFURL, nil),
          CGImageSourceGetCount(imageSource) == 1,
          let properties = CGImageSourceCopyPropertiesAtIndex(imageSource, 0, nil) as? [CFString: Any],
          let width = properties[kCGImagePropertyPixelWidth] as? Int,
          let height = properties[kCGImagePropertyPixelHeight] as? Int,
          let image = CGImageSourceCreateImageAtIndex(imageSource, 0, [
              kCGImageSourceShouldCache: false,
              kCGImageSourceShouldCacheImmediately: true,
              kCGImageSourceShouldAllowFloat: false,
          ] as CFDictionary),
          image.width == width, image.height == height else {
        throw Failure("ImageIO could not inspect the bounded JPEG source")
    }
    let provider = (image.dataProvider?.data as Data?) ?? Data()
    let colorSpace = image.colorSpace
    let metadata: [String: Any] = [
        "width": width,
        "height": height,
        "bitsPerComponent": image.bitsPerComponent,
        "bitsPerPixel": image.bitsPerPixel,
        "bytesPerRow": image.bytesPerRow,
        "alphaInfo": Int(image.alphaInfo.rawValue),
        "bitmapInfo": Int(image.bitmapInfo.rawValue),
        "colorSpaceModel": colorSpace.map { Int($0.model.rawValue) } ?? -1,
        "colorSpaceName": colorSpace?.name as String? ?? "",
        "providerBytes": provider.count,
        "providerHead": Array(provider.prefix(32)).map(Int.init),
    ]
    let output = try JSONSerialization.data(withJSONObject: metadata, options: [.sortedKeys])
    FileHandle.standardOutput.write(output)
}

// Source-preserving flattened artwork adapter. Never executes PostScript or Illustrator code.
func psdImageIOGPUDecode(_ source: URL, _ output: URL) throws {
    let attributes = try FileManager.default.attributesOfItem(atPath: source.path)
    let sourceBytes = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
    try demand(sourceBytes <= 512 * 1024 * 1024, "PSD exceeds the flattened decode budget")
    guard !FileManager.default.fileExists(atPath: output.path),
          let imageSource = CGImageSourceCreateWithURL(source as CFURL, nil),
          let properties = CGImageSourceCopyPropertiesAtIndex(imageSource, 0, nil) as? [CFString: Any],
          let width = properties[kCGImagePropertyPixelWidth] as? Int,
          let height = properties[kCGImagePropertyPixelHeight] as? Int else {
        throw Failure("Cannot read Photoshop merged composite")
    }
    let pixelCount = width.multipliedReportingOverflow(by: height)
    try demand(width > 0 && height > 0 && width <= 8192 && height <= 8192
        && !pixelCount.overflow && pixelCount.partialValue <= 16_777_216,
        "Photoshop composite exceeds decoded-image limits")
    guard let image = CGImageSourceCreateImageAtIndex(imageSource, 0, [
        kCGImageSourceShouldCache: false,
        kCGImageSourceShouldAllowFloat: true,
    ] as CFDictionary) else {
        throw Failure("Photoshop merged composite is unavailable")
    }
    let converter = try MoviePixelConverter(width: width, height: height, manageSourceColor: true)
    let rgba = try converter.rasterizeToStraightSRGBA8(image)
    try demand(rgba.count == pixelCount.partialValue * 4, "GPU Photoshop conversion returned an invalid buffer")
    var payload = Data([0x41, 0x46, 0x50, 0x53, 0x44, 0x31]) // AFPSD1
    var encodedWidth = UInt32(width).bigEndian
    var encodedHeight = UInt32(height).bigEndian
    withUnsafeBytes(of: &encodedWidth) { payload.append(contentsOf: $0) }
    withUnsafeBytes(of: &encodedHeight) { payload.append(contentsOf: $0) }
    payload.append(rgba)
    try payload.write(to: output, options: .atomic)
    var status: [String: Any] = [
        "status": "complete",
        "mode": "gpu-psd-decode",
        "width": width,
        "height": height,
    ]
    if ProcessInfo.processInfo.environment["AFS_PSD_GPU_TRACE"] == "1",
       pixelCount.partialValue <= 16 {
        let sourceBytes = try converter.captureSource()
        let sourceWords = sourceBytes.withUnsafeBytes { bytes in
            Array(bytes.bindMemory(to: UInt32.self)).map(Int.init)
        }
        let cgBytes = (image.dataProvider?.data as Data?) ?? Data()
        status["cgAlphaInfo"] = Int(image.alphaInfo.rawValue)
        status["cgBitmapInfo"] = Int(image.bitmapInfo.rawValue)
        status["cgBitsPerPixel"] = image.bitsPerPixel
        status["cgBitsPerComponent"] = image.bitsPerComponent
        status["cgBytesPerRow"] = image.bytesPerRow
        status["cgDataHead"] = Array(cgBytes.prefix(32)).map(Int.init)
        if let legacyThumbnail = CGImageSourceCreateThumbnailAtIndex(imageSource, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 1920,
            kCGImageSourceCreateThumbnailWithTransform: true,
        ] as CFDictionary) {
            let thumbnailBytes = (legacyThumbnail.dataProvider?.data as Data?) ?? Data()
            status["legacyThumbnailAlphaInfo"] = Int(legacyThumbnail.alphaInfo.rawValue)
            status["legacyThumbnailDataHead"] = Array(thumbnailBytes.prefix(32)).map(Int.init)
            let legacyCapture: (alphaInfo: Int, pixels: [Int], png: [Int])? = {
                () -> (alphaInfo: Int, pixels: [Int], png: [Int])? in
                var bytes = [UInt8](repeating: 0, count: width * height * 4)
                return bytes.withUnsafeMutableBytes { storage -> (alphaInfo: Int, pixels: [Int], png: [Int])? in
                    guard let context = CGContext(
                        data: storage.baseAddress,
                        width: width,
                        height: height,
                        bitsPerComponent: 8,
                        bytesPerRow: width * 4,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                    ) else {
                        return nil
                    }
                    context.draw(legacyThumbnail, in: CGRect(x: 0, y: 0, width: width, height: height))
                    guard let legacyImage = context.makeImage() else { return nil }
                    let legacyRaw = (legacyImage.dataProvider?.data as Data?) ?? Data()
                    let pngData = NSMutableData()
                    guard let destination = CGImageDestinationCreateWithData(
                        pngData,
                        "public.png" as CFString,
                        1,
                        nil
                    ) else {
                        return nil
                    }
                    CGImageDestinationAddImage(destination, legacyImage, nil)
                    guard CGImageDestinationFinalize(destination) else { return nil }
                    return (
                        Int(legacyImage.alphaInfo.rawValue),
                        Array(legacyRaw.prefix(32)).map { Int($0) },
                        Array((pngData as Data)).map { Int($0) }
                    )
                }
            }()
            if let legacyCapture {
                status["legacyAlphaInfo"] = legacyCapture.alphaInfo
                status["legacyContextBytes"] = legacyCapture.pixels
                status["legacyPng"] = legacyCapture.png
            }
        }
        status["ciSourceWords"] = sourceWords
        status["packedRgba"] = Array(rgba).map(Int.init)
    }
    let statusData = try JSONSerialization.data(withJSONObject: status, options: [.sortedKeys])
    FileHandle.standardOutput.write(statusData)
}

func artwork(_ source: URL, _ output: URL) throws {
    let ext=source.pathExtension.lowercased()
    let space=CGColorSpace(name:CGColorSpace.sRGB)!
    var image:CGImage?
    if ext == "ai" || ext == "pdf" {
        guard let pdf=CGPDFDocument(source as CFURL), !pdf.isEncrypted, let page=pdf.page(at:1) else {throw Failure("Illustrator requires PDF-compatible saving; legacy PostScript AI is unsupported")}
        let bounds=page.getBoxRect(.cropBox)
        try demand(bounds.width.isFinite && bounds.height.isFinite && bounds.width>0 && bounds.height>0 && bounds.width<=32768 && bounds.height<=32768,"Unsupported artwork dimensions")
        let scale=min(1, min(1920/bounds.width,1080/bounds.height))
        let w=max(1,Int(ceil(bounds.width*scale))),h=max(1,Int(ceil(bounds.height*scale)))
        guard let context=CGContext(data:nil,width:w,height:h,bitsPerComponent:8,bytesPerRow:w*4,space:space,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue) else {throw Failure("Cannot allocate artwork preview")}
        context.concatenate(page.getDrawingTransform(.cropBox,rect:CGRect(x:0,y:0,width:w,height:h),rotate:0,preserveAspectRatio:true))
        context.drawPDFPage(page);image=context.makeImage()
    } else {
        guard let input=CGImageSourceCreateWithURL(source as CFURL,nil),let props=CGImageSourceCopyPropertiesAtIndex(input,0,nil) as? [CFString:Any],let w=props[kCGImagePropertyPixelWidth] as? Int,let h=props[kCGImagePropertyPixelHeight] as? Int else {throw Failure("Cannot read Photoshop composite; save with Maximize Compatibility enabled")}
        try demand(w>0 && h>0 && w<=8192 && h<=8192 && w*h<=16_777_216,"Photoshop composite exceeds decoded-image limits")
        guard let decoded=CGImageSourceCreateThumbnailAtIndex(input,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,kCGImageSourceThumbnailMaxPixelSize:1920,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else {throw Failure("Photoshop merged composite is unavailable")}
        let scale=min(1, min(1920/Double(decoded.width),1080/Double(decoded.height)))
        let width=max(1,Int(Double(decoded.width)*scale)),height=max(1,Int(Double(decoded.height)*scale))
        guard let context=CGContext(data:nil,width:width,height:height,bitsPerComponent:8,bytesPerRow:width*4,space:space,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue) else {throw Failure("Cannot allocate Photoshop composite")}
        context.draw(decoded,in:CGRect(x:0,y:0,width:width,height:height));image=context.makeImage()
    }
    guard let image=image,let destination=CGImageDestinationCreateWithURL(output as CFURL,"public.png" as CFString,1,nil) else {throw Failure("Cannot write artwork preview")}
    CGImageDestinationAddImage(destination,image,nil)
    try demand(CGImageDestinationFinalize(destination),"Cannot finish artwork preview")
    print("{\"status\":\"complete\",\"mode\":\"flattened\"}")
}

// Test-only oracle bytes from the same pre-PNG Quartz bitmap context used by
// artwork(). This keeps coverage and premultiplied channel rounding observable.
func artworkPremultipliedPixels(_ source: URL) throws {
    let sourceSize = try source.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
    try demand(sourceSize <= 128 * 1024 * 1024, "Artwork diagnostic source exceeds 128 MiB")
    guard let pdf = CGPDFDocument(source as CFURL), !pdf.isEncrypted,
          let page = pdf.page(at: 1) else { throw Failure("Expected a PDF page") }
    let bounds = page.getBoxRect(.cropBox)
    try demand(bounds.width.isFinite && bounds.height.isFinite && bounds.width > 0 && bounds.height > 0 && bounds.width <= 32768 && bounds.height <= 32768, "Unsupported artwork dimensions")
    let scale = min(1, min(1920 / bounds.width, 1080 / bounds.height))
    let width = max(1, Int(ceil(bounds.width * scale)))
    let height = max(1, Int(ceil(bounds.height * scale)))
    try demand(width * height <= 4_194_304, "Artwork diagnostic exceeds the pixel bound")
    guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw Failure("Cannot allocate artwork diagnostic")
    }
    context.concatenate(page.getDrawingTransform(.cropBox, rect: CGRect(x: 0, y: 0, width: width, height: height), rotate: 0, preserveAspectRatio: true))
    context.drawPDFPage(page)
    context.flush()
    guard let pixels = context.data else { throw Failure("Missing artwork diagnostic pixels") }
    FileHandle.standardOutput.write(Data(bytes: pixels, count: width * height * 4))
}

struct Rational: Decodable { let num: Int64; let den: Int64 }
struct HDRDeliveryManifest:Decodable {let transfer:String;let referenceWhiteNits:Int;let signalPeakNits:Int;let hlgSystemGamma:Double?}
struct Manifest: Decodable { let status: String; let firstFrame: Int; let lastFrame: Int; let completedFrames: Int; let width: Int; let height: Int; let fps: Rational; let outputColorProfile: String?; let movieIntermediateDepth: Int?; let hdrDelivery:HDRDeliveryManifest? }
struct Failure: Error, CustomStringConvertible { let description: String; init(_ s: String) { description = s } }
func demand(_ condition: Bool, _ message: String) throws { if !condition { throw Failure(message) } }

final class MoviePixelConverter {
    private struct Parameters {
        var width: UInt32
        var height: UInt32
        var preserveAlpha: UInt32
        var useSRGB: UInt32
        var legacyPsdAlphaRoundTrip: UInt32
    }

    private static let shader = #"""
#include <metal_stdlib>
using namespace metal;

struct Parameters {
    uint width;
    uint height;
    uint preserveAlpha;
    uint useSRGB;
    uint legacyPsdAlphaRoundTrip;
};

float encode_transfer(float value, constant Parameters& parameters) {
    float x = clamp(value, 0.0f, 1.0f);
    if (parameters.useSRGB != 0u) {
        return x <= 0.0031308f ? 12.92f * x : 1.055f * pow(x, 1.0f / 2.4f) - 0.055f;
    }
    return x < 0.018f ? 4.5f * x : 1.099f * pow(x, 0.45f) - 0.099f;
}

float decode_srgb(float value) {
    float x = clamp(value, 0.0f, 1.0f);
    return x <= 0.04045f ? x / 12.92f : pow((x + 0.055f) / 1.055f, 2.4f);
}

kernel void convert_movie_pixels(
    texture2d<float, access::read> source [[texture(0)]],
    texture2d<float, access::write> destination [[texture(1)]],
    constant Parameters& parameters [[buffer(0)]],
    uint2 position [[thread_position_in_grid]]) {
    if (position.x >= parameters.width || position.y >= parameters.height) return;
    // Core Image's Metal texture origin is bottom-left, while Core Video and
    // ImageIO buffers are addressed from the top row.
    uint2 sourcePosition = uint2(position.x, parameters.height - 1u - position.y);
    float4 pixel = source.read(sourcePosition);
    float alpha = clamp(pixel.a, 0.0f, 1.0f);
    float divisor = alpha > 0.0f ? alpha : 1.0f;
    // Core Image is configured without color management, so the source is
    // premultiplied encoded PNG RGB. Decode and premultiply in linear light on
    // the GPU to avoid ColorSync doing a CPU-side pixel conversion.
    float3 encoded = clamp(pixel.rgb / divisor, 0.0f, 1.0f);
    float3 straightLinear = float3(
        decode_srgb(encoded.r),
        decode_srgb(encoded.g),
        decode_srgb(encoded.b));
    float3 linear = parameters.preserveAlpha != 0u
        ? straightLinear
        : straightLinear * alpha;
    float3 encodedOutput = float3(
        encode_transfer(linear.r, parameters),
        encode_transfer(linear.g, parameters),
        encode_transfer(linear.b, parameters));
    float outputAlpha = parameters.preserveAlpha != 0u ? alpha : 1.0f;
    if (parameters.legacyPsdAlphaRoundTrip != 0u) {
        // Preserve the old ImageIO-thumbnail + premultiplied CGContext + PNG
        // route's 8-bit premultiply/unpremultiply rounding on the GPU.
        float alpha8 = floor(clamp(outputAlpha, 0.0f, 1.0f) * 255.0f + 0.5f);
        float3 encoded8 = floor(clamp(encodedOutput, 0.0f, 1.0f) * 255.0f + 0.5f);
        float3 premultiplied8 = floor(encoded8 * alpha8 / 255.0f + 0.5f);
        float3 legacyStraight8 = alpha8 > 0.0f
            ? floor(premultiplied8 * 255.0f / alpha8 + 0.5f)
            : float3(0.0f);
        destination.write(float4(legacyStraight8 / 255.0f, alpha8 / 255.0f), position);
        return;
    }
    destination.write(float4(encodedOutput, outputAlpha), position);
}
"""#

    let device: MTLDevice
    private let queue: MTLCommandQueue
    private let pipeline: MTLComputePipelineState
    private let ciContext: CIContext
    private let managesSourceColor: Bool
    private let textureCache: CVMetalTextureCache
    private let sourceTexture: MTLTexture
    private let width: Int
    private let height: Int

    init(width: Int, height: Int, manageSourceColor: Bool = false) throws {
        guard let device = MTLCreateSystemDefaultDevice() else {
            throw Failure("GPU movie conversion unavailable: Metal device not found")
        }
        guard let queue = device.makeCommandQueue() else {
            throw Failure("GPU movie conversion unavailable: Metal command queue creation failed")
        }
        let library: MTLLibrary
        do {
            library = try device.makeLibrary(source: Self.shader, options: nil)
        } catch {
            throw Failure("GPU movie conversion shader failed: \(error)")
        }
        guard let function = library.makeFunction(name: "convert_movie_pixels") else {
            throw Failure("GPU movie conversion shader entry point is missing")
        }
        let pipeline: MTLComputePipelineState
        do {
            pipeline = try device.makeComputePipelineState(function: function)
        } catch {
            throw Failure("GPU movie conversion pipeline failed: \(error)")
        }
        let colorOptions: [CIContextOption: Any]
        if manageSourceColor {
            let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!
            colorOptions = [
                .workingColorSpace: sRGB,
                .outputColorSpace: sRGB,
                .workingFormat: CIFormat.RGBAf,
                .useSoftwareRenderer: false,
            ]
        } else {
            colorOptions = [
                .workingColorSpace: NSNull(),
                .outputColorSpace: NSNull(),
                .workingFormat: CIFormat.RGBAf,
                .useSoftwareRenderer: false,
            ]
        }
        let ciContext = CIContext(mtlDevice: device, options: colorOptions)
        var optionalCache: CVMetalTextureCache?
        let cacheStatus = CVMetalTextureCacheCreate(kCFAllocatorDefault, nil, device, nil, &optionalCache)
        guard cacheStatus == kCVReturnSuccess, let textureCache = optionalCache else {
            throw Failure("GPU movie conversion unavailable: Metal texture cache creation failed")
        }
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .rgba32Float,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.storageMode = .private
        descriptor.usage = [.shaderRead, .shaderWrite, .renderTarget]
        guard let sourceTexture = device.makeTexture(descriptor: descriptor) else {
            throw Failure("GPU movie conversion source texture allocation failed")
        }
        self.device = device
        self.queue = queue
        self.pipeline = pipeline
        self.ciContext = ciContext
        self.managesSourceColor = manageSourceColor
        self.textureCache = textureCache
        self.sourceTexture = sourceTexture
        self.width = width
        self.height = height
    }

    func convert(_ image: CGImage, to pixelBuffer: CVPixelBuffer, preserveAlpha: Bool, useSRGB: Bool) throws -> CVMetalTexture {
        try demand(image.width == width && image.height == height, "GPU movie conversion frame dimensions changed")
        let input = CIImage(cgImage: image, options: [.colorSpace: NSNull()])
        return try convert(input, to: pixelBuffer, preserveAlpha: preserveAlpha, useSRGB: useSRGB,
            renderColorSpace: CGColorSpaceCreateDeviceRGB())
    }

    func convert(_ input: CIImage, to pixelBuffer: CVPixelBuffer, preserveAlpha: Bool, useSRGB: Bool,
                 renderColorSpace: CGColorSpace) throws -> CVMetalTexture {
        try demand(Int(input.extent.width) == width && Int(input.extent.height) == height,
            "GPU movie conversion frame dimensions changed")
        let rect = CGRect(x: 0, y: 0, width: width, height: height)
        guard let commandBuffer = queue.makeCommandBuffer() else {
            throw Failure("GPU movie conversion command buffer creation failed")
        }
        ciContext.render(input, to: sourceTexture, commandBuffer: commandBuffer, bounds: rect, colorSpace: renderColorSpace)

        var optionalTexture: CVMetalTexture?
        let textureStatus = CVMetalTextureCacheCreateTextureFromImage(
            kCFAllocatorDefault,
            textureCache,
            pixelBuffer,
            [kCVMetalTextureUsage as String: MTLTextureUsage.shaderWrite.rawValue] as CFDictionary,
            .bgra8Unorm,
            width,
            height,
            0,
            &optionalTexture
        )
        guard textureStatus == kCVReturnSuccess,
              let cvTexture = optionalTexture,
              let destination = CVMetalTextureGetTexture(cvTexture) else {
            throw Failure("GPU movie conversion output texture creation failed")
        }
        guard let encoder = commandBuffer.makeComputeCommandEncoder() else {
            throw Failure("GPU movie conversion compute encoder creation failed")
        }
        var parameters = Parameters(
            width: UInt32(width),
            height: UInt32(height),
            preserveAlpha: preserveAlpha ? 1 : 0,
            useSRGB: useSRGB ? 1 : 0,
            legacyPsdAlphaRoundTrip: 0
        )
        encoder.setComputePipelineState(pipeline)
        encoder.setTexture(sourceTexture, index: 0)
        encoder.setTexture(destination, index: 1)
        encoder.setBytes(&parameters, length: MemoryLayout<Parameters>.stride, index: 0)
        let executionWidth = pipeline.threadExecutionWidth
        let executionHeight = max(1, pipeline.maxTotalThreadsPerThreadgroup / executionWidth)
        encoder.dispatchThreads(
            MTLSize(width: width, height: height, depth: 1),
            threadsPerThreadgroup: MTLSize(width: executionWidth, height: executionHeight, depth: 1)
        )
        encoder.endEncoding()
        commandBuffer.commit()
        commandBuffer.waitUntilCompleted()
        try demand(commandBuffer.status == .completed, "GPU movie conversion failed: \(commandBuffer.error?.localizedDescription ?? "command buffer did not complete")")
        withExtendedLifetime(cvTexture) {}
        return cvTexture
    }

    /// Preserve encoded PNG16 samples through RGBA32F CI import and the
    /// existing Metal transfer/alpha converter. Write a full 16-bit UNORM
    /// target; the CPU only rearranges lossless channel/byte order for
    /// AVFoundation's native kCVPixelFormatType_64ARGB input.
    func convertHighPrecision(_ image: CGImage, to pixelBuffer: CVPixelBuffer, preserveAlpha: Bool, useSRGB: Bool) throws {
        try demand(image.width == width && image.height == height && image.bitsPerComponent == 16, "High precision movie requires exact PNG16 samples")
        try demand(CVPixelBufferGetPixelFormatType(pixelBuffer) == kCVPixelFormatType_64ARGB, "High precision 64ARGB video input unavailable")
        let input = CIImage(cgImage: image, options: [.colorSpace: NSNull()])
        let rect = CGRect(x: 0, y: 0, width: width, height: height)
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat:.rgba16Unorm,width:width,height:height,mipmapped:false)
        descriptor.storageMode = .private
        descriptor.usage = [.shaderWrite,.shaderRead]
        guard let destination = device.makeTexture(descriptor:descriptor),let commandBuffer=queue.makeCommandBuffer() else {throw Failure("High precision GPU movie destination allocation failed")}
        ciContext.render(input,to:sourceTexture,commandBuffer:commandBuffer,bounds:rect,colorSpace:CGColorSpaceCreateDeviceRGB())
        guard let encoder=commandBuffer.makeComputeCommandEncoder() else {throw Failure("High precision GPU movie encoder creation failed")}
        var parameters=Parameters(width:UInt32(width),height:UInt32(height),preserveAlpha:preserveAlpha ? 1:0,useSRGB:useSRGB ? 1:0,legacyPsdAlphaRoundTrip:0)
        encoder.setComputePipelineState(pipeline);encoder.setTexture(sourceTexture,index:0);encoder.setTexture(destination,index:1)
        encoder.setBytes(&parameters,length:MemoryLayout<Parameters>.stride,index:0)
        let w=pipeline.threadExecutionWidth,h=max(1,pipeline.maxTotalThreadsPerThreadgroup/w)
        encoder.dispatchThreads(MTLSize(width:width,height:height,depth:1),threadsPerThreadgroup:MTLSize(width:w,height:h,depth:1))
        encoder.endEncoding();commandBuffer.commit();commandBuffer.waitUntilCompleted()
        try demand(commandBuffer.status == .completed,"High precision GPU movie transfer failed")
        let bytes=try captureTexture(destination,bytesPerPixel:8)
        try demand(bytes.count==width*height*8,"Invalid high precision GPU frame")
        try demand(CVPixelBufferLockBaseAddress(pixelBuffer,[]) == kCVReturnSuccess,"Cannot lock high precision video buffer")
        defer{CVPixelBufferUnlockBaseAddress(pixelBuffer,[])}
        guard let base=CVPixelBufferGetBaseAddress(pixelBuffer) else {throw Failure("No high precision video buffer memory")}
        let stride=CVPixelBufferGetBytesPerRow(pixelBuffer)
        try demand(stride>=width*8,"Invalid high precision video buffer stride")
        bytes.withUnsafeBytes { raw in
            let source=raw.bindMemory(to:UInt8.self)
            for y in 0..<height {
                let row=base.advanced(by:y*stride).assumingMemoryBound(to:UInt8.self)
                for x in 0..<width {
                    let i=(y*width+x)*8,j=x*8
                    row[j]=source[i+7];row[j+1]=source[i+6]
                    row[j+2]=source[i+1];row[j+3]=source[i]
                    row[j+4]=source[i+3];row[j+5]=source[i+2]
                    row[j+6]=source[i+5];row[j+7]=source[i+4]
                }
            }
        }
    }

    func rasterizeToStraightSRGBA8(_ image: CGImage) throws -> Data {
        try demand(managesSourceColor, "Profile-aware artwork conversion requires a color-managed GPU context")
        try demand(image.width == width && image.height == height, "PSD decoder dimensions changed")
        let rect = CGRect(x: 0, y: 0, width: width, height: height)
        let input = CIImage(cgImage: image)
        guard let commandBuffer = queue.makeCommandBuffer() else {
            throw Failure("GPU artwork conversion command buffer creation failed")
        }
        let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!
        ciContext.render(input, to: sourceTexture, commandBuffer: commandBuffer, bounds: rect, colorSpace: sRGB)
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .rgba8Unorm,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.storageMode = .private
        descriptor.usage = [.shaderRead, .shaderWrite]
        guard let destination = device.makeTexture(descriptor: descriptor),
              let encoder = commandBuffer.makeComputeCommandEncoder() else {
            throw Failure("GPU artwork output texture allocation failed")
        }
        var parameters = Parameters(
            width: UInt32(width),
            height: UInt32(height),
            preserveAlpha: 1,
            useSRGB: 1,
            legacyPsdAlphaRoundTrip: 1
        )
        encoder.setComputePipelineState(pipeline)
        encoder.setTexture(sourceTexture, index: 0)
        encoder.setTexture(destination, index: 1)
        encoder.setBytes(&parameters, length: MemoryLayout<Parameters>.stride, index: 0)
        let executionWidth = pipeline.threadExecutionWidth
        let executionHeight = max(1, pipeline.maxTotalThreadsPerThreadgroup / executionWidth)
        encoder.dispatchThreads(
            MTLSize(width: width, height: height, depth: 1),
            threadsPerThreadgroup: MTLSize(width: executionWidth, height: executionHeight, depth: 1)
        )
        encoder.endEncoding()
        commandBuffer.commit()
        commandBuffer.waitUntilCompleted()
        let completionError = commandBuffer.error?.localizedDescription ?? "command buffer did not complete"
        try demand(commandBuffer.status == .completed, "GPU artwork conversion failed: \(completionError)")
        return try captureTexture(destination, bytesPerPixel: 4)
    }

    func captureTexture(_ texture: MTLTexture, bytesPerPixel: Int) throws -> Data {
        let packedRowBytes = width * bytesPerPixel
        let alignedRowBytes = (packedRowBytes + 255) & ~255
        let bufferSize = alignedRowBytes * height
        guard let staging = device.makeBuffer(length: bufferSize, options: .storageModeShared),
              let commandBuffer = queue.makeCommandBuffer(),
              let blit = commandBuffer.makeBlitCommandEncoder() else {
            throw Failure("GPU movie test readback setup failed")
        }
        blit.copy(
            from: texture,
            sourceSlice: 0,
            sourceLevel: 0,
            sourceOrigin: MTLOrigin(x: 0, y: 0, z: 0),
            sourceSize: MTLSize(width: width, height: height, depth: 1),
            to: staging,
            destinationOffset: 0,
            destinationBytesPerRow: alignedRowBytes,
            destinationBytesPerImage: bufferSize
        )
        blit.endEncoding()
        commandBuffer.commit()
        commandBuffer.waitUntilCompleted()
        try demand(commandBuffer.status == .completed, "GPU movie test readback failed: \(commandBuffer.error?.localizedDescription ?? "command buffer did not complete")")
        var result = Data(capacity: packedRowBytes * height)
        let memory = staging.contents().assumingMemoryBound(to: UInt8.self)
        for row in 0..<height {
            result.append(memory.advanced(by: row * alignedRowBytes), count: packedRowBytes)
        }
        return result
    }

    func captureSource() throws -> Data {
        try captureTexture(sourceTexture, bytesPerPixel: 16)
    }
}

// Explicit HDR delivery, separate from SDR conversion. Input is genuine
// straight scene-linear Rec.2020 EXR32. CI imports as premultiplied linear
// RGBA32F (black flatten). One Metal thread owns each 2x2 Y/CbCr block.
final class HDRMovieConverter {
    private struct Params {var width:UInt32;var height:UInt32;var hlg:UInt32}
    private static let shader = #"""
#include <metal_stdlib>
using namespace metal;
struct Params {uint width;uint height;uint hlg;};
float pq(float nits) {
    float p=pow(max(nits,0.0f)/10000.0f,2610.0f/16384.0f);
    return pow((3424.0f/4096.0f+(2413.0f/128.0f)*p)/(1.0f+(2392.0f/128.0f)*p),2523.0f/32.0f);
}
float hlgOETF(float v) {
    float a=0.17883277f;
    float b=1.0f-4.0f*a;
    float c=0.5f-a*log(4.0f*a);
    return v<=1.0f/12.0f?sqrt(3.0f*max(v,0.0f)):a*log(12.0f*v-b)+c;
}
float3 hdrSignal(float4 pixel,uint hlg,device atomic_uint *validation) {
    float3 rgb=pixel.rgb;
    if(!all(isfinite(pixel))||pixel.a<0.0f||pixel.a>1.00001f) {
        atomic_fetch_or_explicit(validation,1u,memory_order_relaxed); return float3(0);
    }
    // Tiny negative matrix/codec rounding is tolerated; material
    // out-of-target gamut negatives refuse, rather than silently clip.
    float tol=0.00001f*max(1.0f,max(rgb.x,max(rgb.y,rgb.z)));
    if(any(rgb< -tol)) {atomic_fetch_or_explicit(validation,2u,memory_order_relaxed);return float3(0);}
    rgb=max(rgb,float3(0));
    if(hlg==0u) {
        float3 nits=rgb*203.0f;
        if(any(nits>10000.01f)){atomic_fetch_or_explicit(validation,4u,memory_order_relaxed);return float3(0);}
        nits=min(nits,float3(10000.0f));
        return float3(pq(nits.x),pq(nits.y),pq(nits.z));
    }
    // Inverse of the native HLG source model: assumed 1000 nit
    // reference display, 1.2 system gamma, 203 nit working white.
    float3 display=rgb*(203.0f/1000.0f);
    float luminance=dot(display,float3(0.2627f,0.6780f,0.0593f));
    if(luminance<=0.0f) return float3(0);
    float3 scene=display/pow(luminance,1.0f-1.0f/1.2f);
    if(any(scene>1.00001f)){atomic_fetch_or_explicit(validation,8u,memory_order_relaxed);return float3(0);}
    scene=min(scene,float3(1));
    return float3(hlgOETF(scene.x),hlgOETF(scene.y),hlgOETF(scene.z));
}
kernel void encode_hdr_main10(texture2d<float,access::read> src [[texture(0)]],
    texture2d<float,access::write> yPlane [[texture(1)]],
    texture2d<float,access::write> uvPlane [[texture(2)]],
    constant Params &p [[buffer(0)]],device atomic_uint *validation [[buffer(1)]],
    uint2 block [[thread_position_in_grid]]) {
    if(block.x>=p.width/2u||block.y>=p.height/2u)return;
    float2 chroma=float2(0);
    for(uint dy=0;dy<2;dy++)for(uint dx=0;dx<2;dx++){
        uint2 pos=block*2u+uint2(dx,dy);
        float3 c=hdrSignal(src.read(uint2(pos.x,p.height-1u-pos.y)),p.hlg,validation);
        float y=dot(c,float3(0.2627f,0.6780f,0.0593f));
        chroma+=float2((c.b-y)/(2.0f*(1.0f-0.0593f)),(c.r-y)/(2.0f*(1.0f-0.2627f)));
        float code=round(64.0f+876.0f*y);
        yPlane.write(float4(code*64.0f/65535.0f,0,0,1),pos);
    }
    float2 code=round(float2(512.0f)+896.0f*(chroma/4.0f));
    uvPlane.write(float4(code*64.0f/65535.0f,0,1),block);
}
"""#
    private let device:MTLDevice
    private let queue:MTLCommandQueue
    private let pipeline:MTLComputePipelineState
    private let ci:CIContext
    private let source:MTLTexture
    private let cache:CVMetalTextureCache
    private let validation:MTLBuffer
    private let width:Int
    private let height:Int
    init(width:Int,height:Int)throws {
        guard let device=MTLCreateSystemDefaultDevice(),let queue=device.makeCommandQueue() else{throw Failure("HDR conversion requires native Metal")}
        let library=try device.makeLibrary(source:Self.shader,options:nil)
        guard let f=library.makeFunction(name:"encode_hdr_main10")else{throw Failure("HDR compute entrypoint missing")}
        let pipeline=try device.makeComputePipelineState(function:f)
        let desc=MTLTextureDescriptor.texture2DDescriptor(pixelFormat:.rgba32Float,width:width,height:height,mipmapped:false)
        desc.storageMode = .private;desc.usage=[.shaderRead,.shaderWrite,.renderTarget]
        guard let source=device.makeTexture(descriptor:desc),let validation=device.makeBuffer(length:4,options:.storageModeShared)else{throw Failure("HDR source or validation buffer allocation failed")}
        var opt:CVMetalTextureCache?
        try demand(CVMetalTextureCacheCreate(kCFAllocatorDefault,nil,device,nil,&opt)==kCVReturnSuccess,"HDR CVMetal texture cache failed")
        guard let cache=opt else{throw Failure("HDR CVMetal texture cache unavailable")}
        self.device=device;self.queue=queue;self.pipeline=pipeline;self.source=source;self.cache=cache;self.validation=validation;self.width=width;self.height=height
        ci=CIContext(mtlDevice:device,options:[.workingColorSpace:NSNull(),.outputColorSpace:NSNull(),.workingFormat:CIFormat.RGBAf,.useSoftwareRenderer:false])
    }
    func convert(_ image:CGImage,to buffer:CVPixelBuffer,hlg:Bool)throws{
        try demand(image.width==width&&image.height==height&&image.bitsPerComponent==32&&image.bitmapInfo.contains(.floatComponents),"HDR delivery requires genuine float EXR32 source samples")
        try demand(CVPixelBufferGetPixelFormatType(buffer)==kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange&&CVPixelBufferGetPlaneCount(buffer)==2,"HDR native Main10 P010 input unavailable")
        let ciImage=CIImage(cgImage:image,options:[.colorSpace:NSNull()]);guard let command=queue.makeCommandBuffer()else{throw Failure("HDR command buffer unavailable")}
        ci.render(ciImage,to:source,commandBuffer:command,bounds:CGRect(x:0,y:0,width:width,height:height),colorSpace:CGColorSpaceCreateDeviceRGB())
        let attrs=[kCVMetalTextureUsage as String:MTLTextureUsage.shaderWrite.rawValue] as CFDictionary
        var yOpt:CVMetalTexture?,uvOpt:CVMetalTexture?
        try demand(CVMetalTextureCacheCreateTextureFromImage(kCFAllocatorDefault,cache,buffer,attrs,.r16Unorm,width,height,0,&yOpt)==kCVReturnSuccess,"HDR P010 luma texture unavailable")
        try demand(CVMetalTextureCacheCreateTextureFromImage(kCFAllocatorDefault,cache,buffer,attrs,.rg16Unorm,width/2,height/2,1,&uvOpt)==kCVReturnSuccess,"HDR P010 chroma texture unavailable")
        guard let yCV=yOpt,let uvCV=uvOpt,let y=CVMetalTextureGetTexture(yCV),let uv=CVMetalTextureGetTexture(uvCV),let encoder=command.makeComputeCommandEncoder()else{throw Failure("HDR P010 compute unavailable")}
        validation.contents().assumingMemoryBound(to:UInt32.self).pointee=0
        var params=Params(width:UInt32(width),height:UInt32(height),hlg:hlg ? 1:0)
        encoder.setComputePipelineState(pipeline);encoder.setTexture(source,index:0);encoder.setTexture(y,index:1);encoder.setTexture(uv,index:2)
        encoder.setBytes(&params,length:MemoryLayout<Params>.stride,index:0);encoder.setBuffer(validation,offset:0,index:1)
        let group=pipeline.threadExecutionWidth
        encoder.dispatchThreads(MTLSize(width:width/2,height:height/2,depth:1),threadsPerThreadgroup:MTLSize(width:group,height:max(1,pipeline.maxTotalThreadsPerThreadgroup/group),depth:1))
        encoder.endEncoding();command.commit();command.waitUntilCompleted()
        try demand(command.status == .completed,"Native HDR transfer compute failed: \(command.error?.localizedDescription ?? "unknown")")
        let flags=validation.contents().assumingMemoryBound(to:UInt32.self).pointee
        try demand((flags&1)==0,"HDR source has invalid nonfinite pixels or alpha")
        try demand((flags&2)==0,"HDR source contains negative out-of-Rec.2020 gamut radiance; explicitly correct gamut before export")
        try demand((flags&4)==0,"HDR PQ radiance exceeds 10000 nit signal ceiling; no silent clipping")
        try demand((flags&8)==0,"HDR HLG radiance exceeds assumed 1000 nit gamma-1.2 domain; no silent clipping")
        withExtendedLifetime(yCV){};withExtendedLifetime(uvCV){}
    }
}

func encode(_ directory: URL, _ destination: URL, _ codec: String = "h264", _ profile: String = "legacy") async throws {
    try demand(["legacy","srgb","rec709","display-p3","rec2020-pq","rec2020-hlg"].contains(profile),"Unsupported output movie color profile")
    let videoCodec: AVVideoCodecType
    switch codec {
    case "h264": videoCodec = .h264
    case "hevc", "hevc-pq", "hevc-hlg": videoCodec = .hevc
    case "prores422", "prores422-high": videoCodec = .proRes422
    case "prores4444", "prores4444-high": videoCodec = .proRes4444
    default: throw Failure("Unsupported video codec")
    }
    let hdr = codec == "hevc-pq" || codec == "hevc-hlg"
    let hlg = codec == "hevc-hlg"
    let highBit = codec == "prores422-high" || codec == "prores4444-high"
    let prores = codec == "prores422" || codec == "prores4444" || highBit
    let alpha = codec == "prores4444" || codec == "prores4444-high"
    let data = try Data(contentsOf: directory.appendingPathComponent("manifest.json"))
    try demand(data.count <= 1_048_576, "Manifest exceeds limit")
    let m = try JSONDecoder().decode(Manifest.self, from: data)
    if hdr{
        try demand(profile==(hlg ? "rec2020-hlg":"rec2020-pq"),"Matching explicit HDR codec and profile required")
        guard let info=m.hdrDelivery else{throw Failure("Explicit HDR reference manifest required")}
        try demand(m.outputColorProfile=="linear2020"&&m.movieIntermediateDepth==32&&info.transfer==(hlg ? "hlg":"pq")&&info.referenceWhiteNits==203&&info.signalPeakNits==(hlg ? 1000:10000)&&(hlg ? abs((info.hlgSystemGamma ?? 0)-1.2)<0.00001:info.hlgSystemGamma==nil),"HDR delivery requires exact linear Rec.2020 EXR32/reference-light contract")
    }else if highBit {
        try demand(m.hdrDelivery==nil && profile != "rec2020-pq" && profile != "rec2020-hlg","HDR profile requires Main10 HDR codec")
        let intermediate=profile=="display-p3" ? "display-p3":"srgb"
        try demand(m.movieIntermediateDepth == 16 && m.outputColorProfile==intermediate,"High precision ProRes requires explicit matching target-gamut PNG16 intermediate manifest")
    }else{
        try demand(m.hdrDelivery==nil && profile != "display-p3" && profile != "rec2020-pq" && profile != "rec2020-hlg","Wide gamut or HDR profile requires matching explicit codec")
        try demand(m.movieIntermediateDepth == nil || m.movieIntermediateDepth == 8,"Legacy movie codec requires PNG8 intermediate")
        if let intermediate=m.outputColorProfile {try demand(intermediate == "srgb","Movie encoder requires sRGB PNG8 intermediates")}
        if profile != "legacy" {try demand(m.outputColorProfile == "srgb","Explicit movie profiles require sRGB PNG8 intermediates")}
    }
    try demand(m.firstFrame >= 0 && m.lastFrame >= m.firstFrame && m.lastFrame <= 216_000, "Invalid frame range")
    try demand(m.status == "complete" && m.completedFrames == m.lastFrame-m.firstFrame+1 && (1...3600).contains(m.completedFrames), "A complete bounded sequence is required")
    try demand(m.width > 0 && m.height > 0 && m.width <= 4096 && m.height <= 4096 && m.width*m.height <= 2_073_600, "Unsupported dimensions")
    try demand(m.width % 2 == 0 && m.height % 2 == 0, "Video encoding requires even dimensions; PNG frames are preserved")
    try demand(m.fps.num > 0 && m.fps.num <= Int64(Int32.max) && m.fps.den > 0 && m.fps.den <= Int64(Int32.max), "Unsupported frame rate")
    try demand(!FileManager.default.fileExists(atPath: destination.path), "Output already exists")
    let writer = try AVAssetWriter(outputURL: destination, fileType: prores ? .mov : .mp4)
    let snapshot=directory.appendingPathComponent("Source.aetherflow.json")
    if FileManager.default.fileExists(atPath:snapshot.path), let doc=try? sourceDocument(snapshot), let extensions=doc["extensions"] as? [String:Any], let origin=extensions["org.aetherflow.render-origin"] as? [String:Any] {
        // Keep the original JSON four-field locator in Description for
        // previous AetherFlow readers. The versioned XML packet is separate.
        let legacy=origin.filter { ["format","version","project_path","composition"].contains($0.key) }
        let data=try JSONSerialization.data(withJSONObject:legacy,options:[.sortedKeys])
        if data.count<=8192,let text=String(data:data,encoding:.utf8) {
            let item=AVMutableMetadataItem();item.identifier = .quickTimeMetadataDescription;item.value=text as NSString;item.extendedLanguageTag="und"
            var items:[AVMetadataItem]=[item]
            let xmlURL=directory.appendingPathComponent("RenderOrigin.xmp")
            if let attrs=try? FileManager.default.attributesOfItem(atPath:xmlURL.path),
                let length=attrs[.size] as? NSNumber,length.intValue<=32768,
                let xml=try? String(contentsOf:xmlURL,encoding:.utf8),xml.utf8.count<=32768,
                xml.contains("urn:aetherflow:render-origin:2") {
                let xmp=AVMutableMetadataItem();xmp.identifier = .quickTimeMetadataComment;xmp.value=xml as NSString;xmp.extendedLanguageTag="und"
                items.append(xmp)
            }
            writer.metadata=items
        }
    }

    let primaries = hdr ? AVVideoColorPrimaries_ITU_R_2020:(profile=="display-p3" ? AVVideoColorPrimaries_P3_D65:AVVideoColorPrimaries_ITU_R_709_2)
    let matrix=hdr ? AVVideoYCbCrMatrix_ITU_R_2020:AVVideoYCbCrMatrix_ITU_R_709_2
    var transfer = AVVideoTransferFunction_ITU_R_709_2
    var usesSRGB = false
    if hdr{transfer=hlg ? AVVideoTransferFunction_ITU_R_2100_HLG:AVVideoTransferFunction_SMPTE_ST_2084_PQ}
    else if profile != "rec709" {
        if #available(macOS 15.0, *) { transfer = AVVideoTransferFunction_IEC_sRGB; usesSRGB = true }
        else if profile == "srgb" || profile == "display-p3" { throw Failure("Explicit sRGB transfer movie requires macOS 15 or later") }
    }
    writer.movieTimeScale = Int32(m.fps.num)
    var settings: [String:Any] = [AVVideoCodecKey:videoCodec, AVVideoWidthKey:m.width, AVVideoHeightKey:m.height,
        AVVideoColorPropertiesKey:[AVVideoColorPrimariesKey:primaries, AVVideoTransferFunctionKey:transfer, AVVideoYCbCrMatrixKey:matrix]]
    if hdr{settings[AVVideoCompressionPropertiesKey]=[AVVideoProfileLevelKey:kVTProfileLevel_HEVC_Main10_AutoLevel,AVVideoAverageBitRateKey:max(6_000_000,m.width*m.height*10),AVVideoMaxKeyFrameIntervalKey:30,kVTCompressionPropertyKey_HDRMetadataInsertionMode as String:kVTHDRMetadataInsertionMode_None]}
    else if !prores {settings[AVVideoCompressionPropertiesKey]=[AVVideoAverageBitRateKey:max(1_000_000,m.width*m.height*5), AVVideoMaxKeyFrameIntervalKey:30]}
    let input = AVAssetWriterInput(mediaType:.video, outputSettings:settings)
    input.expectsMediaDataInRealTime = false
    input.mediaTimeScale = Int32(m.fps.num)
    var attributes: [String:Any] = [kCVPixelBufferPixelFormatTypeKey as String:hdr ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange:(highBit ? kCVPixelFormatType_64ARGB:kCVPixelFormatType_32BGRA),kCVPixelBufferWidthKey as String:m.width,kCVPixelBufferHeightKey as String:m.height]
    if !highBit{attributes[kCVPixelBufferMetalCompatibilityKey as String]=true}
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput:input, sourcePixelBufferAttributes:attributes)
    try demand(writer.canAdd(input), "Video encoder is unavailable")
    writer.add(input)
    try demand(writer.startWriting(), writer.error?.localizedDescription ?? "Cannot start video encoder")
    writer.startSession(atSourceTime:.zero)
    let converter=hdr ? nil:try MoviePixelConverter(width:m.width,height:m.height)
    let hdrConverter=hdr ? try HDRMovieConverter(width:m.width,height:m.height):nil
    for index in 0..<m.completedFrames {
        let deadline = Date().addingTimeInterval(30)
        while !input.isReadyForMoreMediaData {
            try demand(writer.status == .writing && Date() < deadline, writer.error?.localizedDescription ?? "Encoder timed out")
            try await Task.sleep(nanoseconds:2_000_000)
        }
        try autoreleasepool {
            let url = directory.appendingPathComponent(String(format:hdr ? "frame-%06d.exr":"frame-%06d.png",m.firstFrame+index))
            guard let source = CGImageSourceCreateWithURL(url as CFURL,nil),
                  let props = CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any],
                  props[kCGImagePropertyPixelWidth] as? Int == m.width, props[kCGImagePropertyPixelHeight] as? Int == m.height,
                  let image = CGImageSourceCreateImageAtIndex(source,0,nil) else { throw Failure("Invalid sequence image") }
            guard let pool = adaptor.pixelBufferPool else { throw Failure("No video pixel buffer pool") }
            var optional: CVPixelBuffer?
            try demand(CVPixelBufferPoolCreatePixelBuffer(nil,pool,&optional) == kCVReturnSuccess,"Video buffer allocation failed")
            guard let buffer=optional else {throw Failure("No video buffer")}
            // ImageIO handles compressed PNG decoding. Core Image keeps the
            // encoded premultiplied samples on the explicit Metal device with
            // color management disabled; the Metal kernel performs sRGB decode,
            // alpha policy, output transfer, clamp, and BGRA packing.
            if hdr{
                try hdrConverter!.convert(image,to:buffer,hlg:hlg)
                CVBufferSetAttachment(buffer,kCVImageBufferColorPrimariesKey,primaries as CFString,.shouldPropagate)
                CVBufferSetAttachment(buffer,kCVImageBufferTransferFunctionKey,transfer as CFString,.shouldPropagate)
                CVBufferSetAttachment(buffer,kCVImageBufferYCbCrMatrixKey,matrix as CFString,.shouldPropagate)
                CVBufferSetAttachment(buffer,kCVImageBufferChromaLocationTopFieldKey,kCVImageBufferChromaLocation_Center,.shouldPropagate)
            }else if highBit{
                try converter!.convertHighPrecision(image,to:buffer,preserveAlpha:alpha,useSRGB:usesSRGB)
                if profile=="display-p3"{
                    CVBufferSetAttachment(buffer,kCVImageBufferColorPrimariesKey,primaries as CFString,.shouldPropagate)
                    CVBufferSetAttachment(buffer,kCVImageBufferTransferFunctionKey,transfer as CFString,.shouldPropagate)
                    CVBufferSetAttachment(buffer,kCVImageBufferYCbCrMatrixKey,AVVideoYCbCrMatrix_ITU_R_709_2 as CFString,.shouldPropagate)
                }
            }
            else{try demand(image.bitsPerComponent == 8,"Legacy movie requires PNG8 samples");try converter!.convert(image, to: buffer, preserveAlpha: alpha, useSRGB: usesSRGB)}
            let time=CMTime(value:Int64(index)*m.fps.den,timescale:Int32(m.fps.num))
            try demand(adaptor.append(buffer,withPresentationTime:time),writer.error?.localizedDescription ?? "Cannot append frame")
        }
    }
    writer.endSession(atSourceTime:CMTime(value:Int64(m.completedFrames)*m.fps.den,timescale:Int32(m.fps.num)))
    input.markAsFinished()
    await writer.finishWriting()
    try demand(writer.status == .completed,writer.error?.localizedDescription ?? "Video export failed")
    try await mixAudio(directory,destination,m,codec)
    if profile != "legacy" || highBit {
        // Verify the published bitstream/container metadata after any audio
        // remux. Do not claim a profile from requested writer settings alone.
        let asset=AVURLAsset(url:destination)
        guard let track=try await asset.loadTracks(withMediaType:.video).first else {throw Failure("Missing encoded video for color verification")}
        let descriptions=try await track.load(.formatDescriptions)
        try demand(!descriptions.isEmpty,"Encoded video color metadata unavailable")
        for description in descriptions {
            guard let raw=CMFormatDescriptionGetExtensions(description) else {throw Failure("Encoded video color metadata unavailable")}
            let fields=raw as NSDictionary
            try demand(fields[kCMFormatDescriptionExtension_ColorPrimaries] as? String == primaries &&
                fields[kCMFormatDescriptionExtension_TransferFunction] as? String == transfer &&
                fields[kCMFormatDescriptionExtension_YCbCrMatrix] as? String == matrix,
                "Encoded video did not preserve the selected color profile")
            if hdr{
                guard let atoms=fields[kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms] as? NSDictionary,let bytes=atoms["hvcC"] as? Data,bytes.count>=23 else{throw Failure("Cannot verify encoded HDR Main10 decoder configuration")}
                let h=Array(bytes.prefix(23))
                try demand(h[0]==1&&(h[1]&31)==2&&(h[16]&3)==1&&(h[17]&7)==2&&(h[18]&7)==2,"Native HDR file is not verified 10-bit HEVC Main10 4:2:0")
            }
        }
    }
    var summary: [String:Any] = ["status":"complete","codec":codec,"frames":m.completedFrames,"transfer":usesSRGB ? "IEC_sRGB" : "ITU_R_709_2"]
    if highBit{summary["movieIntermediateDepth"]=16};if profile=="display-p3"{summary["primaries"]="P3-D65"}
    if hdr{summary["transfer"]=hlg ? "HLG":"PQ";summary["primaries"]="BT.2020";summary["movieIntermediateDepth"]=32;summary["hdrReferenceWhiteNits"]=203;summary["hdrSignalPeakNits"]=hlg ? 1000:10000}
    print(String(data:try JSONSerialization.data(withJSONObject:summary,options:[.sortedKeys]),encoding:.utf8)!)
}

// Explicit native acceptance hook. Production movie export writes through the
// same converter directly into AVAssetWriter's Metal-compatible pixel buffer;
// this command reads the resulting bytes only so an independent oracle can
// inspect alpha, transfer, and BGRA channel behavior.
func moviePixelProbe(_ sourceURL: URL, _ outputURL: URL, _ alphaMode: String, _ transfer: String) throws {
    try demand(alphaMode == "alpha" || alphaMode == "opaque", "Pixel probe alpha mode must be alpha or opaque")
    try demand(transfer == "srgb" || transfer == "rec709", "Pixel probe transfer must be srgb or rec709")
    try demand(!FileManager.default.fileExists(atPath: outputURL.path), "Pixel probe output already exists")
    guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil),
          let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
          let width = props[kCGImagePropertyPixelWidth] as? Int,
          let height = props[kCGImagePropertyPixelHeight] as? Int,
          width > 0, height > 0, width <= 4096, height <= 4096,
          width * height <= 2_073_600,
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        throw Failure("Invalid pixel probe image")
    }
    var optional: CVPixelBuffer?
    let status = CVPixelBufferCreate(
        kCFAllocatorDefault,
        width,
        height,
        kCVPixelFormatType_32BGRA,
        [kCVPixelBufferMetalCompatibilityKey as String: true] as CFDictionary,
        &optional
    )
    try demand(status == kCVReturnSuccess, "Pixel probe buffer allocation failed")
    guard let pixelBuffer = optional else { throw Failure("Pixel probe buffer unavailable") }
    // Test-only reproduction of the former CGContext source raster. This is
    // an oracle capture only; production pixels remain on the Metal path.
    var legacyPixels = [Float](repeating: 0, count: width * height * 4)
    try legacyPixels.withUnsafeMutableBytes { memory in
        guard let colorSpace = CGColorSpace(name: CGColorSpace.extendedLinearSRGB),
              let context = CGContext(
                data: memory.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 32,
                bytesPerRow: width * 16,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                    | CGBitmapInfo.floatComponents.rawValue
                    | CGBitmapInfo.byteOrder32Little.rawValue
              ) else {
            throw Failure("Legacy pixel-oracle context creation failed")
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    }
    let legacySamples = [1, 3, 5, 9, 11].map { pixel in
        (0..<4).map { component in
            legacyPixels[pixel * 4 + component].bitPattern
        }
    }
    let converter = try MoviePixelConverter(width: width, height: height)
    let outputTexture = try converter.convert(image, to: pixelBuffer, preserveAlpha: alphaMode == "alpha", useSRGB: transfer == "srgb")
    let sourceTextureBytes = try converter.captureSource()
    let outputTextureBytes = try converter.captureTexture(CVMetalTextureGetTexture(outputTexture)!, bytesPerPixel: 4)
    let sourceSamples = sourceTextureBytes.withUnsafeBytes { raw -> [[UInt32]] in
        let words = raw.bindMemory(to: UInt32.self)
        // Pixels 1 and 3 are in the top input row (CI y=1); pixel 11 is in
        // the bottom input row (CI y=0). Capture exact linear RGBA32F words.
        return [7, 9, 5].map { texel in
            (0..<4).map { words[texel * 4 + $0] }
        }
    }
    let outputSamples = [1, 3, 11].map { pixel in
        Array(outputTextureBytes[(pixel * 4)..<(pixel * 4 + 4)])
    }
    FileHandle.standardError.write(Data("GPU pixel probe CI source RGBA32F bits for pixels 1/3/11=\(sourceSamples); legacy CGContext RGBA32F bits for pixels 1/3/5/9/11=\(legacySamples); output BGRA for pixels 1/3/11=\(outputSamples)\n".utf8))
    CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(pixelBuffer) else { throw Failure("Pixel probe readback unavailable") }
    let rowBytes = width * 4
    let stride = CVPixelBufferGetBytesPerRow(pixelBuffer)
    let bytes = base.assumingMemoryBound(to: UInt8.self)
    var packed = Data(capacity: rowBytes * height)
    for row in 0..<height {
        packed.append(bytes.advanced(by: row * stride), count: rowBytes)
    }
    // Reproduce the former CPU scalar conversion from its captured CGContext
    // pixels. The independent Python oracle remains the ideal transfer oracle;
    // this separately measures preservation of the shipped CPU behavior.
    var legacyOutput = Data(capacity: rowBytes * height)
    func legacyChannel(_ value: Float) -> UInt8 {
        let x = min(1, max(0, Double(value)))
        let encoded = transfer == "srgb"
            ? (x <= 0.0031308 ? 12.92 * x : 1.055 * pow(x, 1 / 2.4) - 0.055)
            : (x < 0.018 ? 4.5 * x : 1.099 * pow(x, 0.45) - 0.099)
        return UInt8(min(255, max(0, Int((encoded * 255).rounded()))))
    }
    for pixel in 0..<(width * height) {
        let source = pixel * 4
        let alpha = min(1, max(0, legacyPixels[source + 3]))
        let divisor: Float = alphaMode == "alpha" && alpha > 0 ? alpha : 1
        legacyOutput.append(legacyChannel(legacyPixels[source + 2] / divisor))
        legacyOutput.append(legacyChannel(legacyPixels[source + 1] / divisor))
        legacyOutput.append(legacyChannel(legacyPixels[source] / divisor))
        legacyOutput.append(alphaMode == "alpha" ? UInt8((alpha * 255).rounded()) : 255)
    }
    let legacyDifferences = zip(packed, legacyOutput).enumerated().compactMap { entry in
        entry.element.0 == entry.element.1
            ? nil
            : (entry.offset, entry.element.0, entry.element.1)
    }
    FileHandle.standardError.write(Data("GPU-vs-legacy-CPU output byte differences=\(legacyDifferences.count), first=\(Array(legacyDifferences.prefix(8)))\n".utf8))
    try packed.write(to: outputURL, options: .atomic)
    print("{\"status\":\"complete\",\"mode\":\"gpu-pixel-probe\",\"width\":\(width),\"height\":\(height),\"alpha\":\"\(alphaMode)\",\"transfer\":\"\(transfer)\"}")
}

func inspect(_ url:URL,_ output:URL) async throws {
    let asset=AVURLAsset(url:url)
    guard let track=try await asset.loadTracks(withMediaType:.video).first else {throw Failure("No video track")}
    let descriptions=try await track.load(.formatDescriptions)
    let code=descriptions.first.map {CMFormatDescriptionGetMediaSubType($0)} ?? 0
    let codecName=String(bytes:[UInt8((code>>24)&255),UInt8((code>>16)&255),UInt8((code>>8)&255),UInt8(code&255)],encoding:.ascii) ?? "unknown"
    let duration=try await asset.load(.duration)
    let reader=try AVAssetReader(asset:asset)
    let data=AVAssetReaderTrackOutput(track:track,outputSettings:[kCVPixelBufferPixelFormatTypeKey as String:kCVPixelFormatType_32BGRA])
    reader.add(data);try demand(reader.startReading(),"Cannot decode video")
    var times:[Double]=[], firstPixels:[Int]=[], width=0,height=0
    while let sample=data.copyNextSampleBuffer() {
        times.append(CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample)))
        if times.count == 1, let buffer=CMSampleBufferGetImageBuffer(sample) {
            width=CVPixelBufferGetWidth(buffer);height=CVPixelBufferGetHeight(buffer)
            CVPixelBufferLockBaseAddress(buffer,.readOnly);defer{CVPixelBufferUnlockBaseAddress(buffer,.readOnly)}
            if let base=CVPixelBufferGetBaseAddress(buffer) {
                let bytes=base.assumingMemoryBound(to:UInt8.self), stride=CVPixelBufferGetBytesPerRow(buffer)
                // Bounded first decoded frame as RGBA for independent Python comparison.
                var rgba=[UInt8]();rgba.reserveCapacity(width*height*4)
                for y in 0..<height {for x in 0..<width {let i=y*stride+x*4;rgba.append(contentsOf:[bytes[i+2],bytes[i+1],bytes[i],bytes[i+3]])}}
                try Data(rgba).write(to:output.appendingPathExtension("rgba"))
                firstPixels=rgba.prefix(4).map(Int.init)
            }
        }
    }
    try demand(reader.status == .completed,"Video decode did not finish")
    let report:[String:Any]=["codec":codecName,"frames":times.count,"times":times,"durationSeconds":CMTimeGetSeconds(duration),"width":width,"height":height,"firstPixel":firstPixels]
    try JSONSerialization.data(withJSONObject:report,options:[.prettyPrinted,.sortedKeys]).write(to:output)
}

// Bounded acceptance readback for multi-frame export tests. Production encode
// does not enable capture; this command samples only caller-selected pixels
// after AVAssetReader decodes the written movie.
func inspectSamples(_ url: URL, _ output: URL, _ coordinateText: String) async throws {
    let coordinates = try coordinateText.split(separator: ";").map { token -> (Int, Int) in
        let parts = token.split(separator: ",")
        guard parts.count == 2, let x = Int(parts[0]), let y = Int(parts[1]), x >= 0, y >= 0 else {
            throw Failure("Invalid sample coordinate")
        }
        return (x, y)
    }
    try demand(!coordinates.isEmpty && coordinates.count <= 16, "Sample count must be between 1 and 16")
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw Failure("No video track") }
    let descriptions = try await track.load(.formatDescriptions)
    let code = descriptions.first.map { CMFormatDescriptionGetMediaSubType($0) } ?? 0
    let codec = String(bytes: [UInt8((code >> 24) & 255), UInt8((code >> 16) & 255), UInt8((code >> 8) & 255), UInt8(code & 255)], encoding: .ascii) ?? "unknown"
    let reader = try AVAssetReader(asset: asset)
    let data = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    reader.add(data)
    try demand(reader.startReading(), "Cannot decode video")
    var frames: [[String: Any]] = []
    var width = 0
    var height = 0
    while let sample = data.copyNextSampleBuffer() {
        guard let buffer = CMSampleBufferGetImageBuffer(sample) else { throw Failure("Decoded frame has no pixel buffer") }
        width = CVPixelBufferGetWidth(buffer)
        height = CVPixelBufferGetHeight(buffer)
        try demand(coordinates.allSatisfy { $0.0 < width && $0.1 < height }, "Sample coordinate exceeds decoded frame")
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(buffer) else { throw Failure("Decoded frame has no pixel bytes") }
        let bytes = base.assumingMemoryBound(to: UInt8.self)
        let stride = CVPixelBufferGetBytesPerRow(buffer)
        let pixels = coordinates.map { coordinate -> [Int] in
            let (x, y) = coordinate
            let i = y * stride + x * 4
            return [Int(bytes[i + 2]), Int(bytes[i + 1]), Int(bytes[i]), Int(bytes[i + 3])]
        }
        frames.append(["time": CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample)), "pixels": pixels])
    }
    try demand(reader.status == .completed, reader.error?.localizedDescription ?? "Video decode did not finish")
    let report: [String: Any] = [
        "codec": codec,
        "width": width,
        "height": height,
        "coordinates": coordinates.map { [$0.0, $0.1] },
        "frames": frames,
    ]
    try JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys]).write(to: output)
}

func probe(_ url: URL) async throws {
    let asset=AVURLAsset(url:url)
    let duration=try await asset.load(.duration)
    let videos=try await asset.loadTracks(withMediaType:.video)
    let audios=try await asset.loadTracks(withMediaType:.audio)
    let seconds=CMTimeGetSeconds(duration)
    try demand(seconds.isFinite && seconds>0 && seconds<=86400,"Media duration must be within one day")
    var result:[String:Any] = ["duration":seconds,"video":!videos.isEmpty,"audio":!audios.isEmpty]
    if let track=videos.first {let fps=try await track.load(.nominalFrameRate); if fps.isFinite && fps>0 {result["fps"]=fps}}
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:result))
}
private enum YuvReaderAdvance {
    case sample(CMSampleBuffer)
    case noSample
    case advanceLimit
}

private enum YuvSampleIntervalResolution {
    case interval(lower: CMTime, upper: CMTime)
    case refused(String)
}

private struct YuvIntervalSourceIdentity: Equatable {
    let size: UInt64
    let modificationDate: Date
    let systemNumber: UInt64
    let fileNumber: UInt64
    let creationDate: Date?
}

private func yuvIntervalSourceIdentity(_ url: URL) throws -> YuvIntervalSourceIdentity {
    let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
    guard let size = (attributes[.size] as? NSNumber)?.uint64Value,
          let modificationDate = attributes[.modificationDate] as? Date,
          let systemNumber = (attributes[.systemNumber] as? NSNumber)?.uint64Value,
          let fileNumber = (attributes[.systemFileNumber] as? NSNumber)?.uint64Value else {
        throw Failure("MEDIA_CHANGED_DURING_READ")
    }
    return YuvIntervalSourceIdentity(
        size: size,
        modificationDate: modificationDate,
        systemNumber: systemNumber,
        fileNumber: fileNumber,
        creationDate: attributes[.creationDate] as? Date
    )
}

private func removeYuvIntervalOutput(_ url: URL) throws {
    if FileManager.default.fileExists(atPath: url.path) {
        do {
            try FileManager.default.removeItem(at: url)
        } catch {
            throw Failure("MEDIA_CLEANUP_PENDING")
        }
    }
    guard !FileManager.default.fileExists(atPath: url.path) else {
        throw Failure("MEDIA_CLEANUP_PENDING")
    }
}

private func normalizedYuvCursorTime(_ time: CMTime) -> (num: Int64, den: Int32)? {
    guard time.isValid, time.isNumeric, time.epoch == 0, time.timescale > 0 else { return nil }
    func gcd(_ lhs: UInt64, _ rhs: UInt64) -> UInt64 {
        var a = lhs
        var b = rhs
        while b != 0 {
            let remainder = a % b
            a = b
            b = remainder
        }
        return max(1, a)
    }
    let divisor = gcd(time.value.magnitude, UInt64(time.timescale))
    guard divisor <= UInt64(Int32.max) else { return nil }
    let divisor64 = Int64(divisor)
    let divisor32 = Int32(divisor)
    return (time.value / divisor64, time.timescale / divisor32)
}

private func yuvIntervalTimeJSON(_ time: CMTime) -> [String: Int64]? {
    guard let value = normalizedYuvCursorTime(time) else { return nil }
    return ["num": value.num, "den": Int64(value.den)]
}

/// One bounded, one-second AVAssetReader window. Keeping at most one pending
/// sample preserves the next-frame lookahead without pinning a frame history.
private final class YuvReaderSession {
    private static let maxAdvanceSamples = 4096
    let reader: AVAssetReader
    private let output: AVAssetReaderTrackOutput
    private let windowStart: CMTime
    private let windowEnd: CMTime
    private var pending: CMSampleBuffer?
    private var lastRequested: CMTime?

    init(asset: AVURLAsset, track: AVAssetTrack, requested: CMTime) throws {
        let reader = try AVAssetReader(asset: asset)
        let settings: [String: Any] = [
            kCVPixelBufferPixelFormatTypeKey as String:
                kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
        ]
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        output.alwaysCopiesSampleData = false
        try demand(reader.canAdd(output), "AVFoundation cannot read this video as NV12")
        reader.add(output)
        let duration = CMTime(value: 1, timescale: 1)
        let range = CMTimeRange(start: requested, duration: duration)
        reader.timeRange = range
        try demand(reader.startReading(), reader.error?.localizedDescription
            ?? "AVFoundation video reader could not start")
        self.reader = reader
        self.output = output
        self.windowStart = requested
        self.windowEnd = CMTimeRangeGetEnd(range)
    }

    func canContinue(at requested: CMTime) -> Bool {
        restartReason(at: requested) == nil
    }

    func restartReason(at requested: CMTime) -> String? {
        guard reader.status == .reading else { return "reader-ended" }
        if CMTimeCompare(requested, windowStart) < 0 { return "before-window" }
        if CMTimeCompare(requested, windowEnd) >= 0 { return "outside-window" }
        // Restart duplicate requests as well as backwards requests. Reusing
        // would be correct while the selected sample is pending, but retaining
        // a CMSampleBuffer across repeated calls pins decoder-owned storage.
        if let lastRequested {
            let order = CMTimeCompare(requested, lastRequested)
            if order == 0 { return "duplicate" }
            if order < 0 { return "backwards" }
        }
        return nil
    }


    func initialSample(at requested: CMTime) throws -> CMSampleBuffer? {
        let sample = output.copyNextSampleBuffer()
        pending = sample
        if sample != nil { lastRequested = requested }
        return sample
    }

    func firstSample(at requested: CMTime) throws -> YuvReaderAdvance {
        for _ in 0..<Self.maxAdvanceSamples {
            let candidate: CMSampleBuffer?
            if let pending {
                candidate = pending
                self.pending = nil
            } else {
                candidate = output.copyNextSampleBuffer()
            }
            guard let candidate else { return .noSample }
            let pts = CMSampleBufferGetPresentationTimeStamp(candidate)
            try demand(pts.isValid && pts.isNumeric,
                "AVFoundation returned an invalid NV12 sample timestamp")
            if CMTimeCompare(pts, requested) >= 0 {
                pending = candidate
                lastRequested = requested
                return .sample(candidate)
            }
        }
        return .advanceLimit
    }

    func cancel() {
        if reader.status == .reading { reader.cancelReading() }
        pending = nil
    }

    deinit { cancel() }
}

final class CachedVideoDecoder {
    let asset: AVURLAsset
    let track: AVAssetTrack
    let generator: AVAssetImageGenerator
    let fullWidth: Int
    let fullHeight: Int
    let pixelAspect: Double
    let rotationDegrees: Int
    let supportsGpuOrientation: Bool
    let sourceHasAlpha: Bool
    private var reusableYuvReader: YuvReaderSession?
    private(set) var lastYuvReaderAction = "unused"
    private var lastYuvSamplePTS: CMTime?

    init(url: URL) async throws {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
            throw Failure("No video track")
        }
        let natural = try await track.load(.naturalSize)
        let transform = try await track.load(.preferredTransform)
        let quarterTurn = atan2(transform.b, transform.a) * 180 / .pi
        let normalizedTurn = (quarterTurn.rounded() + 360).truncatingRemainder(dividingBy: 360)
        let rotation = Int(normalizedTurn)
        let determinant = transform.a * transform.d - transform.b * transform.c
        let angleError = atan2(sin((quarterTurn - Double(rotation)) * .pi / 180),
                               cos((quarterTurn - Double(rotation)) * .pi / 180)) * 180 / .pi
        let axisAligned = abs(angleError) < 0.01
            && abs(transform.a * transform.c + transform.b * transform.d) < 0.01
            && abs(hypot(transform.a, transform.b) - 1) < 0.01
            && abs(hypot(transform.c, transform.d) - 1) < 0.01
            && abs(determinant - 1) < 0.01
        let bounds = CGRect(origin: .zero, size: natural).applying(transform)
        self.fullWidth = Int(abs(bounds.width).rounded())
        self.fullHeight = Int(abs(bounds.height).rounded())
        try demand(self.fullWidth > 0 && self.fullHeight > 0 && self.fullWidth <= 8192 && self.fullHeight <= 8192 && self.fullWidth * self.fullHeight <= 33_554_432, "Video frame exceeds the GPU raster decode limit")
        var aspect = 1.0
        let formats = try await track.load(.formatDescriptions)
        self.sourceHasAlpha = formats.contains { format in
            let extensions = CMFormatDescriptionGetExtensions(format) as? [String: Any]
            let alpha = (extensions?[kCMFormatDescriptionExtension_ContainsAlphaChannel as String] as? NSNumber)?.boolValue ?? false
            let subtype = CMFormatDescriptionGetMediaSubType(format)
            return alpha || subtype == kCMVideoCodecType_AppleProRes4444
                || subtype == kCMVideoCodecType_AppleProRes4444XQ
                || subtype == kCMVideoCodecType_HEVCWithAlpha
        }
        if let format = formats.first,
           let extensions = CMFormatDescriptionGetExtensions(format) as? [String: Any],
           let par = extensions[kCMFormatDescriptionExtension_PixelAspectRatio as String] as? [String: Any],
           let h = par[kCMFormatDescriptionKey_PixelAspectRatioHorizontalSpacing as String] as? NSNumber,
           let v = par[kCMFormatDescriptionKey_PixelAspectRatioVerticalSpacing as String] as? NSNumber,
           v.doubleValue != 0 {
            aspect = h.doubleValue / v.doubleValue
        }
        self.pixelAspect = aspect
        self.asset = asset
        self.track = track
        self.rotationDegrees = rotation
        self.supportsGpuOrientation = axisAligned && [0, 90, 180, 270].contains(rotation)
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        // Preserve native source resolution within the bounded GPU upload limit.
        // The old 1920×1080 analysis proxy remains a separate CPU path.
        generator.maximumSize = CGSize(width: fullWidth, height: fullHeight)
        // Keep source-time mapping precise while reusing AVFoundation's decoder.
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        self.generator = generator
    }

    func frame(_ num: Int64, _ den: Int32, _ output: URL, raw: Bool = false, yuv: Bool = false, requireExactPTS: Bool = false, yuvReuse: Bool = false) throws -> [String: Any] {
        if num < 0 || den <= 0 {
            resetYuvReader()
            throw Failure("Invalid frame time")
        }
        if yuvReuse && !yuv {
            resetYuvReader()
            throw Failure("YUV reader reuse is only valid for YUV frames")
        }
        if yuv {
            if !yuvReuse { resetYuvReader() }
            do {
                try demand(!FileManager.default.fileExists(atPath: output.path), "Output already exists")
                return yuvReuse
                    ? try yuvFrameReuse(num, den, output)
                    : try yuvFrame(num, den, output)
            } catch {
                resetYuvReader()
                throw error
            }
        }
        resetYuvReader()
        try demand(!FileManager.default.fileExists(atPath: output.path), "Output already exists")
        let requested = CMTime(value: num, timescale: den)
        var actual = CMTime.zero
        let image = try generator.copyCGImage(at: requested, actualTime: &actual)
        // Shot analysis must not spend time encoding a full PNG for a sample
        // that the legacy path would reject for a non-exact source PTS.  Keep
        // the regular `frame` command byte-for-byte behaviorally unchanged.
        if requireExactPTS && CMTimeCompare(actual, requested) != 0 {
            return [
                "status": "pts-mismatch",
                "pts": ["num": actual.value, "den": actual.timescale],
                "requested": ["num": requested.value, "den": requested.timescale],
            ]
        }
        var rawPixelFormat: String?
        var rawAlphaMode: String?
        if raw {
            try demand(image.bitsPerComponent == 8 && image.bitsPerPixel == 32, "Unsupported raw video pixel depth")
            guard let provider = image.dataProvider, let source = provider.data else {
                throw Failure("Video decoder did not expose raw pixel bytes")
            }
            let order = image.bitmapInfo.intersection(.byteOrderMask)
            let alpha = image.alphaInfo
            if order == .byteOrder32Big && [CGImageAlphaInfo.premultipliedLast, .last, .noneSkipLast, .none].contains(alpha) {
                rawPixelFormat = "rgba"
            } else if order == .byteOrder32Little && [CGImageAlphaInfo.premultipliedFirst, .first, .noneSkipFirst].contains(alpha) {
                rawPixelFormat = "bgra"
            } else {
                throw Failure("Video decoder returned an unsupported raw channel order")
            }
            if alpha == .premultipliedFirst || alpha == .premultipliedLast {
                rawAlphaMode = "premultiplied"
            } else if alpha == .first || alpha == .last {
                rawAlphaMode = "straight"
            } else {
                rawAlphaMode = "opaque"
            }
            let rowBytes = image.width * 4
            try demand(image.bytesPerRow >= rowBytes, "Invalid video source row stride")
            let totalBytes = image.bytesPerRow * image.height
            try demand(totalBytes <= 128 * 1024 * 1024 && CFDataGetLength(source) >= totalBytes, "Video source bytes exceed bounds")
            var packed = Data(capacity: rowBytes * image.height)
            let sourceBytes = source as Data
            for row in 0..<image.height {
                let start = row * image.bytesPerRow
                packed.append(sourceBytes[start..<(start + rowBytes)])
            }
            try packed.write(to: output, options: .atomic)
        } else {
            guard let destination = CGImageDestinationCreateWithURL(output as CFURL, "public.png" as CFString, 1, nil) else {
                throw Failure("Cannot create frame output")
            }
            CGImageDestinationAddImage(destination, image, nil)
            try demand(CGImageDestinationFinalize(destination), "Cannot finish frame output")
        }
        var response: [String: Any] = [
            "pts": ["num": actual.value, "den": actual.timescale],
            "fullWidth": fullWidth,
            "fullHeight": fullHeight,
            "pixelAspect": pixelAspect,
            "width": image.width,
            "height": image.height,
        ]
        if requireExactPTS { response["status"] = "exact" }
        if raw {
            response["bytesPerRow"] = image.width * 4
            response["pixelFormat"] = rawPixelFormat
            response["alphaMode"] = rawAlphaMode
            response["transfer"] = "srgb"
            response["decoder"] = "avfoundation"
        }
        return response
    }

    func resetYuvReader() {
        reusableYuvReader?.cancel()
        reusableYuvReader = nil
    }

    private func yuvSample(_ requested: CMTime) throws -> CMSampleBuffer {
        lastYuvReaderAction = "starting"
        var resetReason = "start"
        if let session = reusableYuvReader {
            if session.canContinue(at: requested) {
                do {
                    switch try session.firstSample(at: requested) {
                    case .sample(let sample):
                        let selectedPTS = CMSampleBufferGetPresentationTimeStamp(sample)
                        try demand(selectedPTS.isValid && selectedPTS.isNumeric,
                            "AVFoundation returned an invalid NV12 sample timestamp")
                        if CMTimeCompare(selectedPTS, requested) == 0 {
                            lastYuvReaderAction = "continued-exact-pts"
                            return sample
                        }
                        // A forward reader may advance to the next frame when a
                        // request lies between presentation timestamps. The fresh
                        // reader's timeRange selection is the compatibility
                        // reference, so only exact-PTS reuse is equivalent.
                        resetReason = "continued-pts-after-request"
                    case .noSample:
                        resetReason = "empty-window"
                    case .advanceLimit:
                        resetReason = "advance-limit"
                    }
                } catch {
                    session.cancel()
                    reusableYuvReader = nil
                    lastYuvReaderAction = "restart-reader-error"
                    throw error
                }
            } else {
                resetReason = session.restartReason(at: requested) ?? "not-continuable"
            }
            session.cancel()
            reusableYuvReader = nil
        }

        let session: YuvReaderSession
        do {
            session = try YuvReaderSession(asset: asset, track: track, requested: requested)
        } catch {
            lastYuvReaderAction = "restart-reader-start-error-\(resetReason)"
            throw error
        }
        reusableYuvReader = session
        do {
            guard let sample = try session.initialSample(at: requested) else {
                reusableYuvReader = nil
                session.cancel()
                lastYuvReaderAction = "restart-empty-window-error"
                throw Failure(session.reader.error?.localizedDescription
                    ?? "AVFoundation returned no NV12 frame")
            }
            lastYuvReaderAction = "restart-\(resetReason)"
            return sample
        } catch {
            session.cancel()
            reusableYuvReader = nil
            if lastYuvReaderAction == "starting" {
                lastYuvReaderAction = "restart-reader-error"
            }
            throw error
        }
    }

    private func resolveYuvSampleInterval(_ requested: CMTime) -> YuvSampleIntervalResolution {
        guard let cursor = track.makeSampleCursor(presentationTimeStamp: requested) else {
            return .refused("cursor_unavailable")
        }
        func valid(_ time: CMTime) -> Bool {
            normalizedYuvCursorTime(time) != nil
        }
        func verified(_ lower: CMTime, _ upper: CMTime, _ duration: CMTime) -> Bool {
            guard valid(lower), valid(upper), duration.isValid, duration.isNumeric,
                  duration.epoch == 0, duration.timescale > 0,
                  CMTimeCompare(lower, requested) <= 0,
                  CMTimeCompare(requested, upper) < 0,
                  CMTimeCompare(lower, upper) < 0,
                  CMTimeCompare(duration, .zero) > 0 else { return false }
            let durationEnd = CMTimeAdd(lower, duration)
            return valid(durationEnd) && CMTimeCompare(durationEnd, upper) == 0
        }

        let initial = cursor.presentationTimeStamp
        guard valid(initial) else { return .refused("invalid_cursor_time") }
        let stepLimit = 16
        var steps = 0
        if CMTimeCompare(initial, requested) <= 0 {
            var lower = initial
            var lowerDuration = cursor.currentSampleDuration
            while steps < stepLimit {
                guard cursor.stepInPresentationOrder(byCount: 1) == 1 else {
                    return .refused("no_upper_sample")
                }
                steps += 1
                let candidate = cursor.presentationTimeStamp
                guard valid(candidate) else { return .refused("invalid_cursor_time") }
                guard CMTimeCompare(candidate, lower) > 0 else {
                    return .refused("cursor_unbracketed")
                }
                if CMTimeCompare(candidate, requested) <= 0 {
                    lower = candidate
                    lowerDuration = cursor.currentSampleDuration
                    continue
                }
                guard verified(lower, candidate, lowerDuration) else {
                    return .refused("cursor_unbracketed")
                }
                return .interval(lower: lower, upper: candidate)
            }
        } else {
            var upper = initial
            while steps < stepLimit {
                guard cursor.stepInPresentationOrder(byCount: -1) == -1 else {
                    return .refused("cursor_unbracketed")
                }
                steps += 1
                let candidate = cursor.presentationTimeStamp
                guard valid(candidate) else { return .refused("invalid_cursor_time") }
                guard CMTimeCompare(candidate, upper) < 0 else {
                    return .refused("cursor_unbracketed")
                }
                if CMTimeCompare(candidate, requested) <= 0 {
                    guard verified(candidate, upper, cursor.currentSampleDuration) else {
                        return .refused("cursor_unbracketed")
                    }
                    return .interval(lower: candidate, upper: upper)
                }
                upper = candidate
            }
        }
        return .refused("cursor_step_limit")
    }

    private func intervalIsWithinOneLinearTrackSegment(
        lower: CMTime,
        requested: CMTime,
        upper: CMTime
    ) async -> Bool {
        let segment: AVAssetTrackSegment
        do {
            guard let loaded = try await track.loadSegment(forTrackTime: lower) else { return false }
            segment = loaded
        } catch {
            return false
        }
        guard !segment.isEmpty else { return false }
        let mapping = segment.timeMapping
        let sourceRange = mapping.source
        let targetRange = mapping.target
        let targetEnd = CMTimeRangeGetEnd(targetRange)
        guard let sourceStart = normalizedYuvCursorTime(sourceRange.start),
              let targetStart = normalizedYuvCursorTime(targetRange.start),
              sourceStart.num == targetStart.num,
              sourceStart.den == targetStart.den,
              sourceRange.duration.isValid, sourceRange.duration.isNumeric,
              targetRange.duration.isValid, targetRange.duration.isNumeric,
              CMTimeCompare(sourceRange.duration, .zero) > 0,
              CMTimeCompare(targetRange.duration, .zero) > 0,
              CMTimeCompare(sourceRange.duration, targetRange.duration) == 0,
              normalizedYuvCursorTime(targetEnd) != nil,
              CMTimeCompare(lower, targetRange.start) >= 0,
              CMTimeCompare(requested, targetRange.start) >= 0,
              CMTimeCompare(upper, targetEnd) <= 0 else {
            return false
        }
        return true
    }

    func yuvFrameInterval(
        _ num: Int64,
        _ den: Int32,
        _ output: URL,
        sourceIdentity: String
    ) async throws -> [String: Any] {
        let requestPts: [String: Int64] = ["num": num, "den": Int64(den)]
        func refusal(_ reason: String) -> [String: Any] {
            ["operation": "frame-yuv-interval", "eligible": false,
             "requestPts": requestPts, "reason": reason]
        }
        guard num >= 0, den > 0 else { return refusal("invalid_cursor_time") }
        guard sourceIdentity.utf8.count > 0 && sourceIdentity.utf8.count <= 2048 else {
            return refusal("reader_refused")
        }
        try demand(!FileManager.default.fileExists(atPath: output.path), "Output already exists")
        let sourceBefore: YuvIntervalSourceIdentity
        do {
            sourceBefore = try yuvIntervalSourceIdentity(asset.url)
        } catch {
            throw Failure("MEDIA_CHANGED_DURING_READ")
        }
        func checkedRefusal(_ reason: String) throws -> [String: Any] {
            let sourceAfter: YuvIntervalSourceIdentity
            do {
                sourceAfter = try yuvIntervalSourceIdentity(asset.url)
            } catch {
                throw Failure("MEDIA_CHANGED_DURING_READ")
            }
            guard sourceBefore == sourceAfter else { throw Failure("MEDIA_CHANGED_DURING_READ") }
            return refusal(reason)
        }
        guard supportsGpuOrientation else { return try checkedRefusal("unsupported_orientation") }
        guard !sourceHasAlpha else { return try checkedRefusal("source_has_alpha") }
        let requested = CMTime(value: num, timescale: den)
        guard normalizedYuvCursorTime(requested) != nil else {
            return try checkedRefusal("invalid_cursor_time")
        }
        let lower: CMTime
        let upper: CMTime
        switch resolveYuvSampleInterval(requested) {
        case .interval(let intervalLower, let intervalUpper):
            lower = intervalLower
            upper = intervalUpper
        case .refused(let reason):
            return try checkedRefusal(reason)
        }
        guard await intervalIsWithinOneLinearTrackSegment(
            lower: lower,
            requested: requested,
            upper: upper
        ) else {
            return try checkedRefusal("cursor_unbracketed")
        }
        guard let lowerValue = normalizedYuvCursorTime(lower),
              let lowerJSON = yuvIntervalTimeJSON(lower),
              let upperJSON = yuvIntervalTimeJSON(upper) else {
            return try checkedRefusal("invalid_cursor_time")
        }

        let selected: [String: Any]
        resetYuvReader()
        lastYuvSamplePTS = nil
        do {
            // Reuse the legacy NV12 extraction only at the cursor's actual
            // lower sample. The old frame-yuv operation itself is unchanged.
            selected = try yuvFrame(lowerValue.num, lowerValue.den, output)
        } catch {
            try removeYuvIntervalOutput(output)
            if let failure = error as? Failure,
               ["CANCELLED", "MEDIA_TIMEOUT", "MEDIA_CLEANUP_PENDING", "MEDIA_CHANGED_DURING_READ"].contains(failure.description) {
                throw failure
            }
            let sourceAfter: YuvIntervalSourceIdentity
            do {
                sourceAfter = try yuvIntervalSourceIdentity(asset.url)
            } catch {
                throw Failure("MEDIA_CHANGED_DURING_READ")
            }
            guard sourceBefore == sourceAfter else { throw Failure("MEDIA_CHANGED_DURING_READ") }
            return refusal("reader_refused")
        }

        guard let actualSamplePTS = lastYuvSamplePTS,
              actualSamplePTS.epoch == lower.epoch,
              normalizedYuvCursorTime(actualSamplePTS) != nil,
              CMTimeCompare(actualSamplePTS, lower) == 0,
              let selectedPTS = selected["pts"] as? [String: Any],
              let selectedNum = selectedPTS["num"] as? Int64,
              let selectedDen = selectedPTS["den"] as? Int32,
              selectedDen > 0,
              CMTimeCompare(CMTime(value: selectedNum, timescale: selectedDen), lower) == 0 else {
            try removeYuvIntervalOutput(output)
            return try checkedRefusal("reader_pts_mismatch")
        }
        let sourceAfter: YuvIntervalSourceIdentity
        do {
            sourceAfter = try yuvIntervalSourceIdentity(asset.url)
        } catch {
            try removeYuvIntervalOutput(output)
            throw Failure("MEDIA_CHANGED_DURING_READ")
        }
        guard sourceBefore == sourceAfter else {
            try removeYuvIntervalOutput(output)
            throw Failure("MEDIA_CHANGED_DURING_READ")
        }
        var response = selected
        response["operation"] = "frame-yuv-interval"
        response["eligible"] = true
        response["requestPts"] = requestPts
        response["pts"] = lowerJSON
        response["sampleInterval"] = [
            "lower": lowerJSON,
            "upper": upperJSON,
            "provenance": "avsamplecursor-adjacent-v1",
        ]
        return response
    }

    func yuvFrame(_ num: Int64, _ den: Int32, _ output: URL) throws -> [String: Any] {
        try demand(supportsGpuOrientation, "Video transform is not a supported quarter turn")
        try demand(!sourceHasAlpha, "AVFoundation NV12 output would discard source alpha")
        let reader = try AVAssetReader(asset: asset)
        let settings: [String: Any] = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
        let trackOutput = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        trackOutput.alwaysCopiesSampleData = false
        try demand(reader.canAdd(trackOutput), "AVFoundation cannot read this video as NV12")
        reader.add(trackOutput)
        let requested = CMTime(value: num, timescale: den)
        reader.timeRange = CMTimeRange(start: requested, duration: CMTime(value: 1, timescale: 1))
        try demand(reader.startReading(), reader.error?.localizedDescription ?? "AVFoundation video reader could not start")
        guard let sample = trackOutput.copyNextSampleBuffer() else {
            throw Failure(reader.error?.localizedDescription ?? "AVFoundation returned no NV12 frame")
        }
        lastYuvSamplePTS = CMSampleBufferGetPresentationTimeStamp(sample)
        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sample) else {
            throw Failure(reader.error?.localizedDescription ?? "AVFoundation returned no NV12 frame")
        }
        let width = CVPixelBufferGetWidth(pixelBuffer)
        let height = CVPixelBufferGetHeight(pixelBuffer)
        try demand(width > 0 && height > 0 && width <= 8192 && height <= 8192
            && CVPixelBufferGetPixelFormatType(pixelBuffer) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
            && CVPixelBufferGetPlaneCount(pixelBuffer) == 2,
            "AVFoundation returned an unsupported video plane layout")
        CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }
        guard let yBase = CVPixelBufferGetBaseAddressOfPlane(pixelBuffer, 0),
              let uvBase = CVPixelBufferGetBaseAddressOfPlane(pixelBuffer, 1) else {
            throw Failure("AVFoundation NV12 planes are unavailable")
        }
        let yStride = CVPixelBufferGetBytesPerRowOfPlane(pixelBuffer, 0)
        let uvStride = CVPixelBufferGetBytesPerRowOfPlane(pixelBuffer, 1)
        let uvHeight = CVPixelBufferGetHeightOfPlane(pixelBuffer, 1)
        let total = yStride.multipliedReportingOverflow(by: height)
        let chromaBytes = uvStride.multipliedReportingOverflow(by: uvHeight)
        try demand(yStride >= width && uvStride >= ((width + 1) / 2) * 2
            && uvHeight == (height + 1) / 2 && !total.overflow && !chromaBytes.overflow
            && total.partialValue + chromaBytes.partialValue <= 128 * 1024 * 1024,
            "AVFoundation NV12 plane strides exceed bounds")
        func attachment(_ key: CFString) -> String? {
            guard let value = CVBufferGetAttachment(pixelBuffer, key, nil)?.takeUnretainedValue() else { return nil }
            return value as? String
        }
        let matrixName = attachment(kCVImageBufferYCbCrMatrixKey)
        let matrixCodes: [String: Int] = [
            kCVImageBufferYCbCrMatrix_ITU_R_601_4 as String: 0,
            kCVImageBufferYCbCrMatrix_ITU_R_709_2 as String: 1,
            kCVImageBufferYCbCrMatrix_ITU_R_2020 as String: 2,
        ]
        let matrix = matrixName.flatMap { matrixCodes[$0] } ?? 0
        let transferName = attachment(kCVImageBufferTransferFunctionKey)
        let transferCodes: [String: Int] = [
            kCVImageBufferTransferFunction_ITU_R_709_2 as String: 1,
            kCVImageBufferTransferFunction_SMPTE_240M_1995 as String: 2,
            kCVImageBufferTransferFunction_sRGB as String: 3,
            kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String: 4,
            kCVImageBufferTransferFunction_ITU_R_2100_HLG as String: 5,
            kCVImageBufferTransferFunction_Linear as String: 6,
        ]
        let transfer = transferName.flatMap { transferCodes[$0] } ?? 0
        let primariesName = attachment(kCVImageBufferColorPrimariesKey)
        let primariesCodes: [String: Int] = [
            kCVImageBufferColorPrimaries_ITU_R_709_2 as String: 1,
            kCVImageBufferColorPrimaries_ITU_R_2020 as String: 2,
            kCVImageBufferColorPrimaries_P3_D65 as String: 3,
        ]
        let primaries = primariesName.map { primariesCodes[$0] ?? 7 } ?? 0
        let chromaName = attachment(kCVImageBufferChromaLocationTopFieldKey)
        let chromaCodes: [String: Int] = [
            kCVImageBufferChromaLocation_Center as String: 0,
            kCVImageBufferChromaLocation_Left as String: 1,
            kCVImageBufferChromaLocation_TopLeft as String: 2,
            kCVImageBufferChromaLocation_Top as String: 3,
            kCVImageBufferChromaLocation_BottomLeft as String: 4,
            kCVImageBufferChromaLocation_Bottom as String: 5,
        ]
        let chromaLocation = chromaName.flatMap { chromaCodes[$0] } ?? 0
        // The native plane path accepts tagged SDR plus the narrow explicit
        // BT.709-linear tuple. HDR and ambiguous metadata use the FFmpeg path.
        let supportedMatrix = matrixName == (kCVImageBufferYCbCrMatrix_ITU_R_709_2 as String)
            || matrixName == (kCVImageBufferYCbCrMatrix_ITU_R_601_4 as String)
        let supportedTransfer = transferName == (kCVImageBufferTransferFunction_ITU_R_709_2 as String)
            || transferName == (kCVImageBufferTransferFunction_sRGB as String)
            || (transfer == 6 && primaries == 1 && matrix == 1)
        let supportedChroma = chromaName == (kCVImageBufferChromaLocation_Left as String)
            || chromaName == (kCVImageBufferChromaLocation_Center as String)
            || chromaName == (kCVImageBufferChromaLocation_TopLeft as String)
            || chromaName == (kCVImageBufferChromaLocation_Top as String)
            || chromaName == (kCVImageBufferChromaLocation_BottomLeft as String)
            || chromaName == (kCVImageBufferChromaLocation_Bottom as String)
        try demand(supportedMatrix && supportedTransfer && transfer > 0,
            "AVFoundation raw-plane color metadata is unsupported")
        try demand(supportedChroma, "AVFoundation raw-plane chroma siting is unsupported")
        let bytes = Data(bytes: yBase, count: total.partialValue)
            + Data(bytes: uvBase, count: chromaBytes.partialValue)
        try bytes.write(to: output, options: .atomic)
        let orientedWidth = rotationDegrees == 90 || rotationDegrees == 270 ? height : width
        let orientedHeight = rotationDegrees == 90 || rotationDegrees == 270 ? width : height
        let response: [String: Any] = [
            "pts": ["num": CMSampleBufferGetPresentationTimeStamp(sample).value,
                    "den": CMSampleBufferGetPresentationTimeStamp(sample).timescale],
            "width": width, "height": height, "yStride": yStride, "chromaStride": uvStride,
            "chromaWidth": (width + 1) / 2, "chromaHeight": uvHeight,
            "fullWidth": fullWidth, "fullHeight": fullHeight,
            "displayWidth": orientedWidth, "displayHeight": orientedHeight,
            "pixelAspect": pixelAspect, "rotation": rotationDegrees,
            "matrix": matrix, "transfer": transfer, "primaries": primaries,
            "chromaLocation": chromaLocation,
            "decoder": "avfoundation-yuv",
            "readback": "raw NV12 plane copy",
            "matrixAttachment": matrixName ?? "missing",
            "transferAttachment": transferName ?? "missing",
            "primariesAttachment": primariesName ?? "missing",
            "chromaLocationAttachment": chromaName ?? "missing",
            "pixelFormatFourCC": Int64(CVPixelBufferGetPixelFormatType(pixelBuffer)),
            "planeCount": CVPixelBufferGetPlaneCount(pixelBuffer),
        ]
        return response
    }

    func yuvFrameReuse(_ num: Int64, _ den: Int32, _ output: URL) throws -> [String: Any] {
        var completed = false
        defer {
            if !completed { resetYuvReader() }
        }
        try demand(supportsGpuOrientation, "Video transform is not a supported quarter turn")
        try demand(!sourceHasAlpha, "AVFoundation NV12 output would discard source alpha")
        let requested = CMTime(value: num, timescale: den)
        let sample = try yuvSample(requested)
        lastYuvSamplePTS = CMSampleBufferGetPresentationTimeStamp(sample)
        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sample) else {
            throw Failure("AVFoundation returned an NV12 sample without a pixel buffer")
        }
        let width = CVPixelBufferGetWidth(pixelBuffer)
        let height = CVPixelBufferGetHeight(pixelBuffer)
        try demand(width > 0 && height > 0 && width <= 8192 && height <= 8192
            && CVPixelBufferGetPixelFormatType(pixelBuffer) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
            && CVPixelBufferGetPlaneCount(pixelBuffer) == 2,
            "AVFoundation returned an unsupported video plane layout")
        CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }
        guard let yBase = CVPixelBufferGetBaseAddressOfPlane(pixelBuffer, 0),
              let uvBase = CVPixelBufferGetBaseAddressOfPlane(pixelBuffer, 1) else {
            throw Failure("AVFoundation NV12 planes are unavailable")
        }
        let yStride = CVPixelBufferGetBytesPerRowOfPlane(pixelBuffer, 0)
        let uvStride = CVPixelBufferGetBytesPerRowOfPlane(pixelBuffer, 1)
        let uvHeight = CVPixelBufferGetHeightOfPlane(pixelBuffer, 1)
        let total = yStride.multipliedReportingOverflow(by: height)
        let chromaBytes = uvStride.multipliedReportingOverflow(by: uvHeight)
        try demand(yStride >= width && uvStride >= ((width + 1) / 2) * 2
            && uvHeight == (height + 1) / 2 && !total.overflow && !chromaBytes.overflow
            && total.partialValue + chromaBytes.partialValue <= 128 * 1024 * 1024,
            "AVFoundation NV12 plane strides exceed bounds")
        func attachment(_ key: CFString) -> String? {
            guard let value = CVBufferGetAttachment(pixelBuffer, key, nil)?.takeUnretainedValue() else { return nil }
            return value as? String
        }
        let matrixName = attachment(kCVImageBufferYCbCrMatrixKey)
        let matrixCodes: [String: Int] = [
            kCVImageBufferYCbCrMatrix_ITU_R_601_4 as String: 0,
            kCVImageBufferYCbCrMatrix_ITU_R_709_2 as String: 1,
            kCVImageBufferYCbCrMatrix_ITU_R_2020 as String: 2,
        ]
        let matrix = matrixName.flatMap { matrixCodes[$0] } ?? 0
        let transferName = attachment(kCVImageBufferTransferFunctionKey)
        let transferCodes: [String: Int] = [
            kCVImageBufferTransferFunction_ITU_R_709_2 as String: 1,
            kCVImageBufferTransferFunction_SMPTE_240M_1995 as String: 2,
            kCVImageBufferTransferFunction_sRGB as String: 3,
            kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String: 4,
            kCVImageBufferTransferFunction_ITU_R_2100_HLG as String: 5,
            kCVImageBufferTransferFunction_Linear as String: 6,
        ]
        let transfer = transferName.flatMap { transferCodes[$0] } ?? 0
        let primariesName = attachment(kCVImageBufferColorPrimariesKey)
        let primariesCodes: [String: Int] = [
            kCVImageBufferColorPrimaries_ITU_R_709_2 as String: 1,
            kCVImageBufferColorPrimaries_ITU_R_2020 as String: 2,
            kCVImageBufferColorPrimaries_P3_D65 as String: 3,
        ]
        let primaries = primariesName.map { primariesCodes[$0] ?? 7 } ?? 0
        let chromaName = attachment(kCVImageBufferChromaLocationTopFieldKey)
        let chromaCodes: [String: Int] = [
            kCVImageBufferChromaLocation_Center as String: 0,
            kCVImageBufferChromaLocation_Left as String: 1,
            kCVImageBufferChromaLocation_TopLeft as String: 2,
            kCVImageBufferChromaLocation_Top as String: 3,
            kCVImageBufferChromaLocation_BottomLeft as String: 4,
            kCVImageBufferChromaLocation_Bottom as String: 5,
        ]
        let chromaLocation = chromaName.flatMap { chromaCodes[$0] } ?? 0
        // The native plane path accepts tagged SDR plus the narrow explicit
        // BT.709-linear tuple. HDR and ambiguous metadata use the FFmpeg path.
        let supportedMatrix = matrixName == (kCVImageBufferYCbCrMatrix_ITU_R_709_2 as String)
            || matrixName == (kCVImageBufferYCbCrMatrix_ITU_R_601_4 as String)
        let supportedTransfer = transferName == (kCVImageBufferTransferFunction_ITU_R_709_2 as String)
            || transferName == (kCVImageBufferTransferFunction_sRGB as String)
            || (transfer == 6 && primaries == 1 && matrix == 1)
        let supportedChroma = chromaName == (kCVImageBufferChromaLocation_Left as String)
            || chromaName == (kCVImageBufferChromaLocation_Center as String)
            || chromaName == (kCVImageBufferChromaLocation_TopLeft as String)
            || chromaName == (kCVImageBufferChromaLocation_Top as String)
            || chromaName == (kCVImageBufferChromaLocation_BottomLeft as String)
            || chromaName == (kCVImageBufferChromaLocation_Bottom as String)
        try demand(supportedMatrix && supportedTransfer && transfer > 0,
            "AVFoundation raw-plane color metadata is unsupported")
        try demand(supportedChroma, "AVFoundation raw-plane chroma siting is unsupported")
        let bytes = Data(bytes: yBase, count: total.partialValue)
            + Data(bytes: uvBase, count: chromaBytes.partialValue)
        try bytes.write(to: output, options: .atomic)
        let orientedWidth = rotationDegrees == 90 || rotationDegrees == 270 ? height : width
        let orientedHeight = rotationDegrees == 90 || rotationDegrees == 270 ? width : height
        let response: [String: Any] = [
            "pts": ["num": CMSampleBufferGetPresentationTimeStamp(sample).value,
                    "den": CMSampleBufferGetPresentationTimeStamp(sample).timescale],
            "width": width, "height": height, "yStride": yStride, "chromaStride": uvStride,
            "chromaWidth": (width + 1) / 2, "chromaHeight": uvHeight,
            "fullWidth": fullWidth, "fullHeight": fullHeight,
            "displayWidth": orientedWidth, "displayHeight": orientedHeight,
            "pixelAspect": pixelAspect, "rotation": rotationDegrees,
            "matrix": matrix, "transfer": transfer, "primaries": primaries,
            "chromaLocation": chromaLocation,
            "decoder": "avfoundation-yuv",
            "readback": "raw NV12 plane copy",
            "matrixAttachment": matrixName ?? "missing",
            "transferAttachment": transferName ?? "missing",
            "primariesAttachment": primariesName ?? "missing",
            "chromaLocationAttachment": chromaName ?? "missing",
            "pixelFormatFourCC": Int64(CVPixelBufferGetPixelFormatType(pixelBuffer)),
            "planeCount": CVPixelBufferGetPlaneCount(pixelBuffer),
        ]
        completed = true
        return response
    }

}

func frame(_ url: URL, _ num: Int64, _ den: Int32, _ output: URL, requireExactPTS: Bool = false) async throws -> [String: Any] {
    let decoder = try await CachedVideoDecoder(url: url)
    return try decoder.frame(num, den, output, requireExactPTS: requireExactPTS)
}

private struct YuvReuseProbeRequest: Decodable {
    let label: String
    let num: Int64
    let den: Int32
    let identity: String?
    let sourceIndex: Int?
    let expectedSuccess: Bool
}

private struct YuvReuseProbeManifest: Decodable {
    let requests: [YuvReuseProbeRequest]
}

private func yuvSourceStat(_ url: URL) throws -> [String: String] {
    let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
    let size = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
    try demand(size > 0 && size <= 1024 * 1024 * 1024,
        "YUV reuse probe source is outside the file-size bound")
    return [
        "size": String(size),
        "modification_time": String((attributes[.modificationDate] as? Date)?.timeIntervalSince1970 ?? -1),
        "system_number": String(describing: attributes[.systemNumber] ?? "missing"),
        "system_file_number": String(describing: attributes[.systemFileNumber] ?? "missing"),
    ]
}

/// Test-only differential command. It runs the unchanged fresh-reader path
/// and opt-in reusable-reader path against each requested time, comparing the
/// full raw Y/UV payload and all returned metadata without serializing pixels.
func yuvReaderReuseDifferential(_ sourceURLs: [URL], _ manifestURL: URL) async throws {
    try demand((1...2).contains(sourceURLs.count),
        "YUV reuse probe accepts one or two source files")
    let manifestAttributes = try FileManager.default.attributesOfItem(atPath: manifestURL.path)
    let manifestSize = (manifestAttributes[.size] as? NSNumber)?.uint64Value ?? 0
    try demand(manifestSize > 0 && manifestSize <= 8 * 1024,
        "YUV reuse probe manifest exceeds 8 KiB")
    let manifestData = try Data(contentsOf: manifestURL)
    let manifest = try JSONDecoder().decode(YuvReuseProbeManifest.self, from: manifestData)
    try demand(!manifest.requests.isEmpty && manifest.requests.count <= 16,
        "YUV reuse probe must contain 1–16 requests")
    for request in manifest.requests {
        try demand(!request.label.isEmpty && request.label.utf8.count <= 32
            && (request.identity?.utf8.count ?? 0) <= 64,
            "YUV reuse probe label or identity exceeds its bound")
        let sourceIndex = request.sourceIndex ?? 0
        try demand(sourceIndex >= 0 && sourceIndex < sourceURLs.count,
            "YUV reuse request selects a missing source")
        try demand(request.num >= 0 && request.den > 0
            && Double(request.num) / Double(request.den) <= 86_400,
            "YUV reuse probe request time is invalid or exceeds one day")
    }

    let sourceBefore = try sourceURLs.map(yuvSourceStat)
    var freshDecoders: [CachedVideoDecoder] = []
    var freshSetupNs: UInt64 = 0
    for url in sourceURLs {
        let start = DispatchTime.now().uptimeNanoseconds
        let decoder = try await CachedVideoDecoder(url: url)
        let duration = try await decoder.asset.load(.duration)
        let seconds = CMTimeGetSeconds(duration)
        try demand(seconds.isFinite && seconds > 0 && seconds <= 86_400,
            "YUV reuse probe source duration exceeds one day")
        let elapsed = DispatchTime.now().uptimeNanoseconds - start
        let total = freshSetupNs.addingReportingOverflow(elapsed)
        try demand(!total.overflow, "YUV reuse probe setup timer overflowed")
        freshSetupNs = total.partialValue
        let pixels = decoder.fullWidth.multipliedReportingOverflow(by: decoder.fullHeight)
        try demand(!pixels.overflow && pixels.partialValue <= 8_294_400,
            "YUV reuse differential is limited to 4K UHD sources")
        freshDecoders.append(decoder)
    }
    var reuseDecoders: [Int: (identity: String, decoder: CachedVideoDecoder)] = [:]
    var reuseSetupNs: UInt64 = 0
    var activeSourceIndex: Int?
    let tempRoot = FileManager.default.temporaryDirectory
        .appendingPathComponent("afs-yuv-reuse-\(getpid())-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: false)
    defer {
        for decoder in freshDecoders { decoder.resetYuvReader() }
        for entry in reuseDecoders.values { entry.decoder.resetYuvReader() }
        try? FileManager.default.removeItem(at: tempRoot)
    }

    struct Capture {
        let metadata: [String: Any]?
        let bytes: Data?
        let error: String?
        let elapsedNs: UInt64
    }
    func capture(_ decoder: CachedVideoDecoder, _ index: Int,
                 _ request: YuvReuseProbeRequest, _ reuse: Bool) -> Capture {
        let label = reuse ? "reuse" : "fresh"
        let output = tempRoot.appendingPathComponent("\(index)-\(label).yuv")
        let start = DispatchTime.now().uptimeNanoseconds
        do {
            let metadata = try decoder.frame(request.num, request.den, output,
                yuv: true, yuvReuse: reuse)
            let attributes = try FileManager.default.attributesOfItem(atPath: output.path)
            let size = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
            guard size > 0 && size <= 16 * 1024 * 1024 else {
                throw Failure("YUV reuse probe frame exceeds 16 MiB")
            }
            let bytes = try Data(contentsOf: output)
            try FileManager.default.removeItem(at: output)
            let elapsed = DispatchTime.now().uptimeNanoseconds - start
            return Capture(metadata: metadata, bytes: bytes, error: nil, elapsedNs: elapsed)
        } catch {
            try? FileManager.default.removeItem(at: output)
            let elapsed = DispatchTime.now().uptimeNanoseconds - start
            return Capture(metadata: nil, bytes: nil, error: String(describing: error), elapsedNs: elapsed)
        }
    }

    func sameMetadata(_ lhs: [String: Any]?, _ rhs: [String: Any]?) -> Bool {
        switch (lhs, rhs) {
        case (nil, nil):
            return true
        case let (.some(lhs), .some(rhs)):
            guard JSONSerialization.isValidJSONObject(lhs),
                  JSONSerialization.isValidJSONObject(rhs),
                  let a = try? JSONSerialization.data(withJSONObject: lhs, options: [.sortedKeys]),
                  let b = try? JSONSerialization.data(withJSONObject: rhs, options: [.sortedKeys]) else {
                return false
            }
            return a == b
        default:
            return false
        }
    }

    var rows: [[String: Any]] = []
    var totalRawBytes: UInt64 = 0
    var freshElapsedNs: UInt64 = 0
    var reuseElapsedNs: UInt64 = 0
    var allEqual = true
    for (index, request) in manifest.requests.enumerated() {
        let sourceIndex = request.sourceIndex ?? 0
        let identity = request.identity ?? "default"
        if activeSourceIndex != sourceIndex {
            for (otherIndex, entry) in reuseDecoders where otherIndex != sourceIndex {
                entry.decoder.resetYuvReader()
            }
            activeSourceIndex = sourceIndex
        }
        let reuseDecoder: CachedVideoDecoder
        if let existing = reuseDecoders[sourceIndex], existing.identity == identity {
            reuseDecoder = existing.decoder
        } else {
            reuseDecoders[sourceIndex]?.decoder.resetYuvReader()
            let start = DispatchTime.now().uptimeNanoseconds
            let decoder = try await CachedVideoDecoder(url: sourceURLs[sourceIndex])
            let elapsed = DispatchTime.now().uptimeNanoseconds - start
            let total = reuseSetupNs.addingReportingOverflow(elapsed)
            try demand(!total.overflow, "YUV reuse probe setup timer overflowed")
            reuseSetupNs = total.partialValue
            let pixels = decoder.fullWidth.multipliedReportingOverflow(by: decoder.fullHeight)
            try demand(!pixels.overflow && pixels.partialValue <= 8_294_400,
                "YUV reuse differential is limited to 4K UHD sources")
            reuseDecoders[sourceIndex] = (identity, decoder)
            reuseDecoder = decoder
        }
        let fresh = capture(freshDecoders[sourceIndex], index, request, false)
        let reused = capture(reuseDecoder, index, request, true)
        let freshCount = UInt64(fresh.bytes?.count ?? 0)
        let reuseCount = UInt64(reused.bytes?.count ?? 0)
        let addition = freshCount.addingReportingOverflow(reuseCount)
        let newTotal = totalRawBytes.addingReportingOverflow(addition.partialValue)
        try demand(!addition.overflow && !newTotal.overflow
            && newTotal.partialValue <= 512 * 1024 * 1024,
            "YUV reuse probe cumulative byte bound exceeded")
        totalRawBytes = newTotal.partialValue
        let freshTime = freshElapsedNs.addingReportingOverflow(fresh.elapsedNs)
        let reuseTime = reuseElapsedNs.addingReportingOverflow(reused.elapsedNs)
        try demand(!freshTime.overflow && !reuseTime.overflow,
            "YUV reuse probe timing counter overflowed")
        freshElapsedNs = freshTime.partialValue
        reuseElapsedNs = reuseTime.partialValue
        let byteEqual = fresh.bytes == reused.bytes
        let metadataEqual = sameMetadata(fresh.metadata, reused.metadata)
        let errorsEqual = fresh.error != nil && fresh.error == reused.error
        let rowEqual: Bool
        if request.expectedSuccess {
            // A nominal sample must succeed on both routes and carry exact
            // bytes plus metadata; two matching failures are never a pass.
            rowEqual = fresh.error == nil && reused.error == nil
                && fresh.bytes != nil && reused.bytes != nil
                && fresh.metadata != nil && reused.metadata != nil
                && byteEqual && metadataEqual
        } else {
            // Declared expected failures (for example EOF) must fail on both
            // routes with the same error. Mixed outcomes always fail.
            rowEqual = fresh.error != nil && reused.error != nil && errorsEqual
        }
        allEqual = allEqual && rowEqual
        var firstDifference: Int?
        if let a = fresh.bytes, let b = reused.bytes, a.count == b.count {
            firstDifference = a.indices.first(where: { a[$0] != b[$0] })
        }
        func pts(_ metadata: [String: Any]?) -> Any {
            metadata?["pts"] ?? NSNull()
        }
        func boundedError(_ error: String?) -> Any {
            guard let error else { return NSNull() }
            return String(decoding: error.utf8.prefix(512), as: UTF8.self)
        }
        rows.append([
            "index": index,
            "label": request.label,
            "source_index": sourceIndex,
            "identity": request.identity ?? "default",
            "requested": ["num": request.num, "den": request.den],
            "expected_success": request.expectedSuccess,
            "fresh_ok": fresh.error == nil,
            "reuse_ok": reused.error == nil,
            "fresh_error": boundedError(fresh.error),
            "reuse_error": boundedError(reused.error),
            "fresh_pts": pts(fresh.metadata),
            "reuse_pts": pts(reused.metadata),
            "raw_bytes_fresh": freshCount,
            "raw_bytes_reuse": reuseCount,
            "fresh_elapsed_ns": fresh.elapsedNs,
            "reuse_elapsed_ns": reused.elapsedNs,
            "plane_bytes_equal": byteEqual,
            "metadata_equal": metadataEqual,
            "both_failed_with_same_error": errorsEqual,
            "first_different_byte": firstDifference.map { $0 as Any } ?? NSNull(),
            "reuse_reader_action": reuseDecoder.lastYuvReaderAction,
        ])
    }
    let sourceAfter = try sourceURLs.map(yuvSourceStat)
    let report: [String: Any] = [
        "schema": "aetherflow.video.yuv_reader_reuse_differential.v3",
        "status": sourceBefore == sourceAfter ? (allEqual ? "exact_match" : "differences_found") : "source_changed",
        "scope": "test-only fresh AVAssetReader versus opt-in sequential reader reuse; raw planes and metadata only",
        "source_stat_stable": sourceBefore == sourceAfter,
        "source_stats_before": sourceBefore,
        "source_stats_after": sourceAfter,
        "source_count": sourceURLs.count,
        "fresh_decoder_setup_ns": freshSetupNs,
        "reuse_decoder_setup_ns": reuseSetupNs,
        "fresh_frame_total_ns": freshElapsedNs,
        "reuse_frame_total_ns": reuseElapsedNs,
        "extents": freshDecoders.map { [$0.fullWidth, $0.fullHeight] },
        "request_count": rows.count,
        "compared_raw_bytes": totalRawBytes,
        "frames": rows,
        "limits": ["manifest_bytes": 8192, "requests": 16, "source_files": 2,
                   "extent_pixels": 8_294_400, "single_raw_frame_bytes": 16 * 1024 * 1024,
                   "cumulative_raw_bytes": 512 * 1024 * 1024],
    ]
    let output = try JSONSerialization.data(withJSONObject: report, options: [.sortedKeys])
    try demand(output.count <= 64 * 1024, "YUV reuse probe report exceeds 64 KiB")
    FileHandle.standardOutput.write(output)
    FileHandle.standardOutput.write(Data([0x0a]))
}

func frameServer() async throws {
    let parent = getppid()
    let watchdog = DispatchSource.makeTimerSource(queue: DispatchQueue.global(qos: .utility))
    watchdog.schedule(deadline: .now() + 1, repeating: 2)
    watchdog.setEventHandler {
        if getppid() != parent { Darwin.exit(0) }
    }
    watchdog.resume()

    var decoders: [String: (identity: String, decoder: CachedVideoDecoder)] = [:]
    while let line = readLine() {
        do {
            try demand(line.utf8.count <= 16_384, "Frame request is too large")
            guard let request = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
                  let path = request["path"] as? String,
                  let num = request["num"] as? Int64,
                  let den = request["den"] as? Int32,
                  let output = request["output"] as? String else {
                throw Failure("Invalid frame request")
            }
            let key = URL(fileURLWithPath: path).standardizedFileURL.path
            let identity = request["identity"] as? String ?? ""
            // The AVAssetReader window is one sequential cursor; release other
            // source windows before opening or using the selected source.
            for (otherPath, entry) in decoders where otherPath != key {
                entry.decoder.resetYuvReader()
            }
            let decoder: CachedVideoDecoder
            if let cached = decoders[key], cached.identity == identity {
                decoder = cached.decoder
            } else {
                decoders[key]?.decoder.resetYuvReader()
                decoder = try await CachedVideoDecoder(url: URL(fileURLWithPath: key))
                decoders[key] = (identity, decoder)
            }
            let response: [String: Any]
            if let requestedOperation = request["operation"] {
                guard let operation = requestedOperation as? String,
                      operation == "frame-yuv-interval" else {
                    throw Failure("Unknown frame operation")
                }
                response = try await decoder.yuvFrameInterval(
                    num,
                    den,
                    URL(fileURLWithPath: output),
                    sourceIdentity: identity
                )
            } else {
                let yuvReuse = request["yuvReuse"] as? Bool ?? false
                // A path/identity switch or non-YUV frame also resets the selected
                // decoder's own session inside `frame` before doing other work.
                response = try decoder.frame(
                    num,
                    den,
                    URL(fileURLWithPath: output),
                    raw: request["raw"] as? Bool ?? false,
                    yuv: request["yuv"] as? Bool ?? false,
                    requireExactPTS: request["requireExactPTS"] as? Bool ?? false,
                    yuvReuse: yuvReuse,
                )
            }
            let data = try JSONSerialization.data(withJSONObject: response, options: [.sortedKeys])
            FileHandle.standardOutput.write(data)
            FileHandle.standardOutput.write(Data([0x0A]))
        } catch {
            let data = try JSONSerialization.data(withJSONObject: ["error": String(describing: error)])
            FileHandle.standardOutput.write(data)
            FileHandle.standardOutput.write(Data([0x0A]))
        }
    }
}

struct AudioSource {let url:URL;let chain:[([String:Any],Double)];let begin:Double;let end:Double;let offset:Double}
func keySeconds(_ key:[String:Any])->Double {guard let t=key["time"] as? [String:Any],let n=t["num"] as? NSNumber,let d=t["den"] as? NSNumber else{return 0};return n.doubleValue/d.doubleValue}
func opacityVolume(_ layer:[String:Any],_ time:Double)->Float {
    let tracks=layer["tracks"] as? [[String:Any]] ?? []
    guard let track=tracks.first(where:{$0["property"] as? String == "opacity"}),let keys=track["keys"] as? [[String:Any]],let first=keys.first,let last=keys.last else{return (layer["opacity"] as? NSNumber)?.floatValue ?? 1}
    func value(_ key:[String:Any])->Float {(key["value"] as? NSNumber)?.floatValue ?? 1}
    if time<=keySeconds(first){return value(first)}
    for i in 1..<keys.count {let a=keys[i-1],b=keys[i];if time<=keySeconds(b){if time==keySeconds(b){return value(b)};var u=Float((time-keySeconds(a))/(keySeconds(b)-keySeconds(a)));if track["interpolation"] as? String == "smooth" {u=u*u*(3-2*u)};if track["interpolation"] as? String == "hold" {u=0};if track["interpolation"] as? String == "weighted" {
        let outgoing=(a["tangents"] as? [String:Any])?["outgoing"] as? [Double] ?? [1/3,0]
        let incoming=(b["tangents"] as? [String:Any])?["incoming"] as? [Double] ?? [1/3,0]
        if outgoing.count==2 && incoming.count==2 {func cubic(_ t:Double,_ p:Double,_ q:Double)->Double {3*(1-t)*(1-t)*t*p+3*(1-t)*t*t*q+t*t*t};var low=0.0,high=1.0;for _ in 0..<48 {let mid=(low+high)/2;if cubic(mid,outgoing[0],1-incoming[0])<Double(u){low=mid}else{high=mid}};u=Float(cubic((low+high)/2,outgoing[1],1-incoming[1]))}
    };return value(a)+(value(b)-value(a))*u}}
    return value(last)
}
func layerVolume(_ layer:[String:Any],_ time:Double)->Float {
    let opacity=opacityVolume(layer,time)
    guard let fade=layer["_sequenceFadeOut"] as? [Double],fade.count==2,fade[0].isFinite,fade[1].isFinite,fade[1]>fade[0] else{return opacity}
    return opacity * Float(max(0,min(1,(fade[1]-time)/(fade[1]-fade[0]))))
}
func seconds(_ value:Any?,_ fallback:Double=0)->Double {
    guard let t=value as? [String:Any],let n=t["num"] as? NSNumber,let d=t["den"] as? NSNumber,d.doubleValue>0 else{return fallback};return n.doubleValue/d.doubleValue
}
func audioSources(_ document:[String:Any],_ composition:String?,_ chain:[([String:Any],Double)]=[],_ begin:Double=0,_ end:Double=86400,_ offset:Double=0,_ depth:Int=0)->[AudioSource] {
    if depth>=8{return []}
    let comps=document["compositions"] as? [[String:Any]] ?? []
    guard let comp=comps.first(where:{$0["id"] as? String == composition}) ?? comps.first else{return []}
    if let extensions=document["extensions"] as? [String:Any],let policy=extensions["org.aetherflow.picture-only.v1"] as? [String:Bool],let id=comp["id"] as? String,policy[id]==true{return []}
    let duration=seconds(comp["duration"])
    let finish=min(end,offset+duration)
    let items=document["assets"] as? [[String:Any]] ?? []
    var result:[AudioSource]=[]
    let routes=(document["extensions"] as? [String:Any])?["org.aetherflow.audio-routing.v1"] as? [String:[String]]
    let allowed=routes?[comp["id"] as? String ?? ""]
    let layers=comp["layers"] as? [[String:Any]] ?? []
    let hasSolo=layers.contains { $0["solo"] as? Bool == true }
    for rawLayer in layers {
        if hasSolo && rawLayer["solo"] as? Bool != true {continue}
        var layer=rawLayer
        if let fades=(document["extensions"] as? [String:Any])?["org.aetherflow.audio-fades.v1"] as? [String:[Double]],let id=layer["id"] as? String,let fade=fades[id]{layer["_sequenceFadeOut"]=fade}
        if let allowed=allowed,!allowed.contains(layer["id"] as? String ?? ""){continue}
        guard layer["visible"] as? Bool != false,let source=layer["source"] as? String else{continue}
        // Retime audio is explicitly muted until a native pitch/rate/reverse
        // implementation is qualified. Applies equally to preview and export.
        if (layer["tracks"] as? [[String:Any]] ?? []).contains(where:{$0["property"] as? String=="sourceTime"}) {continue}
        let timing=layer["timing"] as? [String:Any] ?? [:]
        let sourceOffset=offset+seconds(timing["start"])
        let first=max(begin,offset+seconds(timing["inPoint"]),sourceOffset)
        let last=min(finish,offset+seconds(timing["outPoint"],duration))
        if first>=last {continue}
        let next=chain+[(layer,offset)]
        if comps.contains(where:{$0["id"] as? String == source}) {result += audioSources(document,source,next,first,last,sourceOffset,depth+1);continue}
        if let item=items.first(where:{$0["id"] as? String == source}),["audio","video"].contains(item["type"] as? String ?? ""),let path=item["path"] as? String {
            result.append(AudioSource(url:URL(fileURLWithPath:path),chain:next,begin:first,end:min(last,sourceOffset+((item["duration"] as? Double) ?? duration)),offset:sourceOffset))
        }
    }
    return result
}
func volume(_ source:AudioSource,_ time:Double)->Float {if time<source.begin || time>=source.end{return 0};return source.chain.reduce(Float(1)){$0*layerVolume($1.0,time-$1.1)}}
func sourceDocument(_ source:URL)throws->[String:Any] {var bytes=try Data(contentsOf:source);try demand(bytes.count<=1_048_576,"Source document too large");let magic=Data("AETHERFLOW PROJECT 1\n".utf8);if bytes.starts(with:magic){bytes=Data(bytes.dropFirst(magic.count))};guard var doc=try JSONSerialization.jsonObject(with:bytes) as? [String:Any] else{throw Failure("Invalid source document")};var assets=doc["assets"] as? [[String:Any]] ?? [];for i in assets.indices {if let path=assets[i]["path"] as? String,!path.hasPrefix("/"){assets[i]["path"]=source.deletingLastPathComponent().appendingPathComponent(path).path}};doc["assets"]=assets;return doc}
func playAudio(_ source:URL,_ seconds:Double) async throws {
    let doc=try sourceDocument(source)
    var players:[(AVAudioPlayer,AudioSource)]=[]
    for source in audioSources(doc,doc["activeComposition"] as? String) {
        if let player=try? AVAudioPlayer(contentsOf:source.url),seconds<source.end {
            let first=max(seconds,source.begin)
            player.volume=volume(source,first);player.currentTime=max(0,first-source.offset);player.prepareToPlay()
            if player.currentTime<player.duration && player.play(atTime:player.deviceCurrentTime+max(0,first-seconds)){players.append((player,source))}
        }
    }
    let started=Date()
    while players.contains(where:{seconds+Date().timeIntervalSince(started)<$0.1.end}) {
        let time=seconds+Date().timeIntervalSince(started)
        for(player,source)in players {if time>=source.begin{player.volume=volume(source,time)};if time>=source.end{player.stop()}}
        try await Task.sleep(nanoseconds:20_000_000)
    }

}
func mixAudio(_ directory:URL,_ video:URL,_ manifest:Manifest,_ codec:String) async throws {
    let source=directory.appendingPathComponent("Source.aetherflow.json")
    if !FileManager.default.fileExists(atPath:source.path){return}
    let doc=try sourceDocument(source)
    let sources=audioSources(doc,doc["activeComposition"] as? String)
    if sources.isEmpty{return}
    let composition=AVMutableComposition()
    let sourceVideo=AVURLAsset(url:video)
    let length=CMTime(value:Int64(manifest.completedFrames)*manifest.fps.den,timescale:Int32(manifest.fps.num))
    guard let sourceTrack=try await sourceVideo.loadTracks(withMediaType:.video).first,let videoTrack=composition.addMutableTrack(withMediaType:.video,preferredTrackID:kCMPersistentTrackID_Invalid)else{throw Failure("Cannot prepare video for audio mix")}
    try videoTrack.insertTimeRange(CMTimeRange(start:.zero,duration:length),of:sourceTrack,at:.zero)
    videoTrack.preferredTransform=try await sourceTrack.load(.preferredTransform)
    let start=Double(manifest.firstFrame)*Double(manifest.fps.den)/Double(manifest.fps.num)
    var parameters:[AVMutableAudioMixInputParameters]=[]
    for source in sources {
        let asset=AVURLAsset(url:source.url)
        guard let original=try await asset.loadTracks(withMediaType:.audio).first else{continue}
        let first=max(start,source.begin)
        let sourceStart=first-source.offset
        let available=min(source.end-first,CMTimeGetSeconds(try await asset.load(.duration))-sourceStart,start+CMTimeGetSeconds(length)-first)
        if available<=0{continue}
        guard let track=composition.addMutableTrack(withMediaType:.audio,preferredTrackID:kCMPersistentTrackID_Invalid)else{throw Failure("Cannot allocate audio track")}
        try track.insertTimeRange(CMTimeRange(start:CMTime(seconds:sourceStart,preferredTimescale:48000),duration:CMTime(seconds:available,preferredTimescale:48000)),of:original,at:CMTime(seconds:first-start,preferredTimescale:48000))
        let parameter=AVMutableAudioMixInputParameters(track:track)
        parameter.setVolume(volume(source,start),at:.zero)
        var knots:Set<Double>=[first-start,first+available-start]
        var animated=0
        var nonlinear=false
        for (layer,offset) in source.chain {
            if let fade=layer["_sequenceFadeOut"] as? [Double] {for t in fade {knots.insert(t+offset-start)}}
            for track in layer["tracks"] as? [[String:Any]] ?? [] where track["property"] as? String == "opacity" {
                animated += 1
                if track["interpolation"] as? String != "linear" {nonlinear=true}
                for key in track["keys"] as? [[String:Any]] ?? [] {knots.insert(keySeconds(key)+offset-start)}
            }
        }
        if nonlinear || animated>1 {
            for frame in 0...manifest.completedFrames {knots.insert(Double(frame)*Double(manifest.fps.den)/Double(manifest.fps.num))}
        }
        let times=knots.filter{$0>=first-start && $0<=first+available-start}.sorted()
        for i in 1..<times.count {
            let t0=times[i-1]
            let t1=times[i]
            if t1<=t0 {continue}
            // The inserted track ends at the cut. Sampling its right-open end
            // as zero incorrectly fades the entire final frame interval.
            let right=(start+t1).nextDown
            parameter.setVolumeRamp(fromStartVolume:volume(source,start+t0),toEndVolume:volume(source,right),timeRange:CMTimeRange(start:CMTime(seconds:t0,preferredTimescale:48000),duration:CMTime(seconds:t1-t0,preferredTimescale:48000)))
        }
        parameters.append(parameter)
    }
    if parameters.isEmpty{return}
    let mix=AVMutableAudioMix();mix.inputParameters=parameters
    let fileExtension = video.pathExtension
    let output = video.deletingLastPathComponent().appendingPathComponent(".audio-mix-\(UUID().uuidString).\(fileExtension)")
    defer { try? FileManager.default.removeItem(at: output) }
    let preset: String
    switch codec {
    case "hevc", "hevc-pq", "hevc-hlg": preset = AVAssetExportPresetHEVCHighestQuality
    case "prores422", "prores422-high": preset = AVAssetExportPresetAppleProRes422LPCM
    case "prores4444", "prores4444-high": preset = AVAssetExportPresetAppleProRes4444LPCM
    default: preset = AVAssetExportPresetHighestQuality
    }
    guard let exporter = AVAssetExportSession(asset: composition, presetName: preset) else {
        throw Failure("Audio export unavailable")
    }
    exporter.outputURL = output
    exporter.outputFileType = fileExtension == "mp4" ? .mp4 : .mov
    exporter.audioMix = mix
    exporter.timeRange = CMTimeRange(start: .zero, duration: length)
    exporter.metadata = try await sourceVideo.load(.metadata)
    await exporter.export()
    try demand(exporter.status == .completed,exporter.error?.localizedDescription ?? "Audio mix failed")
    _=try FileManager.default.replaceItemAt(video,withItemAt:output)
}

func inspectAudio(_ url:URL,_ output:URL) async throws {
    let asset=AVURLAsset(url:url)
    guard let track=try await asset.loadTracks(withMediaType:.audio).first else{throw Failure("No audio track")}
    let reader=try AVAssetReader(asset:asset)
    let data=AVAssetReaderTrackOutput(track:track,outputSettings:[AVFormatIDKey:kAudioFormatLinearPCM,AVLinearPCMBitDepthKey:32,AVLinearPCMIsFloatKey:true,AVLinearPCMIsNonInterleaved:false,AVSampleRateKey:48000,AVNumberOfChannelsKey:1])
    reader.add(data);try demand(reader.startReading(),"Cannot decode audio")
    var sum=Double(0),peak=Float(0),count=0,peakIndex=0
    while let sample=data.copyNextSampleBuffer(){guard let buffer=CMSampleBufferGetDataBuffer(sample)else{continue};let length=CMBlockBufferGetDataLength(buffer);var bytes=[UInt8](repeating:0,count:length);try demand(CMBlockBufferCopyDataBytes(buffer,atOffset:0,dataLength:length,destination:&bytes)==noErr,"Cannot copy audio samples");bytes.withUnsafeBytes{raw in for v in raw.bindMemory(to:Float.self){sum+=Double(v*v);if abs(v)>peak{peak=abs(v);peakIndex=count};count+=1}}}
    try demand(reader.status == .completed,"Audio decode failed")
    try JSONSerialization.data(withJSONObject:["samples":count,"rms":sqrt(sum/Double(max(1,count))),"peak":peak,"peakTime":Double(peakIndex)/48000],options:[.prettyPrinted]).write(to:output)
}
// Bounded source-time PCM for language analysis, independent of layer transforms.
func speechAudio(_ url:URL,_ start:Int64,_ end:Int64) async throws {
    try demand(start>=0 && end>start && end<=86400000 && end-start<=120000,"Choose an audio range of at most 120 seconds")
    let asset=AVURLAsset(url:url)
    guard let track=try await asset.loadTracks(withMediaType:.audio).first else{throw Failure("No audio track")}
    let reader=try AVAssetReader(asset:asset)
    reader.timeRange=CMTimeRange(start:CMTime(value:start,timescale:1000),duration:CMTime(value:end-start,timescale:1000))
    let output=AVAssetReaderTrackOutput(track:track,outputSettings:[AVFormatIDKey:kAudioFormatLinearPCM,AVLinearPCMBitDepthKey:32,AVLinearPCMIsFloatKey:true,AVLinearPCMIsBigEndianKey:false,AVLinearPCMIsNonInterleaved:false,AVSampleRateKey:16000,AVNumberOfChannelsKey:1])
    reader.add(output);try demand(reader.startReading(),"Cannot decode source audio")
    var pcm=[Float](repeating:0,count:Int((end-start)*16));var count=0
    while let sample=output.copyNextSampleBuffer(){
        guard let buffer=CMSampleBufferGetDataBuffer(sample)else{throw Failure("Missing audio samples")}
        let timestamp=CMSampleBufferGetPresentationTimeStamp(sample)
        try demand(timestamp.isNumeric,"Audio timestamps unavailable")
        let at=CMTimeConvertScale(timestamp,timescale:16000,method:.roundHalfAwayFromZero).value-start*16
        let length=CMBlockBufferGetDataLength(buffer)
        try demand(length%4==0 && length<=8*1024*1024,"Invalid audio block")
        if length == 0 {continue}
        var values=[Float](repeating:0,count:length/4)
        try values.withUnsafeMutableBytes{bytes in try demand(CMBlockBufferCopyDataBytes(buffer,atOffset:0,dataLength:length,destination:bytes.baseAddress!)==noErr,"Cannot copy audio samples")}
        for (i,value) in values.enumerated(){let index=at+Int64(i);if index>=0 && index<Int64(pcm.count){try demand(value.isFinite,"Invalid audio value");pcm[Int(index)]=value;count+=1}}
    }
    try demand(reader.status == .completed && count>0,reader.error?.localizedDescription ?? "No audio in requested range")
    pcm.withUnsafeBytes{FileHandle.standardOutput.write(Data($0))}
}
func projectOrigin(_ url:URL) async throws {
    let asset=AVURLAsset(url:url)
    let metadata=try await asset.load(.metadata)
    var legacy:Data?=nil
    var xml:Data?=nil
    for item in metadata.prefix(256) {
        guard let text=try? await item.load(.stringValue),text.utf8.count<=32768,let data=text.data(using:.utf8) else {continue}
        if text.hasPrefix("<x:xmpmeta") && text.contains("urn:aetherflow:render-origin:2") {
            try demand(xml == nil || xml == data,"Conflicting render XML metadata")
            xml=data
        } else if data.count<=8192,let object=try? JSONSerialization.jsonObject(with:data) as? [String:Any],object["format"] as? String == "aetherflow.render-origin" {
            try demand(legacy == nil || legacy == data,"Conflicting legacy render metadata")
            legacy=data
        }
    }
    if let data=xml ?? legacy {FileHandle.standardOutput.write(data);return}
    throw Failure("No AetherFlow project link in this movie")
}
// Explicit local microphone capture, bounded at 60 seconds. No speech
// transcription, network or microphone access in any other helper command.
private final class DictationPCM: @unchecked Sendable {
    private let lock=NSLock()
    private var pending=[Int16](), envelope=[Float]()
    private var phase=0.0, sum=0.0, count=0
    private(set) var total=0
    func ingest(_ values:[Float],_ rate:Double) {
        lock.lock();defer{lock.unlock()}
        guard rate>=16000 && rate<=192000 && total<960000 else{return}
        for v in values {
            let sample=Double(v.isFinite ? max(-1,min(1,v)) : 0)
            sum+=sample;count+=1;phase+=16000
            if phase>=rate {
                phase-=rate
                let out=Int16(max(-32767,min(32767,(sum/Double(count)*32767).rounded())))
                sum=0;count=0;pending.append(out);total+=1
                if total % 100 == 0 {
                    let range=pending.suffix(100);envelope.append(Float(range.map{abs(Int($0))}.max() ?? 0)/32767)
                    if envelope.count>32{envelope.removeFirst(envelope.count-32)}
                }
                if total>=960000{break}
            }
        }
    }
    func snapshot(_ final:Bool)->([Float],[Int16],Int) {
        lock.lock();defer{lock.unlock()}
        let level=Array(envelope.suffix(24))
        let quiet=level.suffix(16).allSatisfy{$0<0.018}
        let ready=final || pending.count>=288000 || (pending.count>=144000 && quiet)
        var chunk=[Int16]()
        if ready && pending.count>=16 {let n=(pending.count/16)*16;chunk=Array(pending.prefix(n));pending.removeFirst(n)}
        return(level,chunk,total)
    }
}
private func dictationWave(_ pcm:[Int16],_ path:URL)throws {
    try demand(!pcm.isEmpty && pcm.count<=960000,"Invalid dictation PCM chunk")
    var data=Data()
    func ascii(_ s:String){data.append(contentsOf:s.utf8)}
    func u16(_ n:UInt16){var x=n.littleEndian;withUnsafeBytes(of:&x){data.append(contentsOf:$0)}}
    func u32(_ n:UInt32){var x=n.littleEndian;withUnsafeBytes(of:&x){data.append(contentsOf:$0)}}
    ascii("RIFF");u32(UInt32(36+pcm.count*2));ascii("WAVEfmt ");u32(16);u16(1);u16(1)
    u32(16000);u32(32000);u16(2);u16(16);ascii("data");u32(UInt32(pcm.count*2))
    for n in pcm{u16(UInt16(bitPattern:n))}
    try data.write(to:path,options:.atomic)
}
private func dictationEvent(_ value:[String:Any])throws {
    var b=try JSONSerialization.data(withJSONObject:value,options:[]);b.append(10);FileHandle.standardOutput.write(b)
}
private final class DictationStop: @unchecked Sendable {
    private let lock=NSLock();private var value=false
    func stop(){lock.lock();value=true;lock.unlock()}
    func stopped()->Bool{lock.lock();defer{lock.unlock()};return value}
}
func recordDictation(_ output:URL) async throws {
    guard await AVCaptureDevice.requestAccess(for:.audio) else{throw Failure("Microphone access was not granted.")}
    let engine=AVAudioEngine(),input=engine.inputNode,format=input.outputFormat(forBus:0)
    try demand(format.channelCount>0 && format.sampleRate>=16000 && format.sampleRate<=192000,"Unsupported microphone input format")
    let pcm=DictationPCM(),stop=DictationStop()
    input.installTap(onBus:0,bufferSize:1024,format:format){buffer,_ in
        guard let channels=buffer.floatChannelData else{return}
        let n=Int(buffer.frameLength),c=Int(buffer.format.channelCount)
        guard n<=65536 && c>0 && c<=16 else{return}
        var mono=[Float](repeating:0,count:n)
        for channel in 0..<c{for i in 0..<n{mono[i]+=channels[channel][i]/Float(c)}}
        pcm.ingest(mono,buffer.format.sampleRate)
    }
    defer{input.removeTap(onBus:0);engine.stop()}
    try engine.start()
    DispatchQueue.global(qos:.utility).async { _=readLine();stop.stop() }
    try dictationEvent(["state":"ready"])
    let clock=ContinuousClock();let start=clock.now
    var index=0,duration=0
    func emit(_ chunk:[Int16])throws{
        guard !chunk.isEmpty else{return}
        try demand(index<64,"Too many dictation chunks")
        let ms=chunk.count/16
        let path=output.deletingLastPathComponent().appendingPathComponent("chunk-\(index).wav")
        try dictationWave(chunk,path);try dictationEvent(["state":"chunk","index":index,"duration_ms":ms,"silent":chunk.allSatisfy{abs(Int($0))<=2}]);duration+=ms;index+=1
    }
    while !stop.stopped() && clock.now-start < .seconds(60) {
        let (wave,chunk,total)=pcm.snapshot(false)
        try dictationEvent(["state":"waveform","values":wave]);try emit(chunk)
        if total>=960000{break}
        try await Task.sleep(nanoseconds:100_000_000)
    }
    engine.stop();let (_,last,_)=pcm.snapshot(true);try emit(last)
    try demand(duration>0 && duration<=60000,"No microphone input captured")
    try dictationEvent(["state":"finished","duration_ms":duration,"chunks":index])
}
func dictationPCMSelfTest(_ output:URL)throws {
    let pcm=DictationPCM();pcm.ingest([Float](repeating:0,count:4800),48000)
    let (silence,_,_)=pcm.snapshot(false);try demand(!silence.isEmpty&&silence.allSatisfy{$0==0},"Silence waveform failed")
    pcm.ingest((0..<48000).map{Float(sin(Double($0)*0.1))*0.5},48000)
    let (levels,chunk,total)=pcm.snapshot(true)
    try demand(total==17600 && chunk.count==17600 && levels.contains{$0>0.3},"Synthetic PCM waveform or sample count mismatch")
    try dictationWave(chunk,output)
}

@main struct Main {
    static func main() async {
        do {
            let a=CommandLine.arguments
            try demand(a.count>=2,"afs-movie: encode, inspect, probe, frame or play")
            if a[1] == "encode" && (4...6).contains(a.count) {try await encode(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]),a.count>=5 ? a[4] : "h264",a.count==6 ? a[5] : "legacy")}
            else if a[1] == "pixel-probe" && a.count==6 {try moviePixelProbe(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]),a[4],a[5])}
            else if a[1] == "artwork" && a.count==4 {try artwork(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "artwork-premul-pixels" && a.count==3 {try artworkPremultipliedPixels(URL(fileURLWithPath:a[2]))}
            else if a[1] == "pdf-jpeg-imageio-png" && a.count==3 {try pdfJPEGImageIOPNG(URL(fileURLWithPath:a[2]))}
            else if a[1] == "pdf-jpeg-imageio-metadata" && a.count==3 {try pdfJPEGImageIOMetadata(URL(fileURLWithPath:a[2]))}
            else if a[1] == "psd-gpu-decode" && a.count==4 {try psdImageIOGPUDecode(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "vector-artwork" && a.count==3 {try editableArtwork(URL(fileURLWithPath:a[2]))}
            else if a[1] == "vector-artwork-gpu" && a.count==3 {try gpuVectorArtwork(URL(fileURLWithPath:a[2]))}
            else if a[1] == "vector-artwork-gpu-payload" && a.count==4 {try gpuVectorArtwork(URL(fileURLWithPath:a[2]), imagePayloadOutput: URL(fileURLWithPath:a[3]))}
            else if a[1] == "vector-artwork-gpu-outline-raster" && a.count==4 {try gpuVectorArtwork(URL(fileURLWithPath:a[2]), outlineRasterOutput: URL(fileURLWithPath:a[3]))}
            else if a[1] == "inspect" && a.count==4 {try await inspect(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "inspect-samples" && a.count==5 {try await inspectSamples(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]),a[4])}
            else if a[1] == "inspect-audio" && a.count==4 {try await inspectAudio(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "record-dictation" && a.count==3 {try await recordDictation(URL(fileURLWithPath:a[2]))}
            else if a[1] == "dictation-pcm-self-test" && a.count==3 {try dictationPCMSelfTest(URL(fileURLWithPath:a[2]))}
            else if a[1] == "speech-pcm" && a.count==5,let start=Int64(a[3]),let end=Int64(a[4]) {try await speechAudio(URL(fileURLWithPath:a[2]),start,end)}
            else if a[1] == "audio-plan" && a.count==3 {
                let doc=try sourceDocument(URL(fileURLWithPath:a[2]))
                let plan=audioSources(doc,doc["activeComposition"] as? String).map{["begin":$0.begin,"end":$0.end,"offset":$0.offset]}
                FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:plan,options:[.sortedKeys]))
            }
            else if a[1] == "project-origin" && a.count==3 {try await projectOrigin(URL(fileURLWithPath:a[2]))}
            else if a[1] == "probe" && a.count==3 {try await probe(URL(fileURLWithPath:a[2]))}
            else if a[1] == "frame" && a.count==6, let num=Int64(a[3]),let den=Int32(a[4]) {let result=try await frame(URL(fileURLWithPath:a[2]),num,den,URL(fileURLWithPath:a[5]));FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:result,options:[.sortedKeys]))}
            else if a[1] == "frame-if-exact" && a.count==6, let num=Int64(a[3]),let den=Int32(a[4]) {let result=try await frame(URL(fileURLWithPath:a[2]),num,den,URL(fileURLWithPath:a[5]),requireExactPTS:true);FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:result,options:[.sortedKeys]))}
            else if a[1] == "frame-server" && a.count==2 {try await frameServer()}
            else if a[1] == "yuv-reader-reuse-diff" && (a.count==4 || a.count==5) {
                var sources = [URL(fileURLWithPath: a[2])]
                if a.count == 5 { sources.append(URL(fileURLWithPath: a[4])) }
                try await yuvReaderReuseDifferential(
                    sources, URL(fileURLWithPath: a[3]))
            }
            else if a[1] == "play" && a.count==4,let seconds=Double(a[3]),seconds.isFinite,seconds>=0 {try await playAudio(URL(fileURLWithPath:a[2]),seconds)}
            else {throw Failure("Unknown operation")}
        } catch {FileHandle.standardError.write(Data("\(error)\n".utf8));exit(1)}
    }
}
