#import <Foundation/Foundation.h>
#import <Vision/Vision.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

void snap_ocr_macos_free(char *ptr) {
    free(ptr);
}

typedef void (*SnapLine)(void *, const char *, double, double, double, double);

int snap_ocr_macos_recognize(const uint8_t *png_bytes, size_t png_len, char **out_text, char **out_error,
                             void *context, SnapLine on_line) {
    if (out_text) {
        *out_text = NULL;
    }
    if (out_error) {
        *out_error = NULL;
    }
    if (!png_bytes || png_len == 0) {
        return 0;
    }

    @autoreleasepool {
        NSData *data = [NSData dataWithBytesNoCopy:(void *)png_bytes length:png_len freeWhenDone:NO];
        if (!data) {
            if (out_error) {
                *out_error = strdup("이미지 데이터를 읽을 수 없습니다.");
            }
            return 1;
        }

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithData:data options:@{}];
        VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc] init];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.usesLanguageCorrection = YES;

        // Not @available: it calls ___isPlatformVersionAtLeast, which the release build's LTO drops
        // from the Rust standard library, so linking fails.
        NSOperatingSystemVersion ventura = {13, 0, 0};
        if ([NSProcessInfo.processInfo isOperatingSystemAtLeastVersion:ventura]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability"
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
            request.revision = VNRecognizeTextRequestRevision3;
            request.automaticallyDetectsLanguage = YES;
#pragma clang diagnostic pop
            request.recognitionLanguages = @[@"ko-KR", @"en-US"];
        } else {
            NSError *langError = nil;
            NSArray<NSString *> *supported = [request supportedRecognitionLanguagesAndReturnError:&langError];
            if (supported.count > 0) {
                NSMutableArray<NSString *> *preferred = [NSMutableArray array];
                for (NSString *lang in @[@"ko-KR", @"en-US"]) {
                    if ([supported containsObject:lang]) {
                        [preferred addObject:lang];
                    }
                }
                if (preferred.count > 0) {
                    request.recognitionLanguages = preferred;
                }
            }
        }

        NSError *error = nil;
        BOOL ok = [handler performRequests:@[request] error:&error];
        if (!ok) {
            if (out_error) {
                const char *msg = error.localizedDescription.UTF8String;
                *out_error = strdup(msg ? msg : "Apple Vision OCR 실패");
            }
            return 1;
        }

        NSMutableArray<NSString *> *lines = [NSMutableArray array];
        for (VNRecognizedTextObservation *obs in request.results) {
            VNRecognizedText *top = [obs topCandidates:1].firstObject;
            if (top.string.length > 0) {
                [lines addObject:top.string];
                CGRect bounds = obs.boundingBox;
                const char *utf8 = top.string.UTF8String;
                if (utf8) {
                    on_line(context, utf8, bounds.origin.x, 1.0 - CGRectGetMaxY(bounds),
                            bounds.size.width, bounds.size.height);
                }
            }
        }

        if (lines.count > 0 && out_text) {
            NSString *joined = [lines componentsJoinedByString:@"\n"];
            const char *utf8 = joined.UTF8String;
            if (utf8 && utf8[0] != '\0') {
                *out_text = strdup(utf8);
            }
        }
        return 0;
    }
}
