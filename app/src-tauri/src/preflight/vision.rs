use super::{text_flags, Report, Us};
use objc2::msg_send;
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRect, NSString};
use yunxin_render_text::Pixmap;

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

pub(super) fn inspect(image: &Pixmap, at: Us, report: &mut Report) -> bool {
    let Ok(bytes) = image.encode_png() else { return false };
    autoreleasepool(|_| {
        let (Some(handler), Some(face), Some(ocr)) =
            (AnyClass::get(c"VNImageRequestHandler"), AnyClass::get(c"VNDetectFaceRectanglesRequest"), AnyClass::get(c"VNRecognizeTextRequest"))
        else {
            return false;
        };
        let data = NSData::with_bytes(&bytes);
        let options = NSDictionary::<NSString, AnyObject>::new();
        let languages = NSArray::from_retained_slice(&[NSString::from_str("zh-Hans"), NSString::from_str("en-US")]);
        unsafe {
            let alloc: Allocated<AnyObject> = msg_send![handler, alloc];
            let handler: Option<Retained<AnyObject>> = msg_send![alloc, initWithData:&*data, options:&*options];
            let Some(handler) = handler else { return false };
            let faces: Retained<AnyObject> = msg_send![face, new];
            let text: Retained<AnyObject> = msg_send![ocr, new];
            let _: () = msg_send![&*text, setRecognitionLanguages:&*languages];
            let jobs = NSArray::from_slice(&[&*faces, &*text]);
            let result: Result<(), Retained<NSError>> = msg_send![&*handler, performRequests:&*jobs, error:_];
            if result.is_err() {
                return false;
            }
            let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&*faces, results];
            let lines: Option<Retained<NSArray<AnyObject>>> = msg_send![&*text, results];
            let (Some(found), Some(lines)) = (found, lines) else { return false };
            let normalized = |r: NSRect| [r.origin.x, 1.0 - r.origin.y - r.size.height, r.size.width, r.size.height].map(|n| n.clamp(0.0, 1.0));
            if !found.is_empty() {
                report.flag("face", at);
                for face in found.iter() {
                    let rect: NSRect = msg_send![&*face, boundingBox];
                    report.issues.last_mut().unwrap().boxes.push(normalized(rect));
                }
            }
            for line in lines.iter() {
                let candidates: Retained<NSArray<AnyObject>> = msg_send![&*line, topCandidates:1usize];
                if let Some(candidate) = candidates.firstObject() {
                    let value: Retained<NSString> = msg_send![&*candidate, string];
                    let start = report.issues.len();
                    let text = value.to_string();
                    report.frame_text.push_str(&super::caption_key(&text));
                    text_flags(&text, at, report);
                    let rect: NSRect = msg_send![&*line, boundingBox];
                    let [x, y, w, h] = normalized(rect);
                    if x < 0.05 || y < 0.05 || x + w > 0.95 || y + h > 0.95 {
                        report.flag("unsafe", at);
                    }
                    for issue in report.issues[start..].iter_mut().filter(|i| i.at == at) {
                        issue.boxes.push([x, y, w, h]);
                    }
                }
            }
            true
        }
    })
}
