// Bounded macOS encoding helper. No network, project mutation, or script evaluation.
// Legacy AVAssetWriter adaptor keeps the macOS 13 deployment target.
import Foundation
import AVFoundation
import CoreGraphics
import ImageIO

struct Rational: Decodable { let num: Int64; let den: Int64 }
struct Manifest: Decodable { let status: String; let firstFrame: Int; let lastFrame: Int; let completedFrames: Int; let width: Int; let height: Int; let fps: Rational }
struct Failure: Error, CustomStringConvertible { let description: String; init(_ s: String) { description = s } }
func demand(_ condition: Bool, _ message: String) throws { if !condition { throw Failure(message) } }
func encode(_ directory: URL, _ destination: URL, _ codec: String = "h264") async throws {
    try demand(["h264","prores422","prores4444"].contains(codec),"Unsupported video codec")
    let prores = codec != "h264", alpha = codec == "prores4444"
    let data = try Data(contentsOf: directory.appendingPathComponent("manifest.json"))
    try demand(data.count <= 1_048_576, "Manifest exceeds limit")
    let m = try JSONDecoder().decode(Manifest.self, from: data)
    try demand(m.firstFrame >= 0 && m.lastFrame >= m.firstFrame && m.lastFrame <= 216_000, "Invalid frame range")
    try demand(m.status == "complete" && m.completedFrames == m.lastFrame-m.firstFrame+1 && (1...3600).contains(m.completedFrames), "A complete bounded sequence is required")
    try demand(m.width > 0 && m.height > 0 && m.width <= 4096 && m.height <= 4096 && m.width*m.height <= 2_073_600, "Unsupported dimensions")
    try demand(m.width % 2 == 0 && m.height % 2 == 0, "Video encoding requires even dimensions; PNG frames are preserved")
    try demand(m.fps.num > 0 && m.fps.num <= Int64(Int32.max) && m.fps.den > 0 && m.fps.den <= Int64(Int32.max), "Unsupported frame rate")
    try demand(!FileManager.default.fileExists(atPath: destination.path), "Output already exists")
    let writer = try AVAssetWriter(outputURL: destination, fileType: prores ? .mov : .mp4)
    var transfer = AVVideoTransferFunction_ITU_R_709_2
    var usesSRGB = false
    if #available(macOS 15.0, *) { transfer = AVVideoTransferFunction_IEC_sRGB; usesSRGB = true }
    writer.movieTimeScale = Int32(m.fps.num)
    var settings: [String:Any] = [AVVideoCodecKey:prores ? (alpha ? AVVideoCodecType.proRes4444 : AVVideoCodecType.proRes422) : AVVideoCodecType.h264, AVVideoWidthKey:m.width, AVVideoHeightKey:m.height,
        AVVideoColorPropertiesKey:[AVVideoColorPrimariesKey:AVVideoColorPrimaries_ITU_R_709_2, AVVideoTransferFunctionKey:transfer, AVVideoYCbCrMatrixKey:AVVideoYCbCrMatrix_ITU_R_709_2]]
    if !prores {settings[AVVideoCompressionPropertiesKey]=[AVVideoAverageBitRateKey:max(1_000_000,m.width*m.height*5), AVVideoMaxKeyFrameIntervalKey:30]}
    let input = AVAssetWriterInput(mediaType:.video, outputSettings:settings)
    input.expectsMediaDataInRealTime = false
    input.mediaTimeScale = Int32(m.fps.num)
    let attributes: [String:Any] = [kCVPixelBufferPixelFormatTypeKey as String:kCVPixelFormatType_32BGRA,kCVPixelBufferWidthKey as String:m.width,kCVPixelBufferHeightKey as String:m.height,kCVPixelBufferCGImageCompatibilityKey as String:true,kCVPixelBufferCGBitmapContextCompatibilityKey as String:true]
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput:input, sourcePixelBufferAttributes:attributes)
    try demand(writer.canAdd(input), "Video encoder is unavailable")
    writer.add(input)
    try demand(writer.startWriting(), writer.error?.localizedDescription ?? "Cannot start video encoder")
    writer.startSession(atSourceTime:.zero)
    for index in 0..<m.completedFrames {
        let deadline = Date().addingTimeInterval(30)
        while !input.isReadyForMoreMediaData {
            try demand(writer.status == .writing && Date() < deadline, writer.error?.localizedDescription ?? "Encoder timed out")
            try await Task.sleep(nanoseconds:2_000_000)
        }
        try autoreleasepool {
            let url = directory.appendingPathComponent(String(format:"frame-%06d.png",m.firstFrame+index))
            guard let source = CGImageSourceCreateWithURL(url as CFURL,nil),
                  let props = CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any],
                  props[kCGImagePropertyPixelWidth] as? Int == m.width, props[kCGImagePropertyPixelHeight] as? Int == m.height,
                  let image = CGImageSourceCreateImageAtIndex(source,0,nil),
                  let space = CGColorSpace(name:CGColorSpace.extendedLinearSRGB) else { throw Failure("Invalid sequence image") }
            var pixels = [Float](repeating:0,count:m.width*m.height*4)
            try pixels.withUnsafeMutableBytes { memory in
                guard let context = CGContext(data:memory.baseAddress,width:m.width,height:m.height,bitsPerComponent:32,bytesPerRow:m.width*16,space:space,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else {throw Failure("Cannot prepare color conversion")}
                // ImageIO/Quartz converts sRGB PNG into premultiplied linear RGB.
                // Encoding the premultiplied RGB flattens transparency over black in linear light.
                context.draw(image,in:CGRect(x:0,y:0,width:m.width,height:m.height))
            }
            guard let pool = adaptor.pixelBufferPool else { throw Failure("No video pixel buffer pool") }
            var optional: CVPixelBuffer?
            try demand(CVPixelBufferPoolCreatePixelBuffer(nil,pool,&optional) == kCVReturnSuccess,"Video buffer allocation failed")
            guard let buffer=optional else {throw Failure("No video buffer")}
            CVPixelBufferLockBaseAddress(buffer,[])
            defer { CVPixelBufferUnlockBaseAddress(buffer,[]) }
            guard let base=CVPixelBufferGetBaseAddress(buffer) else {throw Failure("No pixel memory")}
            let out=base.assumingMemoryBound(to:UInt8.self), stride=CVPixelBufferGetBytesPerRow(buffer)
            func channel(_ value:Float)->UInt8 {
                let x=min(1,max(0,Double(value)))
                let s = usesSRGB ? (x <= 0.0031308 ? 12.92*x : 1.055*pow(x,1/2.4)-0.055) : (x < 0.018 ? 4.5*x : 1.099*pow(x,0.45)-0.099)
                return UInt8(min(255,max(0,(s*255).rounded())))
            }
            for y in 0..<m.height { for x in 0..<m.width {
                let src=(y*m.width+x)*4, dst=y*stride+x*4
                let a = max(0,min(1,pixels[src+3]))
                let divisor:Float = alpha && a > 0 ? a : 1
                out[dst]=channel(pixels[src+2]/divisor);out[dst+1]=channel(pixels[src+1]/divisor);out[dst+2]=channel(pixels[src]/divisor);out[dst+3]=alpha ? UInt8((a*255).rounded()) : 255
            }}
            let time=CMTime(value:Int64(index)*m.fps.den,timescale:Int32(m.fps.num))
            try demand(adaptor.append(buffer,withPresentationTime:time),writer.error?.localizedDescription ?? "Cannot append frame")
        }
    }
    writer.endSession(atSourceTime:CMTime(value:Int64(m.completedFrames)*m.fps.den,timescale:Int32(m.fps.num)))
    input.markAsFinished()
    await writer.finishWriting()
    try demand(writer.status == .completed,writer.error?.localizedDescription ?? "Video export failed")
    try await mixAudio(directory,destination,m,codec)
    let summary: [String:Any] = ["status":"complete","codec":codec,"frames":m.completedFrames,"transfer":usesSRGB ? "IEC_sRGB" : "ITU_R_709_2"]
    print(String(data:try JSONSerialization.data(withJSONObject:summary,options:[.sortedKeys]),encoding:.utf8)!)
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

func probe(_ url: URL) async throws {
    let asset=AVURLAsset(url:url)
    let duration=try await asset.load(.duration)
    let videos=try await asset.loadTracks(withMediaType:.video)
    let audios=try await asset.loadTracks(withMediaType:.audio)
    let seconds=CMTimeGetSeconds(duration)
    try demand(seconds.isFinite && seconds>0 && seconds<=86400,"Media duration must be within one day")
    let result:[String:Any] = ["duration":seconds,"video":!videos.isEmpty,"audio":!audios.isEmpty]
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:result))
}
func frame(_ url: URL,_ num:Int64,_ den:Int32,_ output:URL) async throws {
    try demand(num>=0 && den>0,"Invalid frame time")
    try demand(!FileManager.default.fileExists(atPath:output.path),"Output already exists")
    let generator=AVAssetImageGenerator(asset:AVURLAsset(url:url))
    generator.appliesPreferredTrackTransform=true
    generator.maximumSize=CGSize(width:1920,height:1080)
    generator.requestedTimeToleranceBefore = .zero
    generator.requestedTimeToleranceAfter = .zero
    let image=try generator.copyCGImage(at:CMTime(value:num,timescale:den),actualTime:nil)
    guard let destination=CGImageDestinationCreateWithURL(output as CFURL,"public.png" as CFString,1,nil) else {throw Failure("Cannot create frame output")}
    CGImageDestinationAddImage(destination,image,nil)
    try demand(CGImageDestinationFinalize(destination),"Cannot finish frame output")
}

struct AudioSource {let url:URL;let chain:[([String:Any],Double)];let begin:Double;let end:Double;let offset:Double}
func keySeconds(_ key:[String:Any])->Double {guard let t=key["time"] as? [String:Any],let n=t["num"] as? NSNumber,let d=t["den"] as? NSNumber else{return 0};return n.doubleValue/d.doubleValue}
func layerVolume(_ layer:[String:Any],_ time:Double)->Float {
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
func seconds(_ value:Any?,_ fallback:Double=0)->Double {
    guard let t=value as? [String:Any],let n=t["num"] as? NSNumber,let d=t["den"] as? NSNumber,d.doubleValue>0 else{return fallback};return n.doubleValue/d.doubleValue
}
func audioSources(_ document:[String:Any],_ composition:String?,_ chain:[([String:Any],Double)]=[],_ begin:Double=0,_ end:Double=86400,_ offset:Double=0,_ depth:Int=0)->[AudioSource] {
    if depth>=8{return []}
    let comps=document["compositions"] as? [[String:Any]] ?? []
    guard let comp=comps.first(where:{$0["id"] as? String == composition}) ?? comps.first else{return []}
    let duration=seconds(comp["duration"])
    let finish=min(end,offset+duration)
    let items=document["assets"] as? [[String:Any]] ?? []
    var result:[AudioSource]=[]
    for layer in comp["layers"] as? [[String:Any]] ?? [] {
        guard layer["visible"] as? Bool != false,let source=layer["source"] as? String else{continue}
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
func sourceDocument(_ source:URL)throws->[String:Any] {let bytes=try Data(contentsOf:source);try demand(bytes.count<=1_048_576,"Source document too large");guard var doc=try JSONSerialization.jsonObject(with:bytes) as? [String:Any] else{throw Failure("Invalid source document")};var assets=doc["assets"] as? [[String:Any]] ?? [];for i in assets.indices {if let path=assets[i]["path"] as? String,!path.hasPrefix("/"){assets[i]["path"]=source.deletingLastPathComponent().appendingPathComponent(path).path}};doc["assets"]=assets;return doc}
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
        for frame in 0..<manifest.completedFrames {
            let t0=Double(frame)*Double(manifest.fps.den)/Double(manifest.fps.num)
            let t1=Double(frame+1)*Double(manifest.fps.den)/Double(manifest.fps.num)
            parameter.setVolumeRamp(fromStartVolume:volume(source,start+t0),toEndVolume:volume(source,start+t1),timeRange:CMTimeRange(start:CMTime(value:Int64(frame)*manifest.fps.den,timescale:Int32(manifest.fps.num)),duration:CMTime(value:manifest.fps.den,timescale:Int32(manifest.fps.num))))
        }
        parameters.append(parameter)
    }
    if parameters.isEmpty{return}
    let mix=AVMutableAudioMix();mix.inputParameters=parameters
    let output=video.deletingLastPathComponent().appendingPathComponent(".audio-mix-\(UUID().uuidString).\(codec == "h264" ? "mp4" : "mov")")
    defer{try? FileManager.default.removeItem(at:output)}
    guard let exporter=AVAssetExportSession(asset:composition,presetName:codec == "h264" ? AVAssetExportPresetHighestQuality : (codec == "prores4444" ? AVAssetExportPresetAppleProRes4444LPCM : AVAssetExportPresetAppleProRes422LPCM))else{throw Failure("Audio export unavailable")}
    exporter.outputURL=output;exporter.outputFileType = codec == "h264" ? .mp4 : .mov;exporter.audioMix=mix;exporter.timeRange=CMTimeRange(start:.zero,duration:length)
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
    var sum=Double(0),peak=Float(0),count=0
    while let sample=data.copyNextSampleBuffer(){guard let buffer=CMSampleBufferGetDataBuffer(sample)else{continue};let length=CMBlockBufferGetDataLength(buffer);var bytes=[UInt8](repeating:0,count:length);try demand(CMBlockBufferCopyDataBytes(buffer,atOffset:0,dataLength:length,destination:&bytes)==noErr,"Cannot copy audio samples");bytes.withUnsafeBytes{raw in for v in raw.bindMemory(to:Float.self){sum+=Double(v*v);peak=max(peak,abs(v));count+=1}}}
    try demand(reader.status == .completed,"Audio decode failed")
    try JSONSerialization.data(withJSONObject:["samples":count,"rms":sqrt(sum/Double(max(1,count))),"peak":peak],options:[.prettyPrinted]).write(to:output)
}
@main struct Main {
    static func main() async {
        do {
            let a=CommandLine.arguments
            try demand(a.count>=3,"afs-movie: encode, inspect, probe, frame or play")
            if a[1] == "encode" && (a.count==4 || a.count==5) {try await encode(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]),a.count==5 ? a[4] : "h264")}
            else if a[1] == "inspect" && a.count==4 {try await inspect(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "inspect-audio" && a.count==4 {try await inspectAudio(URL(fileURLWithPath:a[2]),URL(fileURLWithPath:a[3]))}
            else if a[1] == "probe" && a.count==3 {try await probe(URL(fileURLWithPath:a[2]))}
            else if a[1] == "frame" && a.count==6, let num=Int64(a[3]),let den=Int32(a[4]) {try await frame(URL(fileURLWithPath:a[2]),num,den,URL(fileURLWithPath:a[5]))}
            else if a[1] == "play" && a.count==4,let seconds=Double(a[3]),seconds.isFinite,seconds>=0 {try await playAudio(URL(fileURLWithPath:a[2]),seconds)}
            else {throw Failure("Unknown operation")}
        } catch {FileHandle.standardError.write(Data("\(error)\n".utf8));exit(1)}
    }
}
