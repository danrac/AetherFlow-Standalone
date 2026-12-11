// Native compute capability evidence, with no software fallback or overrides.
// Build on the host (the resulting executable needs no guest CLT):
// xcrun clang -mmacosx-version-min=26.0 -fobjc-arc -O2 metal_probe.m -framework Foundation -framework Metal -o metal-probe
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>

static int finish(NSMutableDictionary *result, BOOL ok, NSString *phase, NSString *error) {
    result[@"ok"] = @(ok);
    result[@"phase"] = phase;
    if (error) result[@"error"] = error;
    NSData *data = [NSJSONSerialization dataWithJSONObject:result options:NSJSONWritingSortedKeys error:nil];
    if (!data || data.length > 65536) return 2;
    fwrite(data.bytes, 1, data.length, stdout);
    fputc('\n', stdout);
    return ok ? 0 : 1;
}

int main(void) {
    @autoreleasepool {
        NSMutableDictionary *result = [@{
            @"format": @"aetherflow.native-metal-probe.v1",
            @"os": NSProcessInfo.processInfo.operatingSystemVersionString,
            @"probe_scope": @"native Metal device, runtime shader compilation and exact integer compute",
            @"model_inference_claimed": @NO,
            @"software_fallback_used": @NO
        } mutableCopy];
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        NSArray<id<MTLDevice>> *devices = MTLCopyAllDevices();
        NSMutableArray *names = [NSMutableArray array];
        for (id<MTLDevice> item in devices) [names addObject:item.name ?: @""];
        result[@"enumerated_devices"] = names;
        if (!device) return finish(result, NO, @"device", @"No native Metal device is available");
        result[@"device"] = @{
            @"name": device.name ?: @"", @"registry_id": @(device.registryID),
            @"low_power": @(device.lowPower), @"removable": @(device.removable),
            @"unified_memory": @(device.hasUnifiedMemory),
            @"recommended_max_working_set_bytes": @(device.recommendedMaxWorkingSetSize),
            @"max_buffer_length": @(device.maxBufferLength),
            @"max_threads_per_threadgroup": @[@(device.maxThreadsPerThreadgroup.width), @(device.maxThreadsPerThreadgroup.height), @(device.maxThreadsPerThreadgroup.depth)]
        };
        NSMutableDictionary *families = [NSMutableDictionary dictionary];
        NSDictionary<NSString *, NSNumber *> *known = @{
            @"apple1": @(MTLGPUFamilyApple1), @"apple2": @(MTLGPUFamilyApple2),
            @"apple3": @(MTLGPUFamilyApple3), @"apple4": @(MTLGPUFamilyApple4),
            @"apple5": @(MTLGPUFamilyApple5), @"apple6": @(MTLGPUFamilyApple6),
            @"apple7": @(MTLGPUFamilyApple7), @"apple8": @(MTLGPUFamilyApple8),
            @"apple9": @(MTLGPUFamilyApple9), @"apple10": @(MTLGPUFamilyApple10),
            @"mac2": @(MTLGPUFamilyMac2), @"common1": @(MTLGPUFamilyCommon1),
            @"common2": @(MTLGPUFamilyCommon2), @"common3": @(MTLGPUFamilyCommon3),
            @"metal3": @(MTLGPUFamilyMetal3), @"metal4": @(MTLGPUFamilyMetal4)
        };
        for (NSString *name in known) families[name] = @([device supportsFamily:(MTLGPUFamily)known[name].integerValue]);
        result[@"families"] = families;
        NSError *error = nil;
        NSString *source = @"#include <metal_stdlib>\nusing namespace metal;\nkernel void acceptance_probe(device const uint *input [[buffer(0)]], device uint *output [[buffer(1)]], uint i [[thread_position_in_grid]]) { if (i < 1024) output[i] = input[i] * 3u + 7u; }\n";
        id<MTLLibrary> library = [device newLibraryWithSource:source options:nil error:&error];
        if (!library) return finish(result, NO, @"compile", error.localizedDescription ?: @"Metal runtime shader compilation failed");
        id<MTLFunction> function = [library newFunctionWithName:@"acceptance_probe"];
        id<MTLComputePipelineState> pipeline = [device newComputePipelineStateWithFunction:function error:&error];
        if (!pipeline) return finish(result, NO, @"pipeline", error.localizedDescription ?: @"Metal compute pipeline failed");
        id<MTLBuffer> input = [device newBufferWithLength:1024 * sizeof(uint32_t) options:MTLResourceStorageModeShared];
        id<MTLBuffer> output = [device newBufferWithLength:1024 * sizeof(uint32_t) options:MTLResourceStorageModeShared];
        if (!input || !output) return finish(result, NO, @"allocation", @"Metal shared buffer allocation failed");
        for (uint32_t i = 0; i < 1024; ++i) ((uint32_t *)input.contents)[i] = i;
        memset(output.contents, 0, output.length);
        id<MTLCommandQueue> queue = [device newCommandQueue];
        id<MTLCommandBuffer> command = [queue commandBuffer];
        id<MTLComputeCommandEncoder> encoder = [command computeCommandEncoder];
        if (!queue || !command || !encoder) return finish(result, NO, @"encoder", @"Metal compute command admission failed");
        [encoder setComputePipelineState:pipeline];
        [encoder setBuffer:input offset:0 atIndex:0];
        [encoder setBuffer:output offset:0 atIndex:1];
        NSUInteger group = MIN((NSUInteger)256, pipeline.maxTotalThreadsPerThreadgroup);
        if (!group) return finish(result, NO, @"pipeline", @"Metal reported zero admissible threads per group");
        [encoder dispatchThreads:MTLSizeMake(1024, 1, 1) threadsPerThreadgroup:MTLSizeMake(group, 1, 1)];
        [encoder endEncoding];
        [command commit];
        [command waitUntilCompleted];
        if (command.status != MTLCommandBufferStatusCompleted) return finish(result, NO, @"dispatch", command.error.localizedDescription ?: @"Metal command did not complete");
        NSUInteger mismatches = 0;
        for (uint32_t i = 0; i < 1024; ++i) if (((uint32_t *)output.contents)[i] != i * 3u + 7u) ++mismatches;
        result[@"compute"] = @{
            @"elements": @1024, @"mismatches": @(mismatches),
            @"kernel": @"uint output[i] = input[i] * 3 + 7",
            @"thread_execution_width": @(pipeline.threadExecutionWidth),
            @"gpu_seconds": @(MAX(0.0, command.GPUEndTime - command.GPUStartTime))
        };
        return finish(result, mismatches == 0, @"complete", mismatches ? @"Native compute results differ from the independent integer oracle" : nil);
    }
}
