//! Movement. It follows springs, says where something comes from, and stops for people who switched it off.

use super::parts::rect;
use crate::model::Arrive;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_quartz_core::*;
use std::ptr::NonNull;

/// Everything that changes its place inside glides there.
pub fn group(change: impl FnMut()) {
    let change = std::cell::RefCell::new(change);
    let block = RcBlock::new(|context: NonNull<NSAnimationContext>| {
        // SAFETY: macOS gives a valid one for this call.
        let context = unsafe { context.as_ref() };
        context.setDuration(0.28);
        context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
            0.2, 0.9, 0.3, 1.0,
        )));
        change.borrow_mut()();
    });
    NSAnimationContext::runAnimationGroup(&block);
}

fn number(value: f64) -> Retained<AnyObject> {
    NSNumber::new_f64(value).into()
}

fn spring(key: &str, from: f64, to: f64, stiffness: f64, damping: f64) -> Retained<CASpringAnimation> {
    let spring = CASpringAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    // SAFETY: both are numbers, as these properties want them.
    unsafe {
        spring.setFromValue(Some(&number(from)));
        spring.setToValue(Some(&number(to)));
    }
    spring.setMass(1.0);
    spring.setStiffness(stiffness);
    spring.setDamping(damping);
    spring.setDuration(spring.settlingDuration());
    spring
}

fn fading(from: f64, to: f64, seconds: f64) -> Retained<CABasicAnimation> {
    let fade = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
    // SAFETY: both are numbers.
    unsafe {
        fade.setFromValue(Some(&number(from)));
        fade.setToValue(Some(&number(to)));
    }
    fade.setDuration(seconds);
    fade
}

/// Grows or shrinks to its real size, around its middle. AppKit keeps the corner of every layer as its origin,
/// so the way there has to move it too.
fn grow(view: &NSView, from: f64, stiffness: f64, damping: f64) -> Retained<CASpringAnimation> {
    let size = view.frame().size;
    let at = |scale: f64| {
        let (x, y) = (size.width * (1.0 - scale) / 2.0, size.height * (1.0 - scale) / 2.0);
        let place = CATransform3D::new_translation(x, y, 0.0).scale(scale, scale, 1.0);
        // SAFETY: only numbers go in.
        unsafe { NSValue::valueWithCATransform3D(place) }
    };
    let grow = CASpringAnimation::animationWithKeyPath(Some(ns_string!("transform")));
    // SAFETY: both are places, as these properties want them.
    unsafe {
        grow.setFromValue(Some(&at(from)));
        grow.setToValue(Some(&at(1.0)));
    }
    grow.setMass(1.0);
    grow.setStiffness(stiffness);
    grow.setDamping(damping);
    grow.setDuration(grow.settlingDuration());
    grow
}

/// The new page lies over the old one from the first moment, so the window is never empty.
/// Returns after how many seconds the old one can go.
pub fn turn(arrive: Arrive, old: &NSView, new: &NSView) -> f64 {
    let (Some(old), Some(layer)) = (old.layer(), new.layer()) else {
        return 0.0;
    };
    let add = |layer: &CALayer, animation: &CAAnimation, name: &str| {
        // The screen may show the page a moment before the movement begins. It has to look like its beginning then.
        // SAFETY: a name that never changes.
        animation.setFillMode(unsafe { kCAFillModeBoth });
        layer.addAnimation_forKey(animation, Some(&NSString::from_str(name)));
    };
    match arrive {
        Arrive::Here => return 0.0,
        Arrive::Pop => {
            add(&layer, &grow(new, 0.92, 420.0, 34.0), "way");
        }
        Arrive::Close => {
            add(&layer, &grow(new, 1.05, 420.0, 40.0), "way");
        }
        Arrive::Deeper | Arrive::Back => {
            let side = if arrive == Arrive::Deeper { 1.0 } else { -1.0 };
            add(
                &layer,
                &spring("transform.translation.x", 64.0 * side, 0.0, 380.0, 38.0),
                "way",
            );
            add(
                &old,
                &spring("transform.translation.x", 0.0, -36.0 * side, 380.0, 38.0),
                "way",
            );
        }
    }
    // Two texts over each other are hard to read, so the old one is quicker.
    let leave = fading(1.0, 0.0, 0.09);
    leave.setRemovedOnCompletion(false);
    add(&old, &leave, "fade");
    add(&layer, &fading(0.0, 1.0, 0.14), "fade");
    0.45
}

/// The mark at the end lands with weight. That of a failure shakes its head.
pub fn land(image: &NSView, bad: bool) {
    image.setWantsLayer(true);
    let image = image.retain_view();
    super::later(0.0, move || {
        let Some(layer) = image.layer() else { return };
        let animation: Retained<CAAnimation> = if bad {
            let shake = CAKeyframeAnimation::animationWithKeyPath(Some(ns_string!("transform.translation.x")));
            let ways = [0.0, -7.0, 6.0, -4.0, 2.0, 0.0].map(number);
            // SAFETY: a list of numbers, as this property wants it.
            unsafe { shake.setValues(Some(&NSArray::from_retained_slice(&ways))) };
            shake.setDuration(0.36);
            Retained::into_super(Retained::into_super(shake))
        } else {
            let land = grow(&image, 0.5, 320.0, 16.0);
            Retained::into_super(Retained::into_super(Retained::into_super(land)))
        };
        layer.addAnimation_forKey(&animation, Some(ns_string!("land")));
    });
}

/// Still looking
pub fn breathe(image: &NSView) {
    image.setWantsLayer(true);
    let image = image.retain_view();
    super::later(0.0, move || {
        let Some(layer) = image.layer() else { return };
        let breath = fading(1.0, 0.35, 1.4);
        breath.setAutoreverses(true);
        breath.setRepeatCount(f32::INFINITY);
        let slow = CAMediaTimingFunction::functionWithControlPoints(0.4, 0.0, 0.6, 1.0);
        breath.setTimingFunction(Some(&slow));
        layer.addAnimation_forKey(&breath, Some(ns_string!("breath")));
    });
}

/// The arrow rises while files are above the window.
pub fn lift(arrow: &NSView, up: bool) {
    arrow.setWantsLayer(true);
    let Some(layer) = arrow.layer() else { return };
    let (from, to) = if up { (0.0, -6.0) } else { (-6.0, 0.0) };
    let lift = spring("transform.translation.y", from, to, 400.0, 14.0);
    lift.setRemovedOnCompletion(false);
    // SAFETY: a name that never changes.
    lift.setFillMode(unsafe { kCAFillModeForwards });
    layer.addAnimation_forKey(&lift, Some(ns_string!("lift")));
}

trait Keep {
    fn retain_view(&self) -> Retained<NSView>;
}
impl Keep for NSView {
    fn retain_view(&self) -> Retained<NSView> {
        use objc2::Message as _;
        self.retain()
    }
}

define_class!(
    /// The page disappears softly below the buttons.
    // SAFETY: NSView asks nothing special of classes below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkferryFade"]
    struct Fade;

    impl Fade {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let color = NSColor::windowBackgroundColor();
            let clear = color.colorWithAlphaComponent(0.0);
            let bounds = self.bounds();
            let soft = 22.0_f64.min(bounds.size.height);
            color.setFill();
            NSBezierPath::fillRect(rect(0.0, 0.0, bounds.size.width, bounds.size.height - soft));
            let gradient = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &color, &clear);
            if let Some(gradient) = gradient {
                let place = rect(0.0, bounds.size.height - soft, bounds.size.width, soft);
                gradient.drawInRect_angle(place, 90.0);
            }
        }
    }
);

pub fn fade(main: MainThreadMarker) -> Retained<NSView> {
    let this = Fade::alloc(main).set_ivars(());
    // SAFETY: a normal new view.
    let this: Retained<Fade> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)] };
    Retained::into_super(this)
}
