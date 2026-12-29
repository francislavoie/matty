// Runs Matty so that `take` can go through it and read what is on screen.
//
// `take --install` copies this next to main.dart for one build and takes it
// away again. It is never part of the app. On Linux it says it is a phone, or a
// tablet when WIN is a window size. SHOTS is the port it answers on, and with
// LOCKED nobody can unlock it.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'main.dart' as app;
import 'sharing.dart';
import 'src/rust/frb_generated.dart';

late final MattyCore _core;
final _whole = GlobalKey();

/// How much the keyboard takes on Linux, which has none: what the iPhone's do.
final _keyboard = ValueNotifier<double>(0);

void _followFocus() {
  final at = FocusManager.instance.primaryFocus?.context;
  final field = at?.findAncestorStateOfType<EditableTextState>();
  _keyboard.value = field == null || field.widget.readOnly
      ? 0
      : field.widget.obscureText
      ? 301
      : field.widget.keyboardType == TextInputType.number
      ? 302
      : 328;
}

Future<void> main() async {
  LucideIcons.forceCompileTimeTreeShaking();
  Platform.isLinux ? _Phone() : WidgetsFlutterBinding.ensureInitialized();
  final environment = Platform.environment;
  if (Platform.isLinux) {
    debugDefaultTargetPlatformOverride = environment['LOOK'] == 'android' ? .android : .iOS;
  }
  await RustLib.init();
  final core = _core = MattyCore()..start();
  // What a phone's or a tablet's own bars take.
  final bars = !Platform.isLinux
      ? null
      : environment['WIN'] == null
      ? const EdgeInsets.only(top: 62, bottom: 34)
      : const EdgeInsets.only(top: 24, bottom: 20);
  if (Platform.isLinux) FocusManager.instance.addListener(_followFocus);
  runApp(
    ValueListenableBuilder(
      valueListenable: _keyboard,
      builder: (context, keyboard, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(
          padding: keyboard > 0 ? bars?.copyWith(bottom: 0) : bars,
          viewPadding: bars,
          viewInsets: keyboard > 0 ? .only(bottom: keyboard) : null,
        ),
        child: child!,
      ),
      child: RepaintBoundary(
        key: _whole,
        child: Core(core: core, child: const app.MattyApp()),
      ),
    ),
  );
  final server = await HttpServer.bind(
    InternetAddress.loopbackIPv4,
    int.parse(environment['SHOTS'] ?? '9099'),
  );
  await for (final r in server) {
    String out;
    try {
      out = await _do(r.uri.path, r.uri.queryParameters);
    } catch (e) {
      out = 'ERR $e';
    }
    r.response
      ..headers.contentType = ContentType('text', 'plain', charset: 'utf-8')
      ..write(out);
    await r.response.close();
  }
}

/// Answers on Linux what Matty asks of the phone itself: only to unlock it.
class _Phone extends WidgetsFlutterBinding {
  @override
  BinaryMessenger createBinaryMessenger() => _Answers(super.createBinaryMessenger());
}

class _Answers(final BinaryMessenger _rest) implements BinaryMessenger {
  static const _codec = StandardMethodCodec();

  @override
  Future<ByteData?>? send(String channel, ByteData? message) async {
    if (!channel.startsWith('matty/')) return _rest.send(channel, message);
    return _codec.encodeSuccessEnvelope(switch (_codec.decodeMethodCall(message).method) {
      'unlock' => Platform.environment['LOCKED'] == null ? 'open' : 'canceled',
      'biometry' => 'face',
      _ => null,
    });
  }

  @override
  void setMessageHandler(String channel, MessageHandler? handler) =>
      _rest.setMessageHandler(channel, handler);

  @override
  Future<void> handlePlatformMessage(
    String channel,
    ByteData? data,
    ui.PlatformMessageResponseCallback? callback,
  ) => throw UnimplementedError();
}

typedef Hit = ({Element e, String s, Rect r});

List<Hit> _all() {
  final found = <Hit>[];
  void visit(Element e) {
    final w = e.widget;
    String? s;
    if (w is RichText) s = w.text.toPlainText(includePlaceholders: false);
    if (w is EditableText) s = '[field] ${w.controller.text}';
    if (w.runtimeType.toString() == 'Tooltip') s = '~${(w as dynamic).message}';
    if (w is Semantics && w.properties.label != null) s = '~${w.properties.label}';
    if (s != null && s.trim().isNotEmpty) {
      final o = e.findRenderObject();
      if (o is RenderBox && o.attached && o.hasSize) {
        found.add((e: e, s: s, r: o.localToGlobal(Offset.zero) & o.size));
      }
    }
    e.debugVisitOnstageChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.debugVisitOnstageChildren(visit);
  return found;
}

bool _reach(Hit h) {
  final v = WidgetsBinding.instance.platformDispatcher.views.first;
  final res = HitTestResult();
  WidgetsBinding.instance.hitTestInView(res, h.r.center, v.viewId);
  final o = h.e.findRenderObject();
  for (final x in res.path) {
    var t = x.target;
    if (t is RenderObject) {
      RenderObject? p = t;
      while (p != null) {
        if (p == o) return true;
        p = p.parent;
      }
    }
  }
  return false;
}

int _pointer = 900;
Future<void> _press(Offset at, int ms) async {
  final id = _pointer++;
  final v = WidgetsBinding.instance.platformDispatcher.views.first.viewId;
  GestureBinding.instance.handlePointerEvent(
    PointerDownEvent(viewId: v, pointer: id, position: at),
  );
  await Future<void>.delayed(Duration(milliseconds: ms));
  GestureBinding.instance.handlePointerEvent(PointerUpEvent(viewId: v, pointer: id, position: at));
}

Future<String> _do(String path, Map<String, String> q) async {
  switch (path) {
    case '/theme':
      _core.setAppearance(q['t'] == 'dark' ? .dark : .light);
      return 'ok';
    case '/png':
      final at = _whole.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = await at.toImage(pixelRatio: 2);
      final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
      await File(q['to']!).writeAsBytes(bytes!.buffer.asUint8List());
      return 'ok ${image.width}x${image.height}';
    case '/export':
      // Colors fade when the theme changes: not a frame from halfway.
      for (var i = 0; i < 30 && WidgetsBinding.instance.transientCallbackCount > 0; i++) {
        await Future<void>.delayed(const .new(milliseconds: 50));
      }
      return _export();
    case '/dump':
      return _all()
          .map((h) => '${h.r.left.round()},${h.r.top.round()} ${h.s.replaceAll('\n', ' ')}')
          .join('\n');
    case '/tap' || '/hold':
      if (q['x'] != null) {
        await _press(
          Offset(double.parse(q['x']!), double.parse(q['y']!)),
          path == '/hold' ? 800 : 40,
        );
        return 'ok';
      }
      final t = q['t']!;
      bool same(Hit h) => h.s == t || h.s == '~$t' || (q['part'] == '1' && h.s.contains(t));
      var hits = _all().where(same).toList();
      if (hits.isEmpty) return 'ERR none: $t';
      var ok = hits.where(_reach).toList();
      if (ok.isEmpty) {
        await Scrollable.ensureVisible(hits.last.e, alignment: .5);
        await Future<void>.delayed(const Duration(milliseconds: 200));
        hits = _all().where(same).toList();
        ok = hits.where(_reach).toList();
      }
      if (ok.isEmpty) return 'ERR covered: $t';
      final n = int.parse(q['n'] ?? '0');
      await _press(ok[n < 0 ? ok.length + n : n].r.center, path == '/hold' ? 800 : 40);
      return 'ok';
    case '/drag':
      // A finger from x, y that moves by dx, dy. With `keep` it stays down.
      var at = Offset(double.parse(q['x']!), double.parse(q['y']!));
      final by = Offset(double.parse(q['dx'] ?? '0'), double.parse(q['dy'] ?? '0')) / 20;
      const finger = 77;
      final view = WidgetsBinding.instance.platformDispatcher.views.first.viewId;
      void send(PointerEvent event) => GestureBinding.instance.handlePointerEvent(event);
      send(PointerDownEvent(viewId: view, pointer: finger, position: at));
      for (var step = 0; step < 20; step++) {
        await Future<void>.delayed(const Duration(milliseconds: 16));
        at += by;
        send(PointerMoveEvent(viewId: view, pointer: finger, position: at, delta: by));
      }
      if (q['keep'] != null)
        await Future<void>.delayed(Duration(milliseconds: int.parse(q['keep']!)));
      send(PointerUpEvent(viewId: view, pointer: finger, position: at));
      return 'ok';
    case '/focus':
      final f = _all().where((h) => h.s.startsWith('[field]') && _reach(h)).toList();
      if (f.isEmpty) return 'ERR no field';
      (f[int.parse(q['n'] ?? '0')].e.widget as EditableText).focusNode.requestFocus();
      return 'ok ${f.length}';
    case '/type':
      final f = _all().where((h) => h.s.startsWith('[field]') && _reach(h)).toList();
      final s = (f[int.parse(q['n'] ?? '0')].e as StatefulElement).state as EditableTextState;
      s.widget.focusNode.requestFocus();
      await Future<void>.delayed(const Duration(milliseconds: 100));
      s.userUpdateTextEditingValue(
        TextEditingValue(
          text: q['t']!,
          selection: .collapsed(offset: q['t']!.length),
        ),
        SelectionChangedCause.keyboard,
      );
      return 'ok';
    case '/unfocus':
      FocusManager.instance.primaryFocus?.unfocus();
      return 'ok';
    case '/pop':
      // ignore: invalid_use_of_protected_member
      return '${await WidgetsBinding.instance.handlePopRoute()}';
    case '/back' || '/home' || '/share':
      NavigatorState? nav;
      void visit(Element e) {
        if (nav != null) return;
        if (e is StatefulElement && e.state is NavigatorState) {
          nav = e.state as NavigatorState;
          return;
        }
        e.visitChildren(visit);
      }
      WidgetsBinding.instance.rootElement!.visitChildren(visit);
      if (path == '/share') {
        nav!.push(
          MaterialPageRoute<void>(
            builder: (_) => ShareScreen(Future.value((text: q['t']!, files: <Never>[], unread: 0))),
          ),
        );
        return 'ok';
      }
      if (path == '/home') {
        nav!.popUntil((r) => r.isFirst);
      } else {
        nav!.canPop() ? nav!.pop() : null;
      }
      return 'ok';
    case '/scroll':
      final dy = double.parse(q['dy']!);
      final v = WidgetsBinding.instance.platformDispatcher.views.first;
      final size = v.physicalSize / v.devicePixelRatio;
      GestureBinding.instance.handlePointerEvent(
        PointerScrollEvent(
          viewId: v.viewId,
          position: Offset(size.width / 2, size.height * double.parse(q['at'] ?? '.5')),
          scrollDelta: Offset(0, dy),
        ),
      );
      return 'ok';
  }
  return 'ERR path ${jsonEncode(q)}';
}

// What is on screen, as data for `artboard`.
final Map<String, List<int>> _pics = {};
String _hex(Color c) => '#${c.toARGB32().toRadixString(16).padLeft(8, '0')}';
Map<String, Object?>? _side(BorderSide s) =>
    s.style == BorderStyle.none || s.width == 0 ? null : {'c': _hex(s.color), 'w': s.width};
Object? _radius(BorderRadiusGeometry? g) {
  if (g == null) return null;
  final b = g.resolve(TextDirection.ltr);
  return [b.topLeft.x, b.topRight.x, b.bottomRight.x, b.bottomLeft.x];
}

Map<String, Object?> _shape(ShapeBorder? s) => switch (s) {
  CircleBorder() => {'round': 'circle', 'side': _side(s.side)},
  StadiumBorder() => {'round': 'pill', 'side': _side(s.side)},
  RoundedRectangleBorder() => {'radius': _radius(s.borderRadius), 'side': _side(s.side)},
  RoundedSuperellipseBorder() => {'radius': _radius(s.borderRadius), 'side': _side(s.side)},
  Border() => {
    'border': [_side(s.top), _side(s.right), _side(s.bottom), _side(s.left)],
  },
  InputBorder() => {
    'radius': s is OutlineInputBorder ? _radius(s.borderRadius) : null,
    'side': _side(s.borderSide),
  },
  null => {},
  _ => {'shape': '$s'},
};
Map<String, Object?> _deco(Decoration d) {
  if (d is BoxDecoration) {
    return {
      if (d.color != null) 'bg': _hex(d.color!),
      if (d.border case final Border b)
        'border': [_side(b.top), _side(b.right), _side(b.bottom), _side(b.left)],
      if (d.borderRadius != null) 'radius': _radius(d.borderRadius),
      if (d.shape == BoxShape.circle) 'round': 'circle',
      if (d.gradient case LinearGradient(:final end, :final colors, :final stops))
        'gradient': {
          'to': '$end',
          'stops': [
            for (final (i, c) in colors.indexed)
              {'c': _hex(c), 'at': stops?[i] ?? i / (colors.length - 1)},
          ],
        }
      else if (d.gradient != null)
        'gradient': {'to': '${d.gradient}'},
      if (d.boxShadow != null)
        'shadow': [
          for (final s in d.boxShadow!)
            [_hex(s.color), s.offset.dx, s.offset.dy, s.blurRadius, s.spreadRadius],
        ],
      if (d.image != null) 'image': '${d.image!.image}',
    };
  }
  if (d is ShapeDecoration) {
    return {
      if (d.color != null) 'bg': _hex(d.color!),
      ..._shape(d.shape),
      if (d.shadows != null)
        'shadow': [
          for (final s in d.shadows!)
            [_hex(s.color), s.offset.dx, s.offset.dy, s.blurRadius, s.spreadRadius],
        ],
    };
  }
  return {'deco': '$d'};
}

Map<String, Object?> _style(TextStyle? s) => {
  'c': s?.color == null ? null : _hex(s!.color!),
  's': s?.fontSize,
  'w': s?.fontWeight?.value,
  'h': s?.height,
  'l': s?.letterSpacing,
  'f': s?.fontFamily,
  'fp': s?.fontFamilyFallback,
  if (s?.fontStyle == FontStyle.italic) 'i': true,
  if (s?.backgroundColor != null) 'bg': _hex(s!.backgroundColor!),
  if (s?.decoration != null && s!.decoration != TextDecoration.none) 'd': '${s.decoration}',
};
List<Map<String, Object?>> _spans(InlineSpan root) {
  final out = <Map<String, Object?>>[];
  void go(InlineSpan s, TextStyle? up) {
    final st = up == null ? s.style : up.merge(s.style);
    if (s is TextSpan) {
      if (s.text != null && s.text!.isNotEmpty) out.add({'x': s.text, ..._style(st)});
      for (final c in s.children ?? const <InlineSpan>[]) {
        go(c, st);
      }
    } else {
      out.add({'widget': true});
    }
  }

  go(root, null);
  return out;
}

final List<Future<void>> _wait = [];
Map<String, Object?> _own(RenderObject o, Widget w) {
  final d = o as dynamic;
  final type = o.runtimeType.toString();
  final m = <String, Object?>{};
  switch (o) {
    case RenderParagraph():
      final lines = <double>{};
      final n = o.text.toPlainText().length;
      for (final b in o.getBoxesForSelection(TextSelection(baseOffset: 0, extentOffset: n))) {
        lines.add(b.bottom.roundToDouble());
      }
      m.addAll({
        't': 'text',
        'spans': _spans(o.text),
        'align': o.textAlign.name,
        'max': o.maxLines,
        'over': o.overflow.name,
        'cut': o.didExceedMaxLines,
        'lines': lines.length,
        'tw': o.textSize.width,
        'nat': o.getMaxIntrinsicWidth(double.infinity),
        'scale': o.textScaler.scale(1),
        'wrap': o.softWrap,
        if (o.strutStyle != null) 'strut': o.strutStyle!.height,
      });
    case RenderEditable():
      m.addAll({
        't': 'edit',
        'spans': o.text == null ? [] : _spans(o.text!),
        'cursor': _hex(o.cursorColor ?? const Color(0xff000000)),
        'focus': o.hasFocus,
        'obscure': o.obscureText,
        'multi': o.maxLines != 1,
      });
      if (o.hasFocus && o.selection != null && o.text?.style?.color?.a != 0) {
        final c = o.getLocalRectForCaret(o.selection!.extent);
        m['caret'] = [c.left, c.top, c.width, c.height];
      }
    case RenderImage():
      final img = o.image;
      if (img != null) {
        final key = 'img${img.hashCode}';
        m.addAll({
          't': 'img',
          'src': key,
          'fit': o.fit?.name,
          'iw': img.width,
          'ih': img.height,
          if (o.color != null) 'tint': _hex(o.color!),
        });
        if (!_pics.containsKey(key)) {
          _pics[key] = const [];
          _wait.add(
            img
                .toByteData(format: ui.ImageByteFormat.png)
                .then((b) => _pics[key] = b!.buffer.asUint8List()),
          );
        }
      }
    case RenderDecoratedBox():
      m.addAll({
        't': 'box',
        ..._deco(o.decoration),
        if (o.position == DecorationPosition.foreground) 'fore': true,
      });
    case RenderPhysicalModel():
      m.addAll({
        't': 'box',
        'bg': _hex(o.color),
        'radius': _radius(o.borderRadius),
        if (o.shape == BoxShape.circle) 'round': 'circle',
        'elev': o.elevation,
        'clip': o.clipBehavior != Clip.none,
      });
    case RenderPhysicalShape():
      final c = o.clipper;
      m.addAll({
        't': 'box',
        'bg': _hex(o.color),
        'elev': o.elevation,
        'clip': o.clipBehavior != Clip.none,
        if (c is ShapeBorderClipper) ..._shape(c.shape),
      });
    case RenderClipRRect():
      m.addAll({'t': 'clip', 'radius': _radius(o.borderRadius)});
    case RenderClipRSuperellipse():
      m.addAll({'t': 'clip', 'radius': _radius(o.borderRadius)});
    case RenderClipOval():
      m.addAll({'t': 'clip', 'round': 'circle'});
    case RenderClipPath():
      final c = o.clipper;
      m.addAll({'t': 'clip', if (c is ShapeBorderClipper) ..._shape(c.shape)});
    case RenderClipRect():
      m['t'] = 'clip';
    case RenderViewportBase():
      m.addAll({'t': 'clip', 'scroll': true});
    case RenderFlex():
      m.addAll({
        't': 'flex',
        'dir': o.direction == Axis.horizontal ? 'row' : 'column',
        'main': o.mainAxisAlignment.name,
        'cross': o.crossAxisAlignment.name,
        'gap': o.spacing,
      });
    case RenderWrap():
      m.addAll({'t': 'wrap', 'gap': o.spacing, 'run': o.runSpacing});
    case RenderOpacity():
      if (o.opacity < 1) m.addAll({'t': 'fade', 'o': o.opacity});
    case RenderAnimatedOpacity():
      if (o.opacity.value < 1) m.addAll({'t': 'fade', 'o': o.opacity.value});
    case RenderCustomPaint():
      final p = o.painter ?? o.foregroundPainter;
      if (p != null) {
        m.addAll({'t': 'paint', 'painter': '${p.runtimeType}'});
        final pd = p as dynamic;
        try {
          m.addAll({..._shape(pd.border as ShapeBorder)});
        } catch (_) {}
        try {
          final b = pd.border.evaluate(pd.borderAnimation) as ShapeBorder;
          m.addAll(_shape(b));
          m['bg'] = _hex(pd.blendedColor as Color);
        } catch (_) {}
        try {
          m['value'] = '${pd.position.value}';
        } catch (_) {}
        try {
          m['text'] = pd.text as String;
        } catch (_) {}
        try {
          m['color'] = _hex(pd.color as Color);
        } catch (_) {}
        try {
          m['pv'] = '${pd.value}';
        } catch (_) {}
      }
    default:
      if (type == '_RenderColoredBox') m.addAll({'t': 'box', 'bg': _hex(d.color as Color)});
      if (type == '_RenderInkFeatures') {
        try {
          final c = d.color;
          if (c is Color) m.addAll({'t': 'ink', 'bg': _hex(c)});
        } catch (_) {}
      }
  }
  if (m['t'] == null && w is! RichText) {
    final k = w.runtimeType.toString();
    if (k.contains('Switch') || k.contains('Slider') || k.contains('Progress'))
      m.addAll({'t': 'other', 'kind': k});
  }
  return m;
}

List<Object?> _tree(Element e) {
  final kids = <Object?>[];
  final w = e.widget;
  if (w is Offstage && w.offstage) return kids;
  if (w is Visibility && !w.visible) return kids;
  e.debugVisitOnstageChildren((c) => kids.addAll(_tree(c)));
  final k = w.runtimeType.toString();
  if (e is! RenderObjectElement) {
    // Names worth keeping: the app's own widgets, and the parts of Flutter a designer knows.
    final o = e.findRenderObject();
    if (w is Ink && w.decoration != null && o is RenderBox && o.hasSize) {
      final r = MatrixUtils.transformRect(o.getTransformTo(null), Offset.zero & o.size);
      return [
        <String, Object?>{
          't': 'box',
          ..._deco(w.decoration!),
          'r': [r.left, r.top, r.width, r.height],
          'k': kids,
        },
      ];
    }
    final app = !k.startsWith('_') && debugIsWidgetLocalCreation(w);
    if ((app ||
            k.contains('EditableText') ||
            const {
              'AppBar',
              'ListTile',
              'NavigationBar',
              'Switch',
              'BottomSheet',
              'AlertDialog',
              'TextField',
              'FilledButton',
              'IconButton',
              'TextButton',
              'OutlinedButton',
              'Tooltip',
              'EditableText',
              'Checkbox',
              'CircularProgressIndicator',
            }.contains(k)) &&
        kids.isNotEmpty &&
        o is RenderBox &&
        o.hasSize) {
      final r = MatrixUtils.transformRect(o.getTransformTo(null), Offset.zero & o.size);
      return [
        <String, Object?>{
          't': 'name',
          'n': k,
          if (kids.length == 1 && kids.first is Map) ...{
            'grow': (kids.first as Map)['grow'],
            'gax': (kids.first as Map)['gax'],
          },
          'r': [r.left, r.top, r.width, r.height],
          if (w is Switch) 'on': w.value,
          if (w is Checkbox) 'on': w.value ?? false,
          if (w is Tooltip) 'tip': w.message,
          if (w is EditableText) ...{
            'kbt': w.keyboardType.toJson()['name'],
            'action': w.textInputAction?.name,
            'caps': w.textCapitalization.name,
            'suggest': w.enableSuggestions && !w.obscureText,
          },
          'k': kids,
        },
      ];
    }
    return kids;
  }
  final o = e.renderObject;
  if (o is RenderOpacity && o.opacity == 0 || o is RenderAnimatedOpacity && o.opacity.value == 0)
    return const [];
  if (!o.attached) return const [];
  final m = _own(o, w);
  final pd = o.parentData;
  final grow = pd is FlexParentData && (pd.flex ?? 0) > 0
      ? (pd.fit == FlexFit.tight ? 'tight' : 'loose')
      : null;
  final gax = grow == null
      ? null
      : (o.parent as RenderFlex).direction == Axis.horizontal
      ? 'x'
      : 'y';
  if (m['t'] == null) {
    if (grow != null) {
      for (final k in kids) {
        if (k is Map && k['grow'] == null) {
          k['grow'] = grow;
          k['gax'] = gax;
        }
      }
    }
    return kids;
  }
  if (grow != null) m.addAll({'grow': grow, 'gax': gax});
  if (o is RenderBox && o.hasSize) {
    final r = MatrixUtils.transformRect(o.getTransformTo(null), Offset.zero & o.size);
    m['r'] = [r.left, r.top, r.width, r.height];
  }
  m['k'] = kids;
  return [m];
}

Future<String> _export() async {
  final kids = <Object?>[];
  WidgetsBinding.instance.rootElement!.debugVisitOnstageChildren((c) => kids.addAll(_tree(c)));
  await Future.wait(_wait);
  _wait.clear();
  final used = <String>{};
  void find(Object? n) {
    if (n is Map) {
      if (n['src'] case final String s) used.add(s);
      (n['k'] as List?)?.forEach(find);
    }
  }

  kids.forEach(find);
  final v = WidgetsBinding.instance.platformDispatcher.views.first;
  return jsonEncode({
    'kb': _keyboard.value > 0 ? _keyboard.value : v.viewInsets.bottom / v.devicePixelRatio,
    'tree': kids,
    'pics': {for (final u in used) u: base64Encode(_pics[u]!)},
  });
}
