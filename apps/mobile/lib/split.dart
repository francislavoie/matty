import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'transitions.dart';

/// Whether there is room for a list and a conversation beside each other: on a
/// tablet, unless it gives the app a small part of its screen.
bool _fits(BuildContext context) {
  final size = MediaQuery.sizeOf(context);
  return size.shortestSide >= 600 && size.width >= 700;
}

/// The part of the screen for conversations, while it shows two.
class Pane(final MattyCore _core) {
  final _navigator = GlobalKey<NavigatorState>();
  _BesideRoute? _route;

  /// The channel that was opened here last.
  final open = ValueNotifier('');

  NavigatorState? get navigator => _navigator.currentState;

  /// Whether the list opened this here, also when another screen is over it.
  bool has(Place place) => (_route?.isActive ?? false) && _route!.place == place;

  /// Goes back to what the list opened here.
  void back() => navigator?.popUntil((route) => route is _BesideRoute || route.isFirst);

  /// Closes [channel], which the user is no longer in.
  void leave(ChannelRow channel) {
    if (open.value != channel.id) return;
    open.value = '';
    navigator?.popUntil((route) => route.isFirst);
  }

  /// Shows a conversation in place of the one that was here.
  void show(Place place, WidgetBuilder builder) {
    final route = _route = _BesideRoute(place, builder: builder);
    open.value = place.channel;
    navigator?.pushAndRemoveUntil(route, (route) => route.isFirst);
  }

  /// Android's back closes what is over the conversation, then what is over
  /// the list, and goes Home before it leaves the app.
  void _goBack(NavigatorState? list) {
    final over = navigator?.canPop() ?? false;
    // A change to a message is given up before anything closes.
    if (over && (!(_route?.isCurrent ?? false) || _route!.popDisposition == .doNotPop)) {
      navigator!.maybePop();
    } else if (list?.canPop() ?? false) {
      list!.maybePop();
    } else if (_core.tab != 0) {
      _core.showTab(0);
    } else {
      SystemNavigator.pop();
    }
  }
}

/// A conversation opened from the list beside it. There is nothing to go back
/// to, and it takes the place of the last one at once.
class _BesideRoute(final Place place, {required super.builder}) extends MaterialPageRoute<void> {
  @override
  Duration get transitionDuration => Duration.zero;

  @override
  Duration get reverseTransitionDuration => Duration.zero;

  @override
  bool get popGestureEnabled => false;

  @override
  bool get impliesAppBarDismissal => false;
}

/// On a tablet, [child] on the left with the screens it opens, and
/// conversations on the right. On a phone, only [child].
class const SideBySide({super.key, required final Widget child}) extends StatefulWidget {
  @override
  State<SideBySide> createState() => _SideBySideState();
}

class _SideBySideState extends State<SideBySide> {
  late final MattyCore _core = Core.read(context);
  final _list = GlobalKey<NavigatorState>();

  /// Keeps the tabs as they are when the room changes.
  final _child = GlobalKey();
  Pane? _pane;
  bool? _wide;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final wide = _fits(context);
    if (wide == _wide) return;
    final first = _wide == null;
    _wide = wide;
    _core.pane = _pane = wide ? Pane(_core) : null;
    if (!first) _move();
  }

  /// Opens the same conversation where it goes now.
  void _move() {
    final place = _core.places.value.lastOrNull;
    if (place == null) return;
    final channel = _core.messages
        .followedBy(_core.sections.expand((section) => section.channels))
        .where((row) => row.id == place.channel)
        .firstOrNull;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      Navigator.popUntil(context, (route) => route.isFirst);
      // The one before closes first, and leaves its draft.
      await WidgetsBinding.instance.endOfFrame;
      if (mounted && channel != null) {
        // A thread opens as the thread it was.
        await openConversation(context, channel, rootId: place.root);
      }
    });
  }

  @override
  void dispose() {
    if (_core.pane == _pane) _core.pane = null;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final child = KeyedSubtree(key: _child, child: widget.child);
    final pane = _pane;
    if (pane == null) return child;
    final media = MediaQuery.of(context);
    // Off the scale: as wide as a phone, so that every screen fits in it.
    final list = (media.size.width * .4).clamp(320.0, 375.0);
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) pane._goBack(_list.currentState);
      },
      child: Row(
        children: [
          SizedBox(
            width: list,
            child: MediaQuery(
              data: media
                  .removePadding(removeRight: true)
                  .copyWith(size: Size(list, media.size.height)),
              // What it says shows on its own side.
              child: ScaffoldMessenger(child: _Screens(_list, child, _core)),
            ),
          ),
          VerticalDivider(width: 1, color: ColorScheme.of(context).outlineVariant),
          Expanded(
            child: MediaQuery(
              data: media
                  .removePadding(removeLeft: true)
                  .copyWith(size: Size(media.size.width - list - 1, media.size.height)),
              child: _Screens(pane._navigator, const _Nothing(), _core),
            ),
          ),
        ],
      ),
    );
  }
}

/// Screens over each other on one side.
class const _Screens(
  final GlobalKey<NavigatorState> navigator,
  final Widget first,
  final MattyCore core,
) extends StatefulWidget {
  @override
  State<_Screens> createState() => _ScreensState();
}

class _ScreensState extends State<_Screens> {
  late final _transitions = Transitions(widget.core);

  /// A route hides what was drawn before it from a screen reader, which would
  /// be the other side as well.
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    child: ClipRect(
      child: Navigator(
        key: widget.navigator,
        observers: [_transitions],
        onGenerateRoute: (_) => MaterialPageRoute<void>(builder: (_) => widget.first),
      ),
    ),
  );
}

/// Before a conversation is open.
class const _Nothing() extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      const Scaffold(body: Center(child: EmptyNote('Pick a conversation to read it here.')));
}

/// Marks the row of the conversation that is open beside the list.
class const OpenBeside(final ChannelRow channel, {super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final pane = Core.read(context).pane;
    if (pane == null) return child;
    return ValueListenableBuilder(
      valueListenable: pane.open,
      builder: (context, id, child) {
        final open = id == channel.id;
        return Semantics(
          selected: open,
          child: Ink(color: open ? ColorScheme.of(context).surfaceContainer : null, child: child),
        );
      },
      child: child,
    );
  }
}
