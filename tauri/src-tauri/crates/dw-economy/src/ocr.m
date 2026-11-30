// On-device text recognition of a picture (Apple Vision, VNRecognizeTextRequest, accurate level, no language
// correction): the Qt app's src/macro/Ocr.mm, compiled by build.rs on macOS and iOS (ARC) and called from ocr.rs.
// Returns a malloc'd JSON array [{"t": text, "x", "y", "w", "h"}] (box in image units 0..1, origin top-left), or NULL
// on failure; the caller frees it with dw_ocr_free.
#import <Foundation/Foundation.h>
#import <Vision/Vision.h>
#include <stdlib.h>
#include <string.h>

char* dw_ocr_recognize(const unsigned char* bytes, size_t len) {
  if (!bytes || len == 0) return NULL;
  @autoreleasepool {
    NSData* data = [NSData dataWithBytes:bytes length:len];
    VNImageRequestHandler* handler = [[VNImageRequestHandler alloc] initWithData:data options:@{}];
    VNRecognizeTextRequest* req = [[VNRecognizeTextRequest alloc] init];
    req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    req.usesLanguageCorrection = NO;
    NSError* err = nil;
    if (![handler performRequests:@[req] error:&err]) return NULL;
    NSMutableArray* out = [NSMutableArray array];
    for (VNRecognizedTextObservation* o in req.results) {
      VNRecognizedText* t = [[o topCandidates:1] firstObject];
      if (!t) continue;
      const CGRect b = o.boundingBox;   // normalized, origin bottom-left
      [out addObject:@{@"t": t.string, @"x": @(b.origin.x), @"y": @(1.0 - b.origin.y - b.size.height),
                       @"w": @(b.size.width), @"h": @(b.size.height)}];
    }
    NSData* json = [NSJSONSerialization dataWithJSONObject:out options:0 error:&err];
    if (!json) return NULL;
    char* s = (char*)malloc(json.length + 1);
    if (!s) return NULL;
    memcpy(s, json.bytes, json.length);
    s[json.length] = 0;
    return s;
  }
}

void dw_ocr_free(char* s) { free(s); }
