// Throwaway spike: a VST3 editor that runs in its own process and shows inside a Rune NativeView.
//
// Picture: the plugin process puts the editor in an ordinary borderless window, all but transparent
// and exactly over the slot. The host shows that window's Core Animation context in a layer of its
// own. The window server composites it, so no pixels are copied and neither process waits.
// Input: AppKit delivers everything to the host's view. It is sent over a socket, replayed as an
// NSEvent in the plugin process, and handed back when the plugin does not use it.
#include "shim.mm"
#import <QuartzCore/QuartzCore.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <objc/runtime.h>
#include <algorithm>
#include <atomic>
#include <initializer_list>
#include <deque>
#include <mach/mach_time.h>
#include <map>
#include <mutex>
#include <poll.h>
#include <spawn.h>
#include <sys/mman.h>
#include <sys/socket.h>
extern char** environ;

// PRIVATE API, and the only private API the technique needs. Both calls are in the plugin process.
// The host side uses the public +[CALayer layerWithRemoteClientId:].
@interface NSObject (PrivateCoreAnimation)
- (id)context;          // -[CALayer context]
- (uint32_t)contextId;  // -[CAContext contextId]
@end

enum Kind : int32_t
{
	// host to plugin
	kAttach = 1, kDetach, kMouse, kWheel, kKey, kFocus, kPlace, kHostResize, kPing, kQuery, kFakeAsk, kHang, kQuit, kMayActivate, kCloseWindows, kClickMenu,
	// plugin to host
	kHello = 50, kSize, kKeyReply, kWheelReply, kMouseDone, kCursor, kPong, kWantFocus, kState, kLogLine, kRemoved, kAttached, kContext, kWantActive, kGiveActive,
};
struct Msg // one datagram each, never larger than the 2048 bytes macOS allows by default
{
	Kind kind;
	uint32_t seq;
	double t, x, y, a, b;
	int32_t i[8];
	uint16_t ch[8], plain[8];
	char text[1400];
};
static int gSock = -1;
static uint32_t gSeq;
static size_t used (const Msg& m) { return offsetof (Msg, text) + strlen (m.text) + 1; }
// Never blocks. A hung peer fills the socket and further messages are dropped.
static bool put (Msg& m)
{
	bool ok = send (gSock, &m, used (m), MSG_DONTWAIT) > 0;
	return ok;
}
static bool get (Msg& m)
{
	memset (&m, 0, sizeof m);
	return recv (gSock, &m, sizeof m, MSG_DONTWAIT) > 0;
}
static void tell (Kind k, int32_t a = 0, int32_t b = 0, int32_t c = 0)
{
	Msg m {};
	m.kind = k, m.i[0] = a, m.i[1] = b, m.i[2] = c, m.t = CACurrentMediaTime ();
	put (m);
}

// One word per key press in memory both processes map. Whoever moves it out of `offered` owns the
// key, so a key can't act in the plugin and in the host, whatever the timing.
enum : uint32_t { offered = 1, plugin_has_it = 2, host_has_it = 3 };
static std::atomic<uint32_t>* gKeys;
static bool claim (uint32_t seq, uint32_t who)
{
	uint32_t want = seq << 2 | offered;
	return gKeys[seq % 1024].compare_exchange_strong (want, seq << 2 | who);
}
static void mapKeys (int fd)
{
	gKeys = (std::atomic<uint32_t>*)mmap (nullptr, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
}
static void onReadable (void (^handle) ())
{
	static dispatch_source_t s;
	s = dispatch_source_create (DISPATCH_SOURCE_TYPE_READ, gSock, 0, dispatch_get_main_queue ());
	dispatch_source_set_event_handler (s, handle);
	dispatch_resume (s);
}

//=== Plugin process ========================================================
static __weak NSMenu* gOpenMenu;
static bool gHostActive, gHostFocus, gSlotShown, gDeclined, gWheelDeclined, gMenuOpen;
static int32_t gMenus, gBecameActive, gKeysLost, gMerged;
static NSInteger gHostWindow; // the host's window number
static double gSlotX, gSlotY; // slot's top left on screen, y down from the main display's top
static uint32_t gContext;

// The plugin's window. It behaves as if it had the focus the host's slot has.
@interface GuestWindow : NSWindow
@end
@implementation GuestWindow
- (BOOL)canBecomeKeyWindow { return YES; }
- (BOOL)canBecomeMainWindow { return YES; }
- (BOOL)isKeyWindow { return gHostFocus; }
- (BOOL)isMainWindow { return gHostActive; }
- (NSWindowOcclusionState)systemOcclusionState { return super.occlusionState; }
- (NSWindowOcclusionState)occlusionState { return gSlotShown ? NSWindowOcclusionStateVisible : 0; }
- (NSRect)constrainFrameRect:(NSRect)r toScreen:(NSScreen*)s { return r; }
- (void)makeKeyWindow { tell (kWantFocus); }
- (void)makeKeyAndOrderFront:(id)s { tell (kWantFocus); }
// The end of the responder chain: nothing in the editor wanted it.
- (void)keyDown:(NSEvent*)e { gDeclined = true; }
- (void)scrollWheel:(NSEvent*)e { gWheelDeclined = true; }
@end
static GuestWindow* gWin;

static int32_t gClock; // display link ticks: stops when macOS thinks this window can't be seen
@interface GuestContent : NSView
@end
@implementation GuestContent
- (void)clock:(CADisplayLink*)l { gClock++; }
- (void)setFrameSize:(NSSize)s
{
	[super setFrameSize:s];
	for (NSView* v in self.subviews)
		v.frame = self.bounds; // the SpikeFill that sp_attach adds
}
@end

// AppKit has no public way to build a scroll event for a given window, so answer as one.
@interface ReplayedWheel : NSEvent
{
@public
	Msg m;
	NSPoint at;
}
@end
@implementation ReplayedWheel
- (NSEventType)type { return NSEventTypeScrollWheel; }
- (NSWindow*)window { return gWin; }
- (NSInteger)windowNumber { return gWin.windowNumber; }
- (NSPoint)locationInWindow { return at; }
- (NSTimeInterval)timestamp { return m.t; }
- (NSEventModifierFlags)modifierFlags { return m.i[0]; }
- (NSEventPhase)phase { return m.i[1]; }
- (NSEventPhase)momentumPhase { return m.i[2]; }
- (BOOL)hasPreciseScrollingDeltas { return m.i[3]; }
- (BOOL)isDirectionInvertedFromDevice { return m.i[4]; }
- (CGFloat)scrollingDeltaX { return m.a; }
- (CGFloat)scrollingDeltaY { return m.b; }
- (CGFloat)deltaX { return m.i[3] ? m.a / 10 : m.a; }
- (CGFloat)deltaY { return m.i[3] ? m.b / 10 : m.b; }
- (CGFloat)deltaZ { return 0; }
@end

static NSPoint fromTop (double x, double y) { return NSMakePoint (x, gWin.contentView.frame.size.height - y); }

// Tracking areas only fire for real mouse movement over a window, so walk them ourselves.
static NSMutableSet<NSTrackingArea*>* gInside;
static void hover (NSEvent* e, bool left)
{
	NSMutableSet<NSTrackingArea*>* now = [NSMutableSet set];
	NSView* v = left ? nil : [gWin.contentView hitTest:e.locationInWindow];
	for (; v; v = v.superview)
		for (NSTrackingArea* a in v.trackingAreas)
		{
			NSRect r = a.options & NSTrackingInVisibleRect ? v.visibleRect : a.rect;
			if (NSMouseInRect ([v convertPoint:e.locationInWindow fromView:nil], r, v.flipped))
				[now addObject:a];
		}
	auto cross = [&] (NSEventType t) {
		return [NSEvent enterExitEventWithType:t location:e.locationInWindow modifierFlags:e.modifierFlags timestamp:e.timestamp
		                          windowNumber:gWin.windowNumber context:nil eventNumber:0 trackingNumber:0 userData:nullptr];
	};
	for (NSTrackingArea* a in gInside)
		if (![now containsObject:a] && a.options & NSTrackingMouseEnteredAndExited)
			[a.owner mouseExited:cross (NSEventTypeMouseExited)];
	NSHashTable* told = [NSHashTable weakObjectsHashTable];
	for (NSTrackingArea* a in now)
	{
		if (![gInside containsObject:a] && a.options & NSTrackingMouseEnteredAndExited)
			[a.owner mouseEntered:cross (NSEventTypeMouseEntered)];
		if (a.options & NSTrackingMouseMoved && ![told containsObject:a.owner])
		{
			[told addObject:a.owner];
			[a.owner mouseMoved:e];
		}
	}
	gInside = now;
}

static std::map<double, double> gSentAt; // mouse event timestamp to when the host forwarded it
static std::map<double, uint32_t> gKeyAt; // event timestamp to sequence number
static double gWorstStamp;
// AppKit rounds the timestamp of an event that goes through its queue, so take the nearest.
static uint32_t takeSeq (NSEvent* e)
{
	for (auto it = gKeyAt.begin (); it != gKeyAt.end (); ++it)
		if (fabs (it->first - e.timestamp) < 1e-6)
		{
			gWorstStamp = MAX (gWorstStamp, fabs (it->first - e.timestamp));
			uint32_t seq = it->second;
			gKeyAt.erase (gKeyAt.begin (), ++it);
			return seq;
		}
	return 0;
}
static __strong NSEvent* gDirect;
// Messages read off the socket and not yet handled. A thread fills it, so a busy plugin can see what
// is waiting. AppKit merges mouse moves that pile up while an app is busy, so this does too.
static std::deque<Msg> gInbox;
static std::mutex gInboxLock;
static bool takeMessage (Msg& m)
{
	std::lock_guard<std::mutex> hold (gInboxLock);
	auto moves = [] (const Msg& a) { return a.kind == kMouse && (a.i[0] == NSEventTypeLeftMouseDragged || a.i[0] == NSEventTypeRightMouseDragged || a.i[0] == NSEventTypeMouseMoved); };
	if (gInbox.empty ())
		return false;
	m = gInbox.front ();
	gInbox.pop_front ();
	while (moves (m) && !gInbox.empty () && moves (gInbox.front ()) && gInbox.front ().i[0] == m.i[0])
	{
		int32_t dx = m.i[4], dy = m.i[5]; // the merged move covers both distances
		m = gInbox.front (), gInbox.pop_front (), gMerged++;
		m.i[4] += dx, m.i[5] += dy;
	}
	return true;
}
static bool messagesWaiting ()
{
	std::lock_guard<std::mutex> hold (gInboxLock);
	return !gInbox.empty ();
}
// AppKit releases queued mouse events once per display refresh. The host's queue already did that,
// so going through a second queue here costs another frame. Use it only when a loop of the plugin's
// own (a menu, a drag loop, a modal dialog) is waiting on it.
static void deliver (NSEvent* e)
{
	NSRunLoopMode mode = NSRunLoop.currentRunLoop.currentMode;
	static bool queue = getenv ("SPIKE_QUEUE");
	if (queue || gDirect || ![mode isEqualToString:NSDefaultRunLoopMode])
		return [NSApp postEvent:e atStart:NO];
	gDirect = e;
	[NSApp sendEvent:e];
	gDirect = nil;
	static bool flush = !getenv ("SPIKE_NO_FLUSH");
	if (flush && e.type != NSEventTypeKeyDown && e.type != NSEventTypeKeyUp && !messagesWaiting ())
	{
		// Send the drawing now, not at the next display cycle, to try to make the same frame as the host.
		[gWin displayIfNeeded];
		[CATransaction flush];
	}
}
static bool useKey (NSEvent* e)
{
	if (e.type == NSEventTypeKeyDown && e.modifierFlags & NSEventModifierFlagCommand &&
	    ([gWin performKeyEquivalent:e] || [NSApp.mainMenu performKeyEquivalent:e]))
		return true;
	gDeclined = false;
	[gWin sendEvent:e];
	return !gDeclined;
}

static bool gPolicyIsOurs, gOwnActive;
static int32_t gRefused;
static void setPolicy (NSApplicationActivationPolicy p)
{
	gPolicyIsOurs = true;
	[NSApp setActivationPolicy:p];
	gPolicyIsOurs = false;
}
@interface GuestApp : NSApplication
@end
@implementation GuestApp
// Toolkits close menus and stop animating when their app is in the background.
- (BOOL)isActive { return gHostActive || super.isActive; }
- (NSEvent*)currentEvent { return gDirect ?: super.currentEvent; }
// Some toolkits (Qt in Massive X) make their app a regular one and bring it to the front on load.
- (BOOL)setActivationPolicy:(NSApplicationActivationPolicy)p
{
	if (!gPolicyIsOurs)
		return gRefused++, YES;
	return [super setActivationPolicy:p];
}
- (void)activateIgnoringOtherApps:(BOOL)f
{
	if (gOwnActive)
		[super activateIgnoringOtherApps:f];
}
- (void)activate
{
	if (gOwnActive)
		[super activate];
}
// Menus and modal loops take events straight from the queue. A key they take is the plugin's.
- (NSEvent*)nextEventMatchingMask:(NSEventMask)mask untilDate:(NSDate*)until inMode:(NSRunLoopMode)mode dequeue:(BOOL)take
{
	NSEvent* e = [super nextEventMatchingMask:mask untilDate:until inMode:mode dequeue:take];
	if (take && e.type == NSEventTypeKeyDown && mode == NSEventTrackingRunLoopMode && !gKeyAt.empty ())
	{
		uint32_t seq = takeSeq (e);
		if (!seq || !claim (seq, plugin_has_it))
			return nil;
		Msg r {};
		r.kind = kKeyReply, r.seq = seq, r.i[0] = 1;
		put (r);
	}
	return e;
}
- (void)sendEvent:(NSEvent*)e
{
	if (e.windowNumber != gWin.windowNumber)
		return [super sendEvent:e];
	switch (e.type)
	{
		case NSEventTypeKeyDown:
		{
			uint32_t seq = takeSeq (e);
			if (!seq || !claim (seq, plugin_has_it))
			{
				gKeysLost++; // the host took it back while we were busy
				return;
			}
			Msg r {};
			r.kind = kKeyReply, r.seq = seq, r.i[0] = useKey (e);
			put (r);
			return;
		}
		case NSEventTypeKeyUp:
		case NSEventTypeFlagsChanged: [gWin sendEvent:e]; return;
		case NSEventTypeMouseMoved: hover (e, false); return;
		case NSEventTypeMouseExited: hover (e, true); return;
		default:
		{
			double posted = e.timestamp;
			[gWin sendEvent:e];
			Msg r {};
			r.kind = kMouseDone, r.t = posted, r.a = CACurrentMediaTime ();
			auto it = gSentAt.lower_bound (posted - 1e-6);
			if (it != gSentAt.end ())
				r.b = it->second, gSentAt.erase (gSentAt.begin (), ++it);
			put (r);
		}
	}
}
@end

static void sendContext ()
{
	uint32_t now = [(id)[(id)gWin.contentView.layer context] contextId];
	if (now == gContext)
		return;
	gContext = now;
	tell (kContext, (int32_t)now);
}
// The window server only redraws the screen for a window it believes can be seen. At alpha 0, or
// behind the host, the plugin's changes can stay invisible until something else redraws that area. So
// the window sits just above the host's, at the lowest alpha that is not zero in 8 bits. Clicks pass
// through it.
static void stayAboveHost ()
{
	static bool off = getenv ("SPIKE_LEVEL");
	if (!off && gHostWindow && gSlotShown)
		[gWin orderWindow:NSWindowAbove relativeTo:gHostWindow];
}
static void placeWindow ()
{
	double top = NSMaxY (NSScreen.screens[0].frame);
	[gWin setFrameTopLeftPoint:NSMakePoint (gSlotX, top - gSlotY)];
}
// The editor has a new size, possibly from inside the plugin's own call.
static void guestResized (int32_t w, int32_t h)
{
	[gWin setContentSize:NSMakeSize (w, h)];
	placeWindow ();
	int32_t n[5];
	sp_resize_counts (n);
	tell (kSize, w, h, gAttaching);
}
static void guestLog (const char* s)
{
	Msg m {};
	m.kind = kLogLine;
	snprintf (m.text, sizeof m.text, "%s", s);
	put (m);
}
static NSArray<NSWindow*>* otherWindows ()
{
	return [NSApp.windows filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL (NSWindow* w, id) {
		return w != gWin && w.visible && w.frame.size.width > 1;
	}]];
}

static int32_t cursorKind (NSCursor* c)
{
	NSArray<NSCursor*>* known = @[ NSCursor.arrowCursor, NSCursor.IBeamCursor, NSCursor.pointingHandCursor, NSCursor.openHandCursor,
	                    NSCursor.closedHandCursor, NSCursor.resizeLeftRightCursor, NSCursor.resizeUpDownCursor, NSCursor.crosshairCursor ];
	NSUInteger i = [known indexOfObject:c];
	return i == NSNotFound ? -1 : (int32_t)i;
}
// JUCE asks the window server which window is under the pointer and ignores a click if it isn't its
// own. The answer is always the host's window, so inside this process that means the editor's.
static void answerForHostWindow ()
{
	SEL s = @selector (windowNumberAtPoint:belowWindowWithWindowNumber:);
	Method m = class_getClassMethod (NSWindow.class, s);
	auto real = (NSInteger (*) (id, SEL, NSPoint, NSInteger))method_getImplementation (m);
	method_setImplementation (m, imp_implementationWithBlock (^NSInteger (id c, NSPoint p, NSInteger below) {
	  NSInteger n = real (c, s, p, below);
	  return n == gHostWindow && NSPointInRect (p, gWin.frame) ? gWin.windowNumber : n;
	}));
}
// A background process can't set the pointer, so pass the plugin's choice on.
static void forwardCursors ()
{
	auto swap = [] (Class c, SEL s, id block) { method_setImplementation (class_getInstanceMethod (c, s), imp_implementationWithBlock (block)); };
	swap (NSCursor.class, @selector (set), ^(NSCursor* c) { tell (kCursor, cursorKind (c)); });
	Class meta = object_getClass (NSCursor.class);
	swap (meta, @selector (hide), ^(id) { tell (kCursor, 100); });
	swap (meta, @selector (unhide), ^(id) { tell (kCursor, 101); });
}

// Normally this process may not become active, so loading a plugin or opening its menu never takes
// the keyboard from the host. A window with a title bar needs a keyboard, so allow it while one is open.
static void manageActive ()
{
	NSWindow* titled = nil;
	for (NSWindow* w in otherWindows ())
		if (w.styleMask & NSWindowStyleMaskTitled && w.canBecomeKeyWindow)
			titled = w;
	if (!!titled == gOwnActive)
		return;
	gOwnActive = titled != nil;
	if (titled)
		return tell (kWantActive);
	[NSApp yieldActivationToApplication:[NSRunningApplication runningApplicationWithProcessIdentifier:getppid ()]];
	tell (kGiveActive);
	setPolicy (NSApplicationActivationPolicyProhibited);
}

static void guestHandle (const Msg& m)
{
	switch (m.kind)
	{
		case kAttach:
			if (!sp_attach ((__bridge void*)gWin.contentView))
				guestLog ("attach failed");
			[CATransaction flush];
			sendContext ();
			tell (kAttached);
			break;
		case kDetach: tell (kRemoved, sp_detach ()); break;
		case kPlace:
			gSlotX = m.x, gSlotY = m.y, gSlotShown = m.i[0], gHostWindow = m.i[1];
			placeWindow ();
			stayAboveHost ();
			break;
		case kFocus:
		{
			gHostActive = m.i[1];
			bool f = m.i[0];
			if (f != gHostFocus)
			{
				gHostFocus = f;
				f ? [gWin becomeKeyWindow] : [gWin resignKeyWindow];
				if (!f && m.i[2]) // the user went to a host control, so text fields must commit
					[gWin makeFirstResponder:nil];
			}
			break;
		}
		case kMouse:
		{
			// Posted, not sent, so a loop the plugin runs to track a drag or a menu receives it too.
			NSEventType t = (NSEventType)m.i[0];
			NSPoint p = fromTop (m.x, m.y);
			if (gMenuOpen && t != NSEventTypeMouseExited)
			{
				// The button went down in the host, so its drag and release still arrive there. A menu
				// only listens to events addressed to its own window.
				NSPoint at = [gWin convertPointToScreen:p];
				for (NSWindow* w in NSApp.windows)
					if (w != gWin && w.visible && NSPointInRect (at, w.frame))
					{
						[NSApp postEvent:[NSEvent mouseEventWithType:t location:[w convertPointFromScreen:at] modifierFlags:m.i[1] timestamp:m.t windowNumber:w.windowNumber
						                                     context:nil eventNumber:m.i[3] clickCount:m.i[2] pressure:m.a] atStart:NO];
						return;
					}
			}
			NSEvent* e = t == NSEventTypeMouseExited
			    ? [NSEvent enterExitEventWithType:t location:p modifierFlags:m.i[1] timestamp:m.t windowNumber:gWin.windowNumber context:nil eventNumber:0 trackingNumber:0 userData:nullptr]
			    : [NSEvent mouseEventWithType:t location:p modifierFlags:m.i[1] timestamp:m.t windowNumber:gWin.windowNumber context:nil
			                      eventNumber:m.i[3] clickCount:m.i[2] pressure:m.a];
			// Knobs that hide the pointer read how far the mouse moved, not where it is.
			if (m.i[4] || m.i[5])
			{
				CGEventRef c = CGEventCreateCopy (e.CGEvent);
				CGEventSetIntegerValueField (c, kCGMouseEventDeltaX, m.i[4]);
				CGEventSetIntegerValueField (c, kCGMouseEventDeltaY, m.i[5]);
				e = [NSEvent eventWithCGEvent:c];
				CFRelease (c);
			}
			gSentAt[m.t] = m.b;
			deliver (e);
			break;
		}
		case kKey:
		{
			NSString* c = [NSString stringWithCharacters:m.ch length:m.i[3]];
			NSString* p = [NSString stringWithCharacters:m.plain length:m.i[4]];
			NSEvent* e = [NSEvent keyEventWithType:(NSEventType)m.i[0] location:NSZeroPoint modifierFlags:m.i[1] timestamp:m.t windowNumber:gWin.windowNumber
			                               context:nil characters:c charactersIgnoringModifiers:p isARepeat:m.i[5] keyCode:m.i[2]];
			if (m.seq)
				gKeyAt[e.timestamp] = m.seq;
			deliver (e);
			break;
		}
		case kWheel:
		{
			ReplayedWheel* e = [ReplayedWheel new];
			e->m = m, e->at = fromTop (m.x, m.y);
			gWheelDeclined = false;
			NSView* hit = [gWin.contentView hitTest:e->at];
			hit ? [hit scrollWheel:e] : (void)(gWheelDeclined = true);
			Msg r {};
			r.kind = kWheelReply, r.seq = m.seq, r.i[0] = !gWheelDeclined;
			put (r);
			break;
		}
		case kHostResize:
		{
			int32_t w, h;
			sp_host_resize (m.i[0], m.i[1], &w, &h);
			break;
		}
		case kPing:
		{
			Msg r = m;
			r.kind = kPong;
			put (r);
			sendContext ();
			manageActive ();
			stayAboveHost (); // clicking the host raises it
			break;
		}
		case kMayActivate:
			setPolicy (NSApplicationActivationPolicyAccessory);
			[NSApp activateIgnoringOtherApps:YES];
			for (NSWindow* w in otherWindows ())
				if (w.styleMask & NSWindowStyleMaskTitled)
					[w makeKeyAndOrderFront:nil];
			break;
		case kFakeAsk: sp_fake_ask (m.i[0], m.i[1]); break;
		case kClickMenu: // test only: a click on the open menu, which macOS delivers to this process itself
			for (NSWindow* w in otherWindows ())
			{
				NSPoint at = [w convertPointFromScreen:[gWin convertPointToScreen:fromTop (m.i[0], m.i[1])]];
				int k = 0;
				for (NSEventType t : {NSEventTypeMouseMoved, NSEventTypeMouseMoved, NSEventTypeLeftMouseDown, NSEventTypeLeftMouseUp})
				{
					NSEvent* e = [NSEvent mouseEventWithType:t location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime + 0.1 * k windowNumber:w.windowNumber
					                                 context:nil eventNumber:0 clickCount:t != NSEventTypeMouseMoved pressure:t == NSEventTypeLeftMouseDown];
					dispatch_after (dispatch_time (DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC * ++k), dispatch_get_global_queue (0, 0), ^{
					  CFRunLoopPerformBlock (CFRunLoopGetMain (), kCFRunLoopCommonModes, ^{ [NSApp postEvent:e atStart:NO]; });
					  CFRunLoopWakeUp (CFRunLoopGetMain ());
					});
				}
			}
			break;
		case kCloseWindows: // test only: what a click on OK, Cancel or the close button does
			if (gMenuOpen)
				return [gOpenMenu cancelTracking];
			if (NSApp.modalWindow)
				[NSApp stopModalWithCode:NSModalResponseCancel];
			for (NSWindow* w in otherWindows ())
				[w orderOut:nil];
			break;
		case kHang: usleep (m.i[0] * 1000); break;
		case kQuit:
			sp_detach ();
			sp_unload ();
			_exit (0);
		case kQuery:
		{
			Msg r {};
			r.kind = kState, r.seq = m.seq;
			int32_t w = 0, h = 0, n[5], hosts, views;
			bool can = false;
			char focus[128], text[256];
			sp_view_size (&w, &h, &can);
			sp_resize_counts (n);
			sp_live (&hosts, &views);
			int inside = sp_focus (focus, 128);
			sp_focus_text (text, 256);
			NSWindow* o = otherWindows ().firstObject;
			NSRect f = o.frame;
			snprintf (r.text, sizeof r.text,
			          "attached=%d\tw=%d\th=%d\tcan=%d\tfocus=%s\tinside=%d\ttext=%s\tpad=%d\tup=%d\tdrags=%d\twheel=%d\thover=%d/%d/%d\tright=%d\tmenu=%d\tmenus=%d\tpick=%s\t"
			          "dialog=%s\twindows=%d\twin=%ld\twinclass=%s\twinx=%.0f\twiny=%.0f\twinw=%.0f\twinh=%.0f\tresizes=%d\tinattach=%d\tinattachnew=%d\tactive=%d\tclock=%d\tseen=%d\tmerged=%d\trefused=%d\tlost=%d\tstamp=%.2g\tmb=%.0f\t"
			          "key=%d\tscale=%.0f\tplugx=%.0f\tplugy=%.0f\tplugw=%.0f\tplugh=%.0f\tlayer=%s\tname=%s",
			          sp_attached (), w, h, can, focus, inside, text, gPadKeys, gKeysPassedUp, gDragEvents, gWheelUsed, gHoverIn, gHoverMoves, gHoverOut, gRightClicks, gMenuOpen, gMenus,
			          gMenuPick, gDialog, (int)otherWindows ().count, (long)o.windowNumber, o ? object_getClassName (o) : "-", f.origin.x,
			          NSMaxY (NSScreen.screens[0].frame) - NSMaxY (f), f.size.width, f.size.height, n[0], n[1], n[4], gBecameActive, gClock, (int)(gWin.systemOcclusionState >> 1 & 1), gMerged, gRefused, gKeysLost, gWorstStamp, sp_footprint_mb (), otherWindows ().firstObject.isKeyWindow, gWin.backingScaleFactor,
			          gParent.frame.origin.x, gParent.frame.origin.y, gParent.subviews.firstObject.frame.size.width, gParent.subviews.firstObject.frame.size.height,
			          gParent.subviews.count ? object_getClassName (gParent.subviews[0].layer) : "-", gParent.subviews.count ? object_getClassName (gParent.subviews[0]) : "-");
			put (r);
			break;
		}
		default: break;
	}
}

extern "C" int32_t rm_guest (const char* path)
{
	@autoreleasepool
	{
		gSock = 3;
		mapKeys (4);
		// Never outlive the host.
		pid_t parent = getppid ();
		static dispatch_source_t gone;
		gone = dispatch_source_create (DISPATCH_SOURCE_TYPE_PROC, parent, DISPATCH_PROC_EXIT, dispatch_get_global_queue (0, 0));
		dispatch_source_set_event_handler (gone, ^{ _exit (0); });
		dispatch_resume (gone);

		[GuestApp sharedApplication];
		setPolicy (getenv ("SPIKE_ACCESSORY") ? NSApplicationActivationPolicyAccessory : NSApplicationActivationPolicyProhibited);
		static id busy;
		busy = [NSProcessInfo.processInfo beginActivityWithOptions:NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical reason:@"plugin editor"];
		// Copy and paste in native text fields goes through the menu, which is never shown.
		NSMenu* bar = [NSMenu new];
		NSMenu* edit = [[NSMenu alloc] initWithTitle:@"Edit"];
		[edit addItemWithTitle:@"Cut" action:@selector (cut:) keyEquivalent:@"x"];
		[edit addItemWithTitle:@"Copy" action:@selector (copy:) keyEquivalent:@"c"];
		[edit addItemWithTitle:@"Paste" action:@selector (paste:) keyEquivalent:@"v"];
		[edit addItemWithTitle:@"Select All" action:@selector (selectAll:) keyEquivalent:@"a"];
		[bar addItemWithTitle:@"" action:nil keyEquivalent:@""].submenu = [NSMenu new];
		[bar addItemWithTitle:@"Edit" action:nil keyEquivalent:@""].submenu = edit;
		NSApp.mainMenu = bar;

		gWin = [[GuestWindow alloc] initWithContentRect:NSMakeRect (0, 0, 400, 300) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
		gWin.releasedWhenClosed = NO;
		gWin.contentView = [GuestContent new];
		gWin.contentView.wantsLayer = YES;
		gSlotView = gWin.contentView;
		gWin.opaque = NO;
		gWin.backgroundColor = NSColor.clearColor;
		gWin.alphaValue = 1.0 / 255;     // the host draws it; see stayAboveHost for why this isn't 0
		gWin.ignoresMouseEvents = YES;   // real clicks go to the host
		gWin.hasShadow = NO;
		gWin.collectionBehavior = NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle | NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
		if (const char* v = getenv ("SPIKE_LEVEL"))
			gWin.level = atoi (v);
		if (const char* v = getenv ("SPIKE_ALPHA"))
			gWin.alphaValue = atof (v);
		[gWin orderFrontRegardless];
		[CATransaction flush];
		static CADisplayLink* clock;
		clock = [gWin.contentView displayLinkWithTarget:gWin.contentView selector:@selector (clock:)];
		[clock addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];

		NSNotificationCenter* c = NSNotificationCenter.defaultCenter;
		[c addObserverForName:NSMenuDidBeginTrackingNotification object:nil queue:nil usingBlock:^(NSNotification* n) { gMenuOpen = true, gMenus++, gOpenMenu = n.object; }];
		[c addObserverForName:NSMenuDidEndTrackingNotification object:nil queue:nil usingBlock:^(NSNotification*) { gMenuOpen = false; }];
		[c addObserverForName:NSApplicationDidBecomeActiveNotification object:nil queue:nil usingBlock:^(NSNotification*) { gBecameActive++; guestLog ("became the active app"); }];
		[c addObserverForName:NSApplicationDidResignActiveNotification object:nil queue:nil usingBlock:^(NSNotification*) { guestLog ("no longer the active app"); }];
		forwardCursors ();
		if (!getenv ("SPIKE_NO_WINDOW_ANSWER"))
			answerForHostWindow ();
		sp_init (guestLog, guestResized);
		// Run loop blocks, not the main queue: a plugin may open a dialog or a menu from inside any of
		// these calls, and the loop it runs must still receive messages. A main queue block can't nest.
		std::string p = path;
		CFRunLoopPerformBlock (CFRunLoopGetMain (), kCFRunLoopCommonModes, ^{
		  bool ok = sp_load (p.c_str ());
		  sendContext ();
		  tell (kHello, ok);
		});
		[NSThread detachNewThreadWithBlock:^{
			for (;;)
			{
				Msg m {};
				if (recv (gSock, &m, sizeof m, 0) <= 0)
					_exit (0);
				{
					std::lock_guard<std::mutex> hold (gInboxLock);
					gInbox.push_back (m);
				}
				// One block takes one message, so a loop nested inside a message still gets the next.
				CFRunLoopPerformBlock (CFRunLoopGetMain (), kCFRunLoopCommonModes, ^{
				  Msg next;
				  if (takeMessage (next))
					  guestHandle (next);
				});
				CFRunLoopWakeUp (CFRunLoopGetMain ());
			}
		}];
		[NSApp run];
	}
	return 0;
}

//=== Host process ==========================================================
extern "C" {
typedef void (*RmEvent) (int32_t what, int32_t a, int32_t b); // 1 ready, 2 size, 3 stopped, 4 stuck or back
struct RmGeometry
{
	double clip[4], container[4], slot[4], editor[4], visible[4];
	int32_t in_window, hidden, has_picture;
};
}
static RmEvent gEvent;
static pid_t gPid;
static bool gStuck, gHello, gWaiting;
static double gOldestPing, gReclaimAfter = 0.15;
static double gLastTick, gLongestTick;
static int32_t gKeysBack, gKeysReclaimed, gCursorSets, gLastCursor;
static std::vector<double> gKeyTrip, gMouseTrip, gQueueWait;
static NSMutableDictionary<NSNumber*, NSEvent*>* gPending; // keys and wheel events awaiting an answer

@interface RemoteSlot : NSView
{
@public
	CALayer* picture;
	NSSize size; // the editor's own size
	NSRect sent;
	bool sentShown, sentFocus, sentActive;
}
@end
static RemoteSlot* gSlot;

@implementation RemoteSlot
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return gPid != 0; }
- (NSRect)editorRect
{
	NSSize b = self.bounds.size;
	return NSMakeRect (floor (MAX (0, (b.width - size.width) / 2)), floor (MAX (0, (b.height - size.height) / 2)), size.width, size.height);
}
- (void)place
{
	[CATransaction begin];
	[CATransaction setDisableActions:YES];
	picture.frame = self.editorRect;
	[CATransaction commit];
}
- (void)setFrameSize:(NSSize)s
{
	[super setFrameSize:s];
	[self place];
}
- (NSView*)hitTest:(NSPoint)p
{
	NSPoint in = [self convertPoint:p fromView:self.superview];
	return gPid && picture && NSPointInRect (in, NSIntersectionRect (self.editorRect, self.bounds)) ? self : nil;
}
- (void)updateTrackingAreas
{
	[super updateTrackingAreas];
	for (NSTrackingArea* a in self.trackingAreas.copy)
		[self removeTrackingArea:a];
	[self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
	                                                   options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingCursorUpdate | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect
	                                                     owner:self userInfo:nil]];
}
- (NSPoint)inEditor:(NSEvent*)e
{
	NSPoint p = [self convertPoint:e.locationInWindow fromView:nil], o = self.editorRect.origin;
	return NSMakePoint (p.x - o.x, p.y - o.y);
}
- (void)mouse:(NSEvent*)e
{
	// A move arrives twice when the slot has focus: once for that and once from the tracking area.
	static double lastMove;
	if (e.type == NSEventTypeMouseMoved && e.timestamp == lastMove)
		return;
	if (e.type == NSEventTypeMouseMoved)
		lastMove = e.timestamp;
	[self tick:nil]; // the plugin places its menus from its window's position, so that goes first
	Msg m {};
	NSPoint p = [self inEditor:e];
	bool crossing = e.type == NSEventTypeMouseExited || e.type == NSEventTypeMouseEntered;
	m.kind = kMouse, m.t = e.timestamp, m.x = p.x, m.y = p.y;
	m.a = crossing || e.type == NSEventTypeMouseMoved ? 0 : e.pressure;
	m.i[0] = (int32_t)e.type, m.i[1] = (int32_t)e.modifierFlags, m.i[2] = crossing || e.type == NSEventTypeMouseMoved ? 0 : (int32_t)e.clickCount;
	m.i[3] = (int32_t)e.eventNumber, m.b = CACurrentMediaTime ();
	if (!crossing)
		m.i[4] = (int32_t)e.deltaX, m.i[5] = (int32_t)e.deltaY;
	put (m);
}
- (void)mouseDown:(NSEvent*)e { [self mouse:e]; }
- (void)mouseUp:(NSEvent*)e { [self mouse:e]; }
- (void)mouseDragged:(NSEvent*)e { [self mouse:e]; }
- (void)rightMouseDown:(NSEvent*)e { [self mouse:e]; }
- (void)rightMouseUp:(NSEvent*)e { [self mouse:e]; }
- (void)rightMouseDragged:(NSEvent*)e { [self mouse:e]; }
- (void)otherMouseDown:(NSEvent*)e { [self mouse:e]; }
- (void)otherMouseUp:(NSEvent*)e { [self mouse:e]; }
- (void)otherMouseDragged:(NSEvent*)e { [self mouse:e]; }
- (void)mouseMoved:(NSEvent*)e { [self mouse:e]; }
- (void)mouseExited:(NSEvent*)e { [self mouse:e]; [NSCursor.arrowCursor set]; }
- (void)scrollWheel:(NSEvent*)e
{
	Msg m {};
	NSPoint p = [self inEditor:e];
	m.kind = kWheel, m.seq = ++gSeq, m.t = e.timestamp, m.x = p.x, m.y = p.y, m.a = e.scrollingDeltaX, m.b = e.scrollingDeltaY;
	m.i[0] = (int32_t)e.modifierFlags, m.i[1] = (int32_t)e.phase, m.i[2] = (int32_t)e.momentumPhase, m.i[3] = e.hasPreciseScrollingDeltas, m.i[4] = e.directionInvertedFromDevice;
	if (gStuck || !put (m))
		[super scrollWheel:e]; // the rack still scrolls over a stuck plugin
	else
		gPending[@(m.seq)] = e;
}
- (void)key:(NSEvent*)e
{
	bool down = e.type == NSEventTypeKeyDown, chars = e.type != NSEventTypeFlagsChanged;
	Msg m {};
	m.kind = kKey, m.seq = down ? ++gSeq : 0;
	m.t = CACurrentMediaTime (); // unique, so the plugin process can match it to its sequence number
	NSString *c = chars ? e.characters : @"", *p = chars ? e.charactersIgnoringModifiers : @"";
	m.i[0] = (int32_t)e.type, m.i[1] = (int32_t)e.modifierFlags, m.i[2] = e.keyCode, m.i[5] = chars && e.isARepeat;
	m.i[3] = (int32_t)MIN (c.length, 8ul), m.i[4] = (int32_t)MIN (p.length, 8ul);
	[c getCharacters:m.ch range:NSMakeRange (0, m.i[3])];
	[p getCharacters:m.plain range:NSMakeRange (0, m.i[4])];
	if (!down)
		return (void)put (m);
	uint32_t seq = m.seq;
	gKeys[seq % 1024].store (seq << 2 | offered);
	gPending[@(seq)] = e;
	bool sent = put (m);
	double t = m.t;
	dispatch_after (dispatch_time (DISPATCH_TIME_NOW, (int64_t)((sent && !gStuck ? gReclaimAfter : 0) * NSEC_PER_SEC)), dispatch_get_main_queue (), ^{
	  if (!claim (seq, host_has_it))
		  return;
	  gKeysReclaimed++;
	  gKeyTrip.push_back (CACurrentMediaTime () - t);
	  [self takeBack:seq];
	});
}
// The plugin did not use this key, so the host acts on it, as if it had just come up the chain.
- (void)takeBack:(uint32_t)seq
{
	NSEvent* e = gPending[@(seq)];
	[gPending removeObjectForKey:@(seq)];
	if (!e)
		return;
	gKeysBack++;
	if (e.modifierFlags & NSEventModifierFlagCommand && [NSApp.mainMenu performKeyEquivalent:e])
		return;
	[self.nextResponder keyDown:e];
}
- (void)keyDown:(NSEvent*)e { [self key:e]; }
- (void)keyUp:(NSEvent*)e { [self key:e]; }
- (void)flagsChanged:(NSEvent*)e { [self key:e]; }
- (BOOL)performKeyEquivalent:(NSEvent*)e
{
	if (self.window.firstResponder != self || !(e.modifierFlags & NSEventModifierFlagCommand) || !gPid)
		return NO;
	[self key:e];
	return YES; // answered later: it comes back through takeBack if the plugin declines
}
// Runs every display frame: tells the plugin where its slot is and who has the keyboard.
- (void)tick:(CADisplayLink*)link
{
	if (link)
	{
		double now = CACurrentMediaTime ();
		if (gLastTick)
			gLongestTick = MAX (gLongestTick, now - gLastTick);
		gLastTick = now;
	}
	if (!gPid || !gHello)
		return;
	bool shown = self.window && !self.hiddenOrHasHiddenAncestor;
	NSRect r = self.window ? [self.window convertRectToScreen:[self convertRect:self.editorRect toView:nil]] : sent;
	if (!NSEqualRects (r, sent) || shown != sentShown)
	{
		sent = r, sentShown = shown;
		Msg m {};
		m.kind = kPlace, m.x = r.origin.x, m.y = NSMaxY (NSScreen.screens[0].frame) - NSMaxY (r), m.i[0] = shown, m.i[1] = (int32_t)self.window.windowNumber;
		put (m);
	}
	bool active = NSApp.active, focus = active && self.window.isKeyWindow && self.window.firstResponder == self;
	if (focus != sentFocus || active != sentActive)
	{
		sentFocus = focus, sentActive = active;
		tell (kFocus, focus, active, self.window.firstResponder != self);
	}
}
@end

// With the plugin in this process there is no RemoteSlot to time the host's frames, so this does.
@interface FrameWatch : NSObject
@end
@implementation FrameWatch
- (void)tick:(CADisplayLink*)link
{
	double now = CACurrentMediaTime ();
	if (gLastTick)
		gLongestTick = MAX (gLongestTick, now - gLastTick);
	gLastTick = now;
}
@end
static void applyCursor (int32_t k)
{
	gCursorSets++, gLastCursor = k;
	if (k == 100)
		return [NSCursor hide];
	if (k == 101)
		return [NSCursor unhide];
	NSArray<NSCursor*>* known = @[ NSCursor.arrowCursor, NSCursor.IBeamCursor, NSCursor.pointingHandCursor, NSCursor.openHandCursor,
	                    NSCursor.closedHandCursor, NSCursor.resizeLeftRightCursor, NSCursor.resizeUpDownCursor, NSCursor.crosshairCursor ];
	[(k >= 0 ? known[k] : NSCursor.arrowCursor) set];
}
static void showContext (uint32_t ident)
{
	[CATransaction begin];
	[CATransaction setDisableActions:YES];
	[gSlot->picture removeFromSuperlayer];
	gSlot->picture = ident ? [CALayer layerWithRemoteClientId:ident] : nil; // public API
	if (gSlot->picture)
	{
		gSlot->picture.anchorPoint = CGPointZero;
		[gSlot.layer addSublayer:gSlot->picture];
		[gSlot place];
	}
	[CATransaction commit];
}
static std::string gState;
static uint32_t gStateSeq;
static void hostHandle (const Msg& m)
{
	switch (m.kind)
	{
		case kHello: gHello = true, gEvent (1, m.i[0], 0); break;
		case kContext: gContext = (uint32_t)m.i[0], showContext (gContext); break;
		case kSize:
			gSlot->size = NSMakeSize (m.i[0], m.i[1]);
			[gSlot place];
			gEvent (2, m.i[0], m.i[1]);
			break;
		case kKeyReply:
		{
			NSEvent* e = gPending[@(m.seq)];
			if (e)
				gKeyTrip.push_back (CACurrentMediaTime () - e.timestamp);
			m.i[0] ? [gPending removeObjectForKey:@(m.seq)] : [gSlot takeBack:m.seq];
			break;
		}
		case kWheelReply:
		{
			NSEvent* e = gPending[@(m.seq)];
			[gPending removeObjectForKey:@(m.seq)];
			if (!m.i[0] && e)
				[gSlot.nextResponder scrollWheel:e];
			break;
		}
		case kMouseDone:
			if (m.b)
				gMouseTrip.push_back (m.a - m.b);
			break;
		case kCursor: applyCursor (m.i[0]); break;
		case kWantFocus: [gSlot.window makeFirstResponder:gSlot]; break;
		case kWantActive:
			[NSApp yieldActivationToApplication:[NSRunningApplication runningApplicationWithProcessIdentifier:gPid]];
			tell (kMayActivate);
			break;
		case kGiveActive:
			[NSApp activateIgnoringOtherApps:YES];
			[gSlot.window makeKeyWindow];
			break;
		case kPong:
			gOldestPing = 0;
			if (gStuck)
				gStuck = false, gEvent (4, 0, 0);
			break;
		case kState: gState = m.text, gStateSeq = m.seq; break;
		case kAttached:
		case kRemoved: gWaiting = false; break;
		case kLogLine: gLog (m.text); break;
		default: break;
	}
}

extern "C" {
void rm_init (SpLog log, RmEvent event)
{
	gLog = log, gEvent = event;
	gPending = [NSMutableDictionary dictionary];
	gSlot = [[RemoteSlot alloc] initWithFrame:NSMakeRect (0, 0, 400, 300)];
	gSlot.wantsLayer = YES;
	gSlot.layer.masksToBounds = YES;
	gSlot->size = NSMakeSize (400, 300);
	NSNotificationCenter* c = NSNotificationCenter.defaultCenter;
	[c addObserverForName:NSApplicationDidBecomeActiveNotification object:nil queue:nil usingBlock:^(NSNotification*) { gLog ("(host became the active app)"); }];
	[c addObserverForName:NSApplicationDidResignActiveNotification object:nil queue:nil usingBlock:^(NSNotification*) { gLog ("(host no longer the active app)"); }];
}
// Starts the plugin process. Returns at once; event 1 says when it has loaded the plugin.
bool rm_start (const char* path)
{
	int s[2];
	if (socketpair (AF_UNIX, SOCK_DGRAM, 0, s))
		return false;
	int big = 1 << 20;
	for (int fd : s)
	{
		setsockopt (fd, SOL_SOCKET, SO_SNDBUF, &big, sizeof big);
		setsockopt (fd, SOL_SOCKET, SO_RCVBUF, &big, sizeof big);
		fcntl (fd, F_SETFD, FD_CLOEXEC);
	}
	char name[] = "/tmp/remote-editor-XXXXXX";
	int shm = mkstemp (name);
	unlink (name);
	ftruncate (shm, 4096);
	fcntl (shm, F_SETFD, FD_CLOEXEC);
	mapKeys (shm);
	posix_spawn_file_actions_t fa;
	posix_spawn_file_actions_init (&fa);
	posix_spawn_file_actions_adddup2 (&fa, s[1], 3);
	posix_spawn_file_actions_adddup2 (&fa, shm, 4);
	std::string exe = NSBundle.mainBundle.executablePath.UTF8String;
	char* av[] = {exe.data (), (char*)"guest", (char*)path, nullptr};
	gHello = gStuck = gWaiting = false, gOldestPing = 0;
	if (posix_spawn (&gPid, exe.c_str (), &fa, nullptr, av, environ))
		return gPid = 0, false;
	close (s[1]);
	close (shm);
	gSock = s[0];
	onReadable (^{
	  Msg m;
	  while (get (m))
		  hostHandle (m);
	});
	static dispatch_source_t died, ping;
	pid_t pid = gPid;
	died = dispatch_source_create (DISPATCH_SOURCE_TYPE_PROC, pid, DISPATCH_PROC_EXIT, dispatch_get_main_queue ());
	dispatch_source_set_event_handler (died, ^{
	  int st = 0;
	  waitpid (pid, &st, 0);
	  gPid = 0, gHello = false;
	  showContext (0);
	  // Keys it never answered are the host's now, unless it had already claimed them.
	  for (NSNumber* n in gPending.allKeys)
		  if (gPending[n].type == NSEventTypeKeyDown && claim (n.unsignedIntValue, host_has_it))
			  [gSlot takeBack:n.unsignedIntValue];
	  [gPending removeAllObjects];
	  [NSCursor unhide];
	  gEvent (3, WIFSIGNALED (st) ? WTERMSIG (st) : 0, WIFEXITED (st) ? WEXITSTATUS (st) : 0);
	});
	dispatch_resume (died);
	ping = dispatch_source_create (DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue ());
	dispatch_source_set_timer (ping, DISPATCH_TIME_NOW, NSEC_PER_SEC / 10, 0);
	dispatch_source_set_event_handler (ping, ^{
	  double now = CACurrentMediaTime ();
	  if (!gPid || !gHello)
		  return;
	  if (gOldestPing && now - gOldestPing > 0.5 && !gStuck)
		  gStuck = true, gEvent (4, 1, 0);
	  if (!gOldestPing)
		  gOldestPing = now, tell (kPing);
	});
	dispatch_resume (ping);
	return true;
}
void rm_mount (void* container)
{
	NSView* c = (__bridge NSView*)container;
	gSlotView = gSlot;
	gSlot.frame = c.bounds;
	[c addSubview:gSlot];
	static CADisplayLink* link;
	if (!link)
	{
		link = [gSlot displayLinkWithTarget:gSlot selector:@selector (tick:)];
		[link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
	}
	[gSlot tick:nil];
}
// The plugin process answers each of these. Send the next only after the answer (rm_waiting is
// false): sent back to back they pile up, and Massive X crashes when closed the moment it opens.
void rm_attach () { [gSlot tick:nil], gWaiting = true, tell (kAttach); }
void rm_detach () { gWaiting = true, tell (kDetach); }
bool rm_waiting () { return gWaiting && gPid; }
void rm_host_resize (int32_t w, int32_t h) { tell (kHostResize, w, h); }
void rm_fake_ask (int32_t w, int32_t h) { tell (kFakeAsk, w, h); }
void rm_click_menu (int32_t x, int32_t y) { tell (kClickMenu, x, y); }
void rm_close_windows () { tell (kCloseWindows); }
void rm_hang (int32_t ms) { tell (kHang, ms); }
void rm_signal (int32_t s)
{
	if (gPid)
		kill (gPid, s);
}
int32_t rm_pid () { return gPid; }
bool rm_stuck () { return gStuck; }
// Clean stop, with a limit. A plugin that won't leave is killed.
void rm_stop ()
{
	if (!gPid)
		return;
	tell (kQuit);
	int st;
	for (int i = 0; i < 100; i++, usleep (10000))
		if (waitpid (gPid, &st, WNOHANG) == gPid)
			return (void)(gPid = 0);
	kill (gPid, SIGKILL);
	waitpid (gPid, &st, 0);
	gPid = 0;
}
// Test only: ask the plugin process for its state and wait up to half a second for it.
bool rm_state (char* out, int32_t cap)
{
	Msg q {};
	q.kind = kQuery, q.seq = ++gSeq;
	out[0] = 0;
	if (!gPid || !put (q))
		return false;
	for (double end = CACurrentMediaTime () + 0.5; CACurrentMediaTime () < end;)
	{
		pollfd p {gSock, POLLIN, 0};
		poll (&p, 1, 20);
		Msg m;
		while (get (m))
			hostHandle (m);
		if (gStateSeq == q.seq)
			return snprintf (out, cap, "%s", gState.c_str ()), true;
	}
	return false;
}
void rm_geometry (RmGeometry* g)
{
	memset (g, 0, sizeof *g);
	NSView* c = gSlot.superview;
	rectOut (c.superview.frame, g->clip);
	rectOut (c.frame, g->container);
	rectOut (gSlot.frame, g->slot);
	rectOut (gSlot.editorRect, g->editor);
	rectOut (gSlot.visibleRect, g->visible);
	g->in_window = gSlot.window != nil, g->hidden = gSlot.hiddenOrHasHiddenAncestor, g->has_picture = gSlot->picture != nil;
}
// 0 nothing, 1 the plugin's slot, 2 anything else.
int32_t rm_hit (double x, double y)
{
	NSWindow* w = gSlot.window;
	NSView* hit = [w.contentView.superview hitTest:toBase (w, x, y)];
	return !hit ? 0 : hit == gSlot ? 1 : 2;
}
// What the host has seen. Resets the timing part.
void rm_counts (int32_t* n, double* key, double* mouse, double* queue, double* tick)
{
	n[0] = gKeysBack, n[1] = gKeysReclaimed, n[2] = gCursorSets, n[3] = gLastCursor;
	auto sum = [] (std::vector<double>& v, double* o) {
		std::sort (v.begin (), v.end ());
		o[0] = v.empty () ? 0 : v[v.size () / 2] * 1000, o[1] = v.empty () ? 0 : v.back () * 1000, o[2] = v.size ();
		v.clear ();
	};
	sum (gKeyTrip, key), sum (gMouseTrip, mouse), sum (gQueueWait, queue);
	*tick = gLongestTick * 1000;
	gLongestTick = 0;
}

//--- Delay measurement -----------------------------------------------------
// A green bar the host draws itself, moved by the same event that moves the plugin's red bar.
static CALayer* gGreen;
static double gGreenDX;
void rm_marker (double x, double y, double w, double h)
{
	NSView* v = hostWindow ().contentView;
	NSView* strip = [[NSView alloc] initWithFrame:NSMakeRect (x, v.superview.flipped ? y : v.frame.size.height - y - h, w, h)];
	strip.wantsLayer = YES;
	strip.layer.backgroundColor = NSColor.blackColor.CGColor;
	gGreen = [CALayer layer];
	gGreen.backgroundColor = [NSColor colorWithSRGBRed:0 green:1 blue:0 alpha:1].CGColor;
	gGreen.frame = CGRectMake (-10, 0, 6, h);
	[strip.layer addSublayer:gGreen];
	[v.superview addSubview:strip positioned:NSWindowAbove relativeTo:nil]; // Rune keeps its own views on top of its content view
	gGreenDX = x;
	[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDragged handler:^(NSEvent* e) {
	  [CATransaction begin];
	  [CATransaction setDisableActions:YES];
	  gGreen.frame = CGRectMake (e.locationInWindow.x - gGreenDX - 3, 0, 6, h);
	  [CATransaction commit];
	  return e;
	}];
}
// Moves at a steady speed for `secs`, 120 events a second, starting at (x0, y0) and going by (dx, dy).
// Turns round at the end, so a slow plugin can't look fast by stopping.
void rm_sweep (double x0, double y0, double dx, double dy, double secs, int32_t turns)
{
	static id watch;
	if (!watch)
		watch = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDragged handler:^(NSEvent* e) {
		  gQueueWait.push_back (CACurrentMediaTime () - e.timestamp);
		  return e;
		}];
	static CADisplayLink* ticks;
	static FrameWatch* frames;
	if (!gSlot && !ticks)
	{
		frames = [FrameWatch new];
		ticks = [hostWindow ().contentView displayLinkWithTarget:frames selector:@selector (tick:)];
		[ticks addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
	}
	static dispatch_source_t t;
	__block int i = 0;
	int n = (int)(secs * 120);
	sp_mouse (NSEventTypeLeftMouseDown, x0, y0, 1);
	t = dispatch_source_create (DISPATCH_SOURCE_TYPE_TIMER, DISPATCH_TIMER_STRICT, 0, dispatch_get_main_queue ());
	dispatch_source_set_timer (t, DISPATCH_TIME_NOW, NSEC_PER_SEC / 120, 0);
	dispatch_source_set_event_handler (t, ^{
	  double u = (double)++i / n * turns, f = u - floor (u);
	  if ((int)floor (u) % 2)
		  f = 1 - f;
	  bool end = i >= n;
	  sp_mouse (end ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDragged, x0 + dx * f, y0 + dy * f, 1);
	  if (end)
		  dispatch_source_cancel (t);
	});
	dispatch_resume (t);
}
// The editor window's rectangle on the display, for the recorder.
void rm_screen_rect (double x, double y, double w, double h, double* o)
{
	NSWindow* win = hostWindow ();
	NSRect r = [win convertRectToScreen:NSMakeRect (x, win.contentView.frame.size.height - y - h, w, h)];
	o[0] = r.origin.x, o[1] = NSMaxY (NSScreen.screens[0].frame) - NSMaxY (r), o[2] = r.size.width, o[3] = r.size.height;
}
void rm_pointer (double x, double y) // window point; negative puts it back where it was
{
	static CGPoint was;
	if (x < 0)
		return (void)CGWarpMouseCursorPosition (was);
	double r[4];
	rm_screen_rect (x, y, 0, 0, r);
	CGEventRef e = CGEventCreate (nullptr);
	if (!was.x && !was.y)
		was = CGEventGetLocation (e);
	CFRelease (e);
	CGWarpMouseCursorPosition (CGPointMake (r[0], r[1]));
}
int32_t rm_front () { return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier; }
double rm_now () { return CACurrentMediaTime (); }
}

//=== Recorder: a third process that reads frames off the display ============
@interface Recorder : NSObject <SCStreamOutput>
{
@public
	double gap; // rows between the two strips, as a fraction of the height
	uint64_t last;
}
@end
@implementation Recorder
- (void)stream:(SCStream*)s didOutputSampleBuffer:(CMSampleBufferRef)b ofType:(SCStreamOutputType)t
{
	NSDictionary* info = ((__bridge NSArray*)CMSampleBufferGetSampleAttachmentsArray (b, false)).firstObject;
	if ([info[SCStreamFrameInfoStatus] intValue] != SCFrameStatusComplete)
		return;
	mach_timebase_info_data_t tb;
	mach_timebase_info (&tb);
	double shown = [info[SCStreamFrameInfoDisplayTime] unsignedLongLongValue] * (double)tb.numer / tb.denom / 1e9;
	CVPixelBufferRef px = CMSampleBufferGetImageBuffer (b);
	CVPixelBufferLockBaseAddress (px, kCVPixelBufferLock_ReadOnly);
	uint8_t* base = (uint8_t*)CVPixelBufferGetBaseAddress (px);
	size_t row = CVPixelBufferGetBytesPerRow (px), w = CVPixelBufferGetWidth (px), h = CVPixelBufferGetHeight (px);
	// Centre of the pixels where channel c dominates, in one row.
	auto bar = [&] (size_t y, int c) {
		double sum = 0, n = 0;
		uint8_t* p = base + y * row;
		for (size_t x = 0; x < w; x++, p += 4)
			if (p[c] > 180 && p[(c + 1) % 3] < 110 && p[(c + 2) % 3] < 110)
				sum += x, n++;
		return n ? sum / n : -1;
	};
	uint64_t hash = 1469598103934665603ull;
	for (size_t y = 0; y < h; y += 2)
		for (size_t x = 0; x < w; x += 2)
			hash = (hash ^ *(uint32_t*)(base + y * row + x * 4)) * 1099511628211ull;
	printf ("%.6f %.1f %.1f %d\n", shown, bar ((size_t)(h * 0.04), 1), bar ((size_t)(h * 0.91), 2), hash != last);
	last = hash;
	CVPixelBufferUnlockBaseAddress (px, kCVPixelBufferLock_ReadOnly);
}
@end
// Prints one line for each new frame: display time, green bar, red bar, whether any pixel changed.
extern "C" int32_t rm_record (double x, double y, double w, double h, double secs)
{
	@autoreleasepool
	{
		[NSApplication sharedApplication];
		Recorder* r = [Recorder new];
		__block SCStream* stream;
		[SCShareableContent getShareableContentWithCompletionHandler:^(SCShareableContent* c, NSError* e) {
		  if (!c)
		  {
			  fprintf (stderr, "no screen capture: %s\n", e.localizedDescription.UTF8String);
			  exit (1);
		  }
		  SCContentFilter* f = [[SCContentFilter alloc] initWithDisplay:c.displays.firstObject excludingWindows:@[]];
		  SCStreamConfiguration* k = [SCStreamConfiguration new];
		  k.sourceRect = CGRectMake (x, y, w, h);
		  k.width = (size_t)w, k.height = (size_t)h;
		  k.pixelFormat = kCVPixelFormatType_32BGRA;
		  k.minimumFrameInterval = kCMTimeZero; // every display refresh
		  k.queueDepth = 8;
		  k.showsCursor = NO;
		  stream = [[SCStream alloc] initWithFilter:f configuration:k delegate:nil];
		  [stream addStreamOutput:r type:SCStreamOutputTypeScreen sampleHandlerQueue:dispatch_queue_create ("rec", nullptr) error:nil];
		  [stream startCaptureWithCompletionHandler:^(NSError* e) {
			if (e)
				fprintf (stderr, "capture failed: %s\n", e.localizedDescription.UTF8String), exit (1);
			fprintf (stderr, "recording\n");
			dispatch_after (dispatch_time (DISPATCH_TIME_NOW, (int64_t)(secs * NSEC_PER_SEC)), dispatch_get_main_queue (), ^{ fflush (stdout), exit (0); });
		  }];
		}];
		[NSApp run];
	}
	return 0;
}
