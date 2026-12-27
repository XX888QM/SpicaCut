#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <pwd.h>
#include <sys/stat.h>
#include <unistd.h>

bool yx_isolated_home(const char *path) {
    struct passwd entry, *user = NULL;
    char buffer[16384];
    struct stat home, account;
    if (getpwuid_r(getuid(), &entry, buffer, sizeof(buffer), &user) || !user ||
        stat(user->pw_dir, &account) || stat(path, &home)) return false;
    return S_ISDIR(home.st_mode) && (home.st_dev != account.st_dev || home.st_ino != account.st_ino);
}

const char *yx_render_hidden_window(NSView *web, const char *path) {
    @autoreleasepool {
        @try {
            if (!NSThread.isMainThread) return "窗口渲染需要主线程";
            NSWindow *window = web.window;
            NSView *frame = window.contentView.superview;
            if (!window || window.visible) return "需要本应用的隐藏窗口";
            if (!frame || ![web isDescendantOf:frame]) return "网页尚未挂在窗口内";
            [frame layoutSubtreeIfNeeded];
            [frame displayIfNeeded];
            [CATransaction flush];
            CALayer *root = frame.layer;
            CALayer *node = web.layer;
            if (!root) return "窗口外框没有图层";
            if (!node) return "网页没有图层";
            while (node && node != root) node = node.superlayer;
            if (!node) return "网页图层尚未挂到窗口外框";
            while (root.superlayer) root = root.superlayer;
            if (root.hidden || frame.layer.hidden || web.layer.hidden) return "窗口或网页图层被隐藏";
            if (CGRectIsEmpty(root.bounds)) return "窗口根图层尺寸为空";
            if (!CGSizeEqualToSize(root.bounds.size, frame.bounds.size)) return "窗口根图层与外框尺寸不一致";
            NSUInteger width = ceil(root.bounds.size.width);
            NSUInteger height = ceil(root.bounds.size.height);
            id<MTLDevice> device = MTLCreateSystemDefaultDevice();
            id<MTLCommandQueue> queue = [device newCommandQueue];
            MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm
                                                                                           width:width height:height mipmapped:NO];
            desc.storageMode = MTLStorageModeShared;
            desc.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite;
            id<MTLTexture> texture = [device newTextureWithDescriptor:desc];
            if (!queue || !texture) return "无法为窗口分配渲染纹理";
            CARenderer *renderer = [CARenderer rendererWithMTLTexture:texture options:@{
                kCARendererMetalCommandQueue: queue,
                kCARendererColorSpace: (__bridge id)NSColorSpace.sRGBColorSpace.CGColorSpace
            }];
            if (!renderer) return "无法创建窗口渲染器";
            @try {
                renderer.layer = root;
                renderer.bounds = root.bounds;
                [CATransaction flush];
                [renderer beginFrameAtTime:CACurrentMediaTime() timeStamp:NULL];
                [renderer addUpdateRect:root.bounds];
                [renderer render];
                [renderer endFrame];
                id<MTLCommandBuffer> fence = [queue commandBuffer];
                [fence commit];
                [fence waitUntilCompleted];
                if (fence.status != MTLCommandBufferStatusCompleted) return "窗口渲染未完成";
            } @finally {
                renderer.layer = nil;
                [CATransaction flush];
            }
            NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                pixelsWide:width pixelsHigh:height bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
                isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:0 bytesPerRow:width * 4 bitsPerPixel:32];
            uint8_t *pixels = bitmap.bitmapData;
            if (!pixels) return "无法分配窗口位图";
            BOOL hasContent = NO;
            for (NSUInteger y = 0; y < height; y++) {
                uint8_t *row = pixels + y * bitmap.bytesPerRow;
                [texture getBytes:row bytesPerRow:bitmap.bytesPerRow
                       fromRegion:MTLRegionMake2D(0, height - 1 - y, width, 1) mipmapLevel:0];
                for (NSUInteger x = 0; !hasContent && x < width; x++) hasContent = row[x * 4 + 3] != 0;
            }
            if (!hasContent) return "渲染的窗口为空";
            bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
            NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            if (!png.length || ![png writeToFile:[NSString stringWithUTF8String:path] options:NSDataWritingAtomic error:nil]) return "无法保存窗口 PNG";
            return NULL;
        } @catch (NSException *exception) {
            return "窗口图层渲染异常";
        }
    }
}
