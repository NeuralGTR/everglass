#import <AppKit/AppKit.h>
@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned)w height:(unsigned)h refreshRate:(double)r;
@end
@interface CGVirtualDisplaySettings : NSObject
@property unsigned hiDPI; @property (retain) NSArray *modes;
@end
@interface CGVirtualDisplayDescriptor : NSObject
@property (retain) dispatch_queue_t queue; @property (retain) NSString *name; @property unsigned maxPixelsWide, maxPixelsHigh, productID, vendorID, serialNum; @property CGSize sizeInMillimeters;
@end
@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)d;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)s;
@property (readonly) unsigned displayID;
@end
int main() { @autoreleasepool {
  [NSApplication sharedApplication];
  CGVirtualDisplayDescriptor *d = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
  d.queue = dispatch_get_main_queue(); d.name = @"Second"; d.maxPixelsWide = 2880; d.maxPixelsHigh = 1800; d.sizeInMillimeters = CGSizeMake(330, 206); d.productID = 1; d.vendorID = 2; d.serialNum = 3;
  CGVirtualDisplay *v = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:d];
  CGVirtualDisplaySettings *s = [NSClassFromString(@"CGVirtualDisplaySettings") new]; s.hiDPI = 1;
  Class M = NSClassFromString(@"CGVirtualDisplayMode");
  s.modes = @[[[M alloc] initWithWidth:1440 height:900 refreshRate:60], [[M alloc] initWithWidth:2880 height:1800 refreshRate:60]];
  BOOL ok = [v applySettings:s];
  for (int i = 0; i < 6; i++) { [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.5]]; }
  NSLog(@"display %u applied %d", v.displayID, ok);
  for (NSScreen *x in NSScreen.screens) NSLog(@"%@ x%f", NSStringFromRect(x.frame), x.backingScaleFactor);
  [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:300]];
  NSLog(@"%@", v);
} }
