// Throwaway spike. Copied from ../rune-vst3-editor/src/shim.mm: the smallest VST3 editor host.
// One plugin, one editor, main thread only. Included by remote.mm, which runs it in the plugin
// process. With --in-process the host runs it itself, as the baseline to compare against.
// Changed here: the test double has more controls, and declined wheel events are counted.
#import <Cocoa/Cocoa.h>
#include <os/proc.h>
#include <mach/mach.h>

#include "pluginterfaces/gui/iplugview.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstmessage.h"
#include "pluginterfaces/vst/ivstunits.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"

using namespace Steinberg;

// The SDK leaves interface ids to the host binary (samples/.../usediids.cpp).
namespace Steinberg {
namespace Vst {
DEF_CLASS_IID (IAttributeList)
DEF_CLASS_IID (IAudioProcessor)
DEF_CLASS_IID (IComponent)
DEF_CLASS_IID (IComponentHandler)
DEF_CLASS_IID (IConnectionPoint)
DEF_CLASS_IID (IEditController)
DEF_CLASS_IID (IEditController2)
DEF_CLASS_IID (IHostApplication)
DEF_CLASS_IID (IMessage)
DEF_CLASS_IID (IMidiMapping)
DEF_CLASS_IID (IPlugInterfaceSupport)
DEF_CLASS_IID (IProgramListData)
DEF_CLASS_IID (ITestPlugProvider)
DEF_CLASS_IID (ITestPlugProvider2)
DEF_CLASS_IID (IUnitData)
DEF_CLASS_IID (IUnitInfo)
} // namespace Vst
} // namespace Steinberg

extern "C" {
void CGEventSetWindowLocation (CGEventRef, CGPoint); // private CoreGraphics, test input only
typedef void (*SpLog) (const char*);
typedef void (*SpResized) (int32_t, int32_t);
struct SpGeometry
{
	double clip[4], container[4], fill[4], parent[4], plug[4]; // x, y, w, h in own superview
	double visible[4];                                         // parent.visibleRect
	double backing;
	int32_t plug_views, in_window, hidden;
};
}

static SpLog gLog;
static __weak NSView* gSlotView; // set by remote.mm
static SpResized gResized;
static void logf (NSString* format, ...) NS_FORMAT_FUNCTION (1, 2);
static void logf (NSString* format, ...)
{
	va_list args;
	va_start (args, format);
	NSString* s = [[NSString alloc] initWithFormat:format arguments:args];
	va_end (args);
	if (gLog)
		gLog (s.UTF8String);
}

//--- Views ---------------------------------------------------------------
// Rune stretches every direct child of its container. This view takes that stretching, and keeps
// the plugin's parent at the negotiated size: centred when the slot is larger, top-left otherwise.
@interface SpikeFill : NSView
@property (nonatomic) NSSize negotiated;
@end
@implementation SpikeFill
- (BOOL)isFlipped { return YES; }
- (void)place
{
	NSView* p = self.subviews.firstObject;
	if (!p)
		return;
	NSSize s = self.negotiated, b = self.bounds.size;
	p.frame = NSMakeRect (floor (MAX (0, (b.width - s.width) / 2)),
	                      floor (MAX (0, (b.height - s.height) / 2)), s.width, s.height);
}
- (void)setFrameSize:(NSSize)size
{
	[super setFrameSize:size];
	[self place];
}
@end

static int32_t gKeysPassedUp;
@interface SpikeParent : NSView // what the plugin receives in IPlugView::attached
@end
@implementation SpikeParent
// Only counts: a key arriving here is one the plugin declined and passed up the responder chain.
- (void)keyDown:(NSEvent*)e
{
	gKeysPassedUp++;
	[super keyDown:e];
}
@end

//--- Host state ----------------------------------------------------------
namespace {
VST3::Hosting::Module::Ptr gModule;
IPtr<Vst::PlugProvider> gProvider;
IPtr<IPlugView> gView;
__strong SpikeFill* gFill;
__strong SpikeParent* gParent;
bool gAttached, gAttaching, gResizing;
int32_t gResizeCalls, gResizeInAttach, gResizeRefused, gOnSize, gResizeInAttachChanged;
NSHashTable* gLiveHosts;     // weak: every SpikeFill / SpikeParent ever made
NSHashTable* gLivePlugViews; // weak: every top-level view a plugin ever added

struct Frame : IPlugFrame
{
	tresult PLUGIN_API resizeView (IPlugView* view, ViewRect* r) override
	{
		gResizeCalls++;
		if (gAttaching)
			gResizeInAttach++;
		if (!view || !r || view != gView.get () || !gParent)
			return kInvalidArgument;
		if (gResizing)
		{
			gResizeRefused++;
			logf (@"resizeView re-entered, refused");
			return kResultFalse;
		}
		ViewRect old;
		view->getSize (&old);
		bool changed = gFill.negotiated.width != r->getWidth () || gFill.negotiated.height != r->getHeight ();
		if (gAttaching && changed)
			gResizeInAttachChanged++;
		logf (@"resizeView to %dx%d, parent was %.0fx%.0f, getSize %dx%d%s", r->getWidth (),
		      r->getHeight (), gFill.negotiated.width, gFill.negotiated.height, old.getWidth (),
		      old.getHeight (), gAttaching ? " (inside attached)" : "");
		gResizing = true;
		gFill.negotiated = NSMakeSize (r->getWidth (), r->getHeight ());
		[gFill place];
		ViewRect now;
		view->getSize (&now);
		if (now.getWidth () != r->getWidth () || now.getHeight () != r->getHeight ())
		{
			gOnSize++;
			view->onSize (r); // must happen inside the plugin's own call stack
		}
		gResizing = false;
		if (gResized)
			gResized (r->getWidth (), r->getHeight ()); // Rune layout follows on its next frame
		return kResultTrue;
	}
	tresult PLUGIN_API queryInterface (const TUID iid, void** obj) override
	{
		if (FUnknownPrivate::iidEqual (iid, IPlugFrame::iid) ||
		    FUnknownPrivate::iidEqual (iid, FUnknown::iid))
		{
			*obj = this;
			return kResultTrue;
		}
		*obj = nullptr;
		return kNoInterface;
	}
	uint32 PLUGIN_API addRef () override { return 1000; }
	uint32 PLUGIN_API release () override { return 1000; }
} gFrame;

struct Handler : Vst::IComponentHandler
{
	tresult PLUGIN_API beginEdit (Vst::ParamID) override { return kResultOk; }
	tresult PLUGIN_API performEdit (Vst::ParamID, Vst::ParamValue) override { return kResultOk; }
	tresult PLUGIN_API endEdit (Vst::ParamID) override { return kResultOk; }
	tresult PLUGIN_API restartComponent (int32) override { return kResultOk; }
	tresult PLUGIN_API queryInterface (const TUID iid, void** obj) override
	{
		if (FUnknownPrivate::iidEqual (iid, Vst::IComponentHandler::iid) ||
		    FUnknownPrivate::iidEqual (iid, FUnknown::iid))
		{
			*obj = this;
			return kResultTrue;
		}
		*obj = nullptr;
		return kNoInterface;
	}
	uint32 PLUGIN_API addRef () override { return 1000; }
	uint32 PLUGIN_API release () override { return 1000; }
} gHandler;

//--- Test double ----------------------------------------------------------
// Not a plugin. An IPlugView whose behaviour is known: it asks for a new size inside attached(),
// has a native text field, a pad that uses only the letter Z, and a pad that uses Space.
int32_t gPadKeys;
struct FakeView;
} // namespace
@interface SpikePad : NSView
@property (nonatomic, copy) NSString* uses;
@end
@implementation SpikePad
- (BOOL)acceptsFirstResponder { return YES; }
- (void)mouseDown:(NSEvent*)e { [self.window makeFirstResponder:self]; }
- (void)keyDown:(NSEvent*)e
{
	if ([e.characters isEqualToString:self.uses])
		gPadKeys++;
	else
		[super keyDown:e];
}
- (void)drawRect:(NSRect)r
{
	[NSColor.darkGrayColor setFill];
	NSRectFill (self.bounds);
	[[NSString stringWithFormat:@"uses '%@'", self.uses] drawAtPoint:NSMakePoint (8, 8)
	     withAttributes:@{NSForegroundColorAttributeName : NSColor.whiteColor}];
}
@end
// Draws a red bar at the mouse while dragging. The recorder reads the bar's position off the screen.
int32_t gDragEvents, gWheelUsed, gHoverMoves, gHoverIn, gHoverOut, gRightClicks;
char gMenuPick[64] = "-", gDialog[64] = "-";
@interface SpikeDrag : NSView { double at; }
@end
@implementation SpikeDrag
- (void)mouseDown:(NSEvent*)e { [self mouseDragged:e]; }
- (void)mouseDragged:(NSEvent*)e
{
	gDragEvents++;
	at = [self convertPoint:e.locationInWindow fromView:nil].x;
	[self setNeedsDisplay:YES];
}
- (void)drawRect:(NSRect)r
{
	[NSColor.blackColor setFill];
	NSRectFill (self.bounds);
	[[NSColor colorWithSRGBRed:1 green:0 blue:0 alpha:1] setFill];
	NSRectFill (NSMakeRect (at - 3, 0, 6, self.bounds.size.height));
}
@end
@interface SpikeWheel : NSView // uses the wheel, shows hover, sets a cursor
@end
@implementation SpikeWheel
- (void)updateTrackingAreas
{
	[super updateTrackingAreas];
	for (NSTrackingArea* a in self.trackingAreas.copy)
		[self removeTrackingArea:a];
	[self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
	                                                   options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveAlways | NSTrackingInVisibleRect
	                                                     owner:self
	                                                  userInfo:nil]];
}
- (void)scrollWheel:(NSEvent*)e { gWheelUsed += e.scrollingDeltaY != 0; }
- (void)mouseMoved:(NSEvent*)e { gHoverMoves++; }
- (void)mouseEntered:(NSEvent*)e { gHoverIn++; [NSCursor.pointingHandCursor set]; }
- (void)mouseExited:(NSEvent*)e { gHoverOut++; [NSCursor.arrowCursor set]; }
- (void)rightMouseDown:(NSEvent*)e { gRightClicks++; }
- (void)drawRect:(NSRect)r { [NSColor.purpleColor setFill]; NSRectFill (self.bounds); }
@end
@interface SpikeButtons : NSObject
@end
@implementation SpikeButtons
- (void)menu:(NSButton*)b
{
	NSMenu* m = [[NSMenu alloc] initWithTitle:@""];
	m.autoenablesItems = NO;
	for (NSString* t in @[ @"Saw", @"Square", @"Noise" ])
		[m addItemWithTitle:t action:@selector (pick:) keyEquivalent:@""].target = self;
	[m popUpMenuPositioningItem:nil atLocation:NSMakePoint (0, 0) inView:b];
}
- (void)pick:(NSMenuItem*)i { snprintf (gMenuPick, 64, "%s", i.title.UTF8String); }
- (void)alert:(NSButton*)b
{
	snprintf (gDialog, 64, "alert open");
	NSAlert* a = [NSAlert new];
	a.messageText = @"Plugin alert";
	snprintf (gDialog, 64, "alert returned %ld", (long)[a runModal]);
}
- (void)window:(NSButton*)b
{
	static NSWindow* w;
	w = [[NSWindow alloc] initWithContentRect:NSMakeRect (0, 0, 300, 120) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
	                                  backing:NSBackingStoreBuffered defer:NO];
	w.releasedWhenClosed = NO;
	w.title = @"Plugin window";
	[w.contentView addSubview:[[NSTextField alloc] initWithFrame:NSMakeRect (20, 40, 200, 24)]];
	NSPoint p = [b.window convertPointToScreen:[b convertPoint:NSZeroPoint toView:nil]];
	[w setFrameTopLeftPoint:p];
	[w makeKeyAndOrderFront:nil];
	snprintf (gDialog, 64, "window open");
}
- (void)open:(NSButton*)b
{
	snprintf (gDialog, 64, "open panel open");
	NSOpenPanel* p = NSOpenPanel.openPanel;
	snprintf (gDialog, 64, "open panel returned %ld", (long)[p runModal]);
}
@end
static SpikeButtons* gButtons;
namespace {
struct FakeView : IPlugView
{
	uint32 refs {1};
	IPlugFrame* frame {nullptr};
	__strong NSView* root;
	int32 w {500}, h {300};
	void ask (int32 nw, int32 nh)
	{
		ViewRect r (0, 0, nw, nh);
		if (frame)
			frame->resizeView (this, &r);
	}
	tresult PLUGIN_API isPlatformTypeSupported (FIDString t) override { return strcmp (t, kPlatformTypeNSView) ? kResultFalse : kResultTrue; }
	tresult PLUGIN_API attached (void* parent, FIDString) override
	{
		root = [[NSView alloc] initWithFrame:NSMakeRect (0, 0, w, h)];
		root.wantsLayer = YES;
		root.layer.backgroundColor = NSColor.systemTealColor.CGColor;
		NSTextField* f = [[NSTextField alloc] initWithFrame:NSMakeRect (20, 20, 200, 24)];
		SpikePad* a = [[SpikePad alloc] initWithFrame:NSMakeRect (20, 60, 120, 60)];
		SpikePad* b = [[SpikePad alloc] initWithFrame:NSMakeRect (160, 60, 120, 60)];
		a.uses = @"z", b.uses = @" ";
		for (NSView* v in @[ f, a, b, [[SpikeDrag alloc] initWithFrame:NSMakeRect (20, 140, 500, 60)], [[SpikeWheel alloc] initWithFrame:NSMakeRect (320, 20, 120, 60)] ])
			[root addSubview:v];
		gButtons = [SpikeButtons new];
		int x = 20;
		for (NSString* t in @[ @"menu", @"alert", @"window", @"open" ])
		{
			NSButton* n = [NSButton buttonWithTitle:t target:gButtons action:NSSelectorFromString ([t stringByAppendingString:@":"])];
			if (x == 20)
				[n sendActionOn:NSEventMaskLeftMouseDown]; // opens on press, as most plugin menus do
			n.frame = NSMakeRect (x, 220, 90, 28);
			x += 110;
			[root addSubview:n];
		}
		[(__bridge NSView*)parent addSubview:root];
		ask (640, 420); // synchronous, inside attached()
		return kResultTrue;
	}
	tresult PLUGIN_API removed () override { [root removeFromSuperview]; root = nil; return kResultTrue; }
	tresult PLUGIN_API onWheel (float) override { return kResultFalse; }
	tresult PLUGIN_API onKeyDown (char16, int16, int16) override { return kResultFalse; }
	tresult PLUGIN_API onKeyUp (char16, int16, int16) override { return kResultFalse; }
	tresult PLUGIN_API getSize (ViewRect* r) override { *r = ViewRect (0, 0, w, h); return kResultTrue; }
	tresult PLUGIN_API onSize (ViewRect* r) override
	{
		w = r->getWidth (), h = r->getHeight ();
		[root setFrameSize:NSMakeSize (w, h)];
		return kResultTrue;
	}
	tresult PLUGIN_API onFocus (TBool) override { return kResultTrue; }
	tresult PLUGIN_API setFrame (IPlugFrame* f) override { frame = f; return kResultTrue; }
	tresult PLUGIN_API canResize () override { return kResultFalse; }
	tresult PLUGIN_API checkSizeConstraint (ViewRect*) override { return kResultTrue; }
	tresult PLUGIN_API queryInterface (const TUID iid, void** obj) override
	{
		if (FUnknownPrivate::iidEqual (iid, IPlugView::iid) || FUnknownPrivate::iidEqual (iid, FUnknown::iid))
		{
			*obj = this, refs++;
			return kResultTrue;
		}
		return *obj = nullptr, kNoInterface;
	}
	uint32 PLUGIN_API addRef () override { return ++refs; }
	uint32 PLUGIN_API release () override
	{
		if (--refs)
			return refs;
		delete this;
		return 0;
	}
	virtual ~FakeView () {}
};
bool gFake;

void rectOut (NSRect r, double* o)
{
	o[0] = r.origin.x, o[1] = r.origin.y, o[2] = r.size.width, o[3] = r.size.height;
}
NSWindow* hostWindow () { return gSlotView.window ?: gFill.window ?: NSApp.keyWindow ?: NSApp.windows.firstObject; }
NSPoint toBase (NSWindow* w, double x, double y)
{
	return NSMakePoint (x, w.contentView.frame.size.height - y);
}
} // namespace

extern "C" {
void sp_live (int32_t* hosts, int32_t* plugViews);
double sp_footprint_mb ();

void sp_init (SpLog log, SpResized resized)
{
	gLog = log;
	gResized = resized;
	gLiveHosts = [NSHashTable weakObjectsHashTable];
	gLivePlugViews = [NSHashTable weakObjectsHashTable];
}

//--- Plugin lifetime -----------------------------------------------------
bool sp_load (const char* path)
{
	if (!strcmp (path, "fake"))
	{
		logf (@"using the IPlugView test double, not a plugin");
		return gFake = true;
	}
	static Vst::HostApplication host;
	Vst::PluginContextFactory::instance ().setPluginContext (&host);
	std::string error;
	gModule = VST3::Hosting::Module::create (path, error);
	if (!gModule)
	{
		logf (@"load failed: %s", error.c_str ());
		return false;
	}
	auto factory = gModule->getFactory ();
	factory.setHostContext (&host);
	for (auto& info : factory.classInfos ())
	{
		if (info.category () != kVstAudioEffectClass)
			continue;
		auto p = owned (new Vst::PlugProvider (factory, info, true));
		if (!p->initialize () || !p->getControllerPtr ())
			return false;
		gProvider = p;
		gProvider->getControllerPtr ()->setComponentHandler (&gHandler);
		logf (@"loaded %s %s by %s, built with %s", info.name ().c_str (), info.version ().c_str (),
		      info.vendor ().c_str (), info.sdkVersion ().c_str ());
		return true;
	}
	logf (@"no audio effect class");
	return false;
}

void sp_unload ()
{
	gProvider = nullptr;
	gModule.reset ();
}

bool sp_attach (void* containerPtr)
{
	if (gAttached || (!gProvider && !gFake))
		return false;
	NSView* container = (__bridge NSView*)containerPtr;
	gView = gFake ? owned (static_cast<IPlugView*> (new FakeView))
	              : owned (gProvider->getControllerPtr ()->createView (Vst::ViewType::kEditor));
	if (!gView || gView->isPlatformTypeSupported (kPlatformTypeNSView) != kResultTrue)
	{
		logf (@"no NSView editor");
		gView = nullptr;
		return false;
	}
	ViewRect size;
	gView->getSize (&size);
	gFill = [[SpikeFill alloc] initWithFrame:container.bounds];
	gFill.autoresizesSubviews = NO;
	gFill.negotiated = NSMakeSize (size.getWidth (), size.getHeight ());
	gParent = [[SpikeParent alloc] initWithFrame:NSMakeRect (0, 0, size.getWidth (), size.getHeight ())];
	[gFill addSubview:gParent];
	[container addSubview:gFill]; // Rune resizes gFill here, never gParent
	[gFill place];
	[gLiveHosts addObject:gFill];
	[gLiveHosts addObject:gParent];

	gView->setFrame (&gFrame);
	gAttaching = true;
	tresult r = gView->attached ((__bridge void*)gParent, kPlatformTypeNSView);
	gAttaching = false;
	if (r != kResultTrue)
	{
		logf (@"attached returned %d", r);
		gView->setFrame (nullptr);
		gView = nullptr;
		[gFill removeFromSuperview];
		gFill = nil, gParent = nil;
		return false;
	}
	gAttached = true;
	for (NSView* v in gParent.subviews)
		[gLivePlugViews addObject:v];
	ViewRect after;
	gView->getSize (&after);
	if (gResized)
		gResized (after.getWidth (), after.getHeight ());
	return true;
}

// Frame cleared, removed() once while the parent is alive, view released, then our views go.
bool sp_detach ()
{
	if (!gAttached)
		return false;
	for (NSView* v in gParent.subviews)
		[gLivePlugViews addObject:v];
	gView->setFrame (nullptr);
	bool ok = gView->removed () == kResultTrue;
	int left = (int)gParent.subviews.count;
	gView = nullptr;
	if (left)
		logf (@"%d plugin views left in the parent after removed()", left);
	[gFill removeFromSuperview];
	gFill = nil, gParent = nil;
	gAttached = false;
	return ok && left == 0;
}

// Plugin calls run outside Rune's frame. op 1 = attach, 0 = detach.
void sp_defer (int32_t op, void* container)
{
	dispatch_async (dispatch_get_main_queue (), ^{
	  bool ok;
	  if (getenv ("SPIKE_POOL"))
	  {
		  @autoreleasepool
		  {
			  ok = op ? sp_attach (container) : sp_detach ();
		  }
	  }
	  else
		  ok = op ? sp_attach (container) : sp_detach ();
	  if (!ok)
		  logf (@"%s failed", op ? "attach" : "detach");
	});
}

// The test double asks for a size later, from its own event, as a plugin's zoom menu would.
void sp_fake_ask (int32_t w, int32_t h)
{
	dispatch_async (dispatch_get_main_queue (), ^{
	  if (gFake && gView)
		  static_cast<FakeView*> (gView.get ())->ask (w, h);
	});
}
int32_t sp_pad_keys () { return gPadKeys; }
int32_t sp_passed_up () { return gKeysPassedUp; }

//--- Queries -------------------------------------------------------------
bool sp_attached () { return gAttached; }
void sp_resize_counts (int32_t* out)
{
	out[0] = gResizeCalls, out[1] = gResizeInAttach, out[2] = gResizeRefused, out[3] = gOnSize;
	out[4] = gResizeInAttachChanged;
}
bool sp_view_size (int32_t* w, int32_t* h, bool* canResize)
{
	if (!gView)
		return false;
	ViewRect r;
	gView->getSize (&r);
	*w = r.getWidth (), *h = r.getHeight (), *canResize = gView->canResize () == kResultTrue;
	return true;
}
// Host-initiated resize: constrain first, then parent, then onSize.
bool sp_host_resize (int32_t w, int32_t h, int32_t* outW, int32_t* outH)
{
	if (!gView || gView->canResize () != kResultTrue)
		return false;
	ViewRect r (0, 0, w, h);
	gView->checkSizeConstraint (&r);
	gFill.negotiated = NSMakeSize (r.getWidth (), r.getHeight ());
	[gFill place];
	bool ok = gView->onSize (&r) == kResultTrue;
	*outW = r.getWidth (), *outH = r.getHeight ();
	if (gResized)
		gResized (*outW, *outH);
	return ok;
}
bool sp_geometry (SpGeometry* g)
{
	memset (g, 0, sizeof *g);
	if (!gFill)
		return false;
	NSView* container = gFill.superview;
	NSView* plug = gParent.subviews.firstObject;
	rectOut (container.superview.frame, g->clip);
	rectOut (container.frame, g->container);
	rectOut (gFill.frame, g->fill);
	rectOut (gParent.frame, g->parent);
	rectOut (plug.frame, g->plug);
	rectOut (gParent.visibleRect, g->visible);
	g->backing = gFill.window.backingScaleFactor;
	g->plug_views = (int32_t)gParent.subviews.count;
	g->in_window = gFill.window != nil;
	g->hidden = gFill.hiddenOrHasHiddenAncestor;
	return true;
}
static void dumpView (NSView* v, int depth, int max)
{
	logf (@"%*s%s frame=%@ layer=%s%s", depth * 2, "", object_getClassName (v),
	      NSStringFromRect (v.frame), v.layer ? object_getClassName (v.layer) : "none",
	      v.hidden ? " hidden" : "");
	if (depth < max)
		for (NSView* s in v.subviews)
			dumpView (s, depth + 1, max);
}
void sp_dump (int32_t max)
{
	if (NSWindow* w = hostWindow ())
		dumpView (w.contentView, 0, max);
}
void sp_live (int32_t* hosts, int32_t* plugViews)
{
	*hosts = (int32_t)gLiveHosts.allObjects.count;
	*plugViews = (int32_t)gLivePlugViews.allObjects.count;
}
double sp_footprint_mb ()
{
	task_vm_info_data_t info;
	mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
	task_info (mach_task_self (), TASK_VM_INFO, (task_info_t)&info, &n);
	return info.phys_footprint / 1048576.0;
}
// Control for exercise 2: what Rune does to a view added straight to its container.
void sp_stretch_control (void* containerPtr, double* out)
{
	NSView* container = (__bridge NSView*)containerPtr;
	NSView* v = [[NSView alloc] initWithFrame:NSMakeRect (0, 0, 10, 10)];
	[container addSubview:v];
	rectOut (v.frame, out);
	[v removeFromSuperview];
}
static bool insidePlug (NSView* v) { return v && gParent && [v isDescendantOf:gParent]; }
// 0 nothing, 1 plugin, 2 anything else. Point is window content, top-left origin.
int32_t sp_hit (double x, double y)
{
	NSWindow* w = hostWindow ();
	NSView* hit = [w.contentView.superview hitTest:toBase (w, x, y)];
	return !hit ? 0 : insidePlug (hit) ? 1 : 2;
}
int32_t sp_focus (char* name, int32_t cap)
{
	NSWindow* w = hostWindow ();
	NSResponder* r = w.firstResponder;
	snprintf (name, cap, "%s", r ? object_getClassName (r) : "nil");
	NSView* v = [r isKindOfClass:NSView.class] ? (NSView*)r : nil;
	if ([r isKindOfClass:NSTextView.class] && [((NSTextView*)r).delegate isKindOfClass:NSView.class])
		v = (NSView*)((NSTextView*)r).delegate; // field editor
	return insidePlug (v);
}
// Text in the focused plugin field, read through the public text input protocol.
int32_t sp_focus_text (char* out, int32_t cap)
{
	out[0] = 0;
	id r = hostWindow ().firstResponder;
	if ([r isKindOfClass:NSTextView.class])
	{
		snprintf (out, cap, "%s", ((NSTextView*)r).string.UTF8String);
		return 1;
	}
	if (![r conformsToProtocol:@protocol (NSTextInputClient)])
		return 0;
	NSRange actual;
	NSAttributedString* s = [r attributedSubstringForProposedRange:NSMakeRange (0, 200)
	                                                   actualRange:&actual];
	snprintf (out, cap, "%s", s ? s.string.UTF8String : "");
	return s != nil;
}
int32_t sp_window_number () { return (int32_t)hostWindow ().windowNumber; }
bool sp_covered () { return !(hostWindow ().occlusionState & NSWindowOcclusionStateVisible); }
int32_t sp_is_key () { return hostWindow ().isKeyWindow && NSApp.isActive; }
void sp_activate ()
{
	[NSApp activateIgnoringOtherApps:YES];
	[hostWindow () makeKeyAndOrderFront:nil];
}
void sp_place (int32_t dx, int32_t dy)
{
	NSWindow* w = hostWindow ();
	NSRect s = w.screen.visibleFrame;
	[w setFrameTopLeftPoint:NSMakePoint (s.origin.x + dx, NSMaxY (s) - dy)];
}
int32_t sp_displays (char* out, int32_t cap)
{
	NSMutableArray* a = [NSMutableArray array];
	for (NSScreen* s in NSScreen.screens)
		[a addObject:[NSString stringWithFormat:@"%.0fx%.0f@%.0fx", s.frame.size.width,
		                                        s.frame.size.height, s.backingScaleFactor]];
	snprintf (out, cap, "%s", [a componentsJoinedByString:@", "].UTF8String);
	return (int32_t)NSScreen.screens.count;
}

//--- Input ---------------------------------------------------------------
// Posted, not called: AppKit delivers them through its normal event loop, outside Rune's frame.
void sp_mouse (int32_t type, double x, double y, int32_t clicks)
{
	NSWindow* w = hostWindow ();
	NSEvent* e = [NSEvent mouseEventWithType:(NSEventType)type
	                                location:toBase (w, x, y)
	                           modifierFlags:0
	                               timestamp:NSProcessInfo.processInfo.systemUptime
	                            windowNumber:w.windowNumber
	                                 context:nil
	                             eventNumber:0
	                              clickCount:clicks
	                                pressure:type == NSEventTypeLeftMouseUp ? 0 : 1];
	// A real mouse event also says how far the mouse moved.
	static double lx, ly;
	if (type == NSEventTypeLeftMouseDragged || type == NSEventTypeMouseMoved)
	{
		CGEventRef c = CGEventCreateCopy (e.CGEvent);
		CGEventSetIntegerValueField (c, kCGMouseEventDeltaX, (int64_t)(round (x) - round (lx)));
		CGEventSetIntegerValueField (c, kCGMouseEventDeltaY, (int64_t)(round (y) - round (ly)));
		e = [NSEvent eventWithCGEvent:c];
		CFRelease (c);
	}
	lx = x, ly = y;
	[NSApp postEvent:e atStart:NO];
}
void sp_key (const char* chars, uint16_t code, uint32_t flags)
{
	NSWindow* w = hostWindow ();
	NSString* s = [NSString stringWithUTF8String:chars];
	for (NSEventType t : {NSEventTypeKeyDown, NSEventTypeKeyUp})
		[NSApp postEvent:[NSEvent keyEventWithType:t
		                                  location:NSZeroPoint
		                             modifierFlags:flags
		                                 timestamp:NSProcessInfo.processInfo.systemUptime
		                              windowNumber:w.windowNumber
		                                   context:nil
		                                characters:s
		               charactersIgnoringModifiers:s
		                                 isARepeat:NO
		                                   keyCode:code]
		         atStart:NO];
}
int32_t sp_plug_key_down (uint16_t ch, int16_t code, int16_t mods)
{
	return gView ? gView->onKeyDown (ch, code, mods) : kNotInitialized;
}
void sp_wheel (double x, double y, int32_t dy)
{
	NSWindow* w = hostWindow ();
	NSPoint base = toBase (w, x, y), screen = [w convertPointToScreen:base];
	CGEventRef cg = CGEventCreateScrollWheelEvent (nullptr, kCGScrollEventUnitPixel, 1, dy);
	CGEventSetLocation (cg, CGPointMake (screen.x, NSMaxY (NSScreen.screens[0].frame) - screen.y));
	// Without these the NSEvent belongs to no window and Rune would place it off the rack.
	CGEventSetIntegerValueField (cg, kCGMouseEventWindowUnderMousePointer, w.windowNumber);
	CGEventSetIntegerValueField (cg, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent, w.windowNumber);
	// Undocumented, test input only: gives the NSEvent its window and position in it.
	CGEventSetIntegerValueField (cg, (CGEventField)51, w.windowNumber);
	CGEventSetWindowLocation (cg, CGPointMake (base.x, w.frame.size.height - base.y));
	NSEvent* e = [NSEvent eventWithCGEvent:cg];
	CFRelease (cg);
	if (e.window != w || fabs (e.locationInWindow.x - base.x) > 1 || fabs (e.locationInWindow.y - base.y) > 1)
		logf (@"wheel event is misplaced: window %ld at %@", (long)e.windowNumber, NSStringFromPoint (e.locationInWindow));
	dispatch_async (dispatch_get_main_queue (), ^{ [w sendEvent:e]; });
}

//--- Survey: the same host path in a plain hidden NSWindow, no Rune -------
// An empty event. AppKit drains its outer autorelease pool when an event arrives, not when idle.
void sp_nudge ()
{
	[NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0
	                                   timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0]
	         atStart:NO];
}

// cycles > 0 repeats attach and detach in a visible window: the no-Rune control for exercise 4.
int32_t sp_probe (const char* path, int32_t cycles)
{
	@autoreleasepool
	{
		[NSApplication sharedApplication];
		[NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
		if (!sp_load (path))
			return 2;
		NSWindow* w = [[NSWindow alloc] initWithContentRect:NSMakeRect (0, 0, 1600, 1100)
		                                          styleMask:NSWindowStyleMaskTitled
		                                            backing:NSBackingStoreBuffered
		                                              defer:NO];
		w.releasedWhenClosed = NO;
		w.contentView.wantsLayer = YES; // Rune's slot is layer-backed too
		if (cycles)
			[w orderFrontRegardless];
		double on = getenv ("SPIKE_ON") ? atof (getenv ("SPIKE_ON")) : 0.06;
		if (cycles && getenv ("SPIKE_NSAPP"))
		{
			// Same loop, driven by [NSApp run] and main queue blocks, which is how Rune drives it.
			__block int i = 0;
			__block void (^step) (void);
			step = ^{
			  if (i % 10 == 5)
				  logf (@"PROBE after %d cycles footprint %.0f MB", i - 5, sp_footprint_mb ());
			  if (i++ == cycles + 5)
				  exit (0);
			  if (getenv ("SPIKE_EVENT"))
				  sp_nudge ();
			  sp_attach ((__bridge void*)w.contentView);
			  dispatch_after (dispatch_time (DISPATCH_TIME_NOW, on * NSEC_PER_SEC), dispatch_get_main_queue (), ^{
				sp_detach ();
				dispatch_after (dispatch_time (DISPATCH_TIME_NOW, 0.03 * NSEC_PER_SEC), dispatch_get_main_queue (), step);
			  });
			};
			dispatch_async (dispatch_get_main_queue (), step);
			[NSApp run];
		}
		for (int i = 0; i < cycles + 5; i++)
		{
			@autoreleasepool
			{
				if (i % 10 == 5)
					logf (@"PROBE after %d cycles footprint %.0f MB", i - 5, sp_footprint_mb ());
				sp_attach ((__bridge void*)w.contentView);
				[NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:on]];
				sp_detach ();
				[NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
			}
		}
		if (cycles)
		{
			[NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.5]];
			int32_t hosts, views;
			sp_live (&hosts, &views);
			logf (@"PROBE after %d cycles footprint %.0f MB, live host views %d, live plugin views %d", cycles, sp_footprint_mb (), hosts, views);
		}
		if (!sp_attach ((__bridge void*)w.contentView))
			return 3;
		int32_t pw = 0, ph = 0, n[5];
		bool can;
		sp_view_size (&pw, &ph, &can);
		sp_resize_counts (n);
		NSString* cls = gParent.subviews.count ? @(object_getClassName (gParent.subviews[0])) : @"-";
		logf (@"PROBE size=%dx%d canResize=%d resizeInAttach=%d onSizeInAttach=%d views=%d class=%@",
		      pw, ph, can, n[1], n[3], (int)gParent.subviews.count, cls);
		[NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.5]];
		sp_resize_counts (n);
		logf (@"PROBE after 1.5 s resizeCalls=%d", n[0]);
		dumpView (gParent, 0, 3);
		bool ok = sp_detach ();
		[NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.3]];
		logf (@"PROBE detach=%d resizeInAttachChanged=%d", ok, n[4]);
		sp_unload ();
		return 0;
	}
}
}
