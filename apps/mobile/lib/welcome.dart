import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// Matty's mark, the two arches of `packaging/icons`.
class const MattyMark({super.key, required final double width}) extends StatelessWidget {
  static double heightOf(double width) => width * 44 / 68;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: CustomPaint(
      size: Size(width, heightOf(width)),
      painter: _MarkPainter(dark: Theme.brightnessOf(context) == .dark),
    ),
  );
}

class _MarkPainter({required final bool dark}) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 68);
    Path arch(double left) => Path()
      ..addRRect(
        RRect.fromLTRBAndCorners(
          left,
          0,
          left + 44,
          44,
          topLeft: const .circular(22),
          topRight: const .circular(22),
        ),
      );
    final (first, second) = (arch(0), arch(24));
    void fill(Path path, Color color) => canvas.drawPath(path, Paint()..color = color);
    fill(first, dark ? const Color(0xff5c76ff) : const Color(0xff3d5afe));
    fill(second, dark ? const Color(0xffff5c86) : const Color(0xffff4f7b));
    fill(
      .combine(.intersect, first, second),
      dark ? const Color(0xffff96ff) : const Color(0xff3d1c7a),
    );
  }

  @override
  bool shouldRepaint(_MarkPainter old) => old.dark != dark;
}

/// The phone's own launch screen, drawn again until there is something to
/// show. `LaunchImage` in the iPhone project is a picture of this.
class const Splash({super.key}) extends StatelessWidget {
  static const _mark = 96.0, _gap = 18.0;
  static const height = _mark * 44 / 68 + _gap + _Name.size * _Name.height;

  @override
  Widget build(BuildContext context) => const Scaffold(
    body: Center(
      child: Column(
        mainAxisSize: .min,
        spacing: _gap,
        children: [
          MattyMark(width: _mark),
          _Name(),
        ],
      ),
    ),
  );
}

class const _Name() extends StatelessWidget {
  static const size = 28.0, height = 1.2;

  @override
  Widget build(BuildContext context) => Text(
    'Matty',
    textAlign: .center,
    textScaler: .noScaling,
    style: TextTheme.of(context).headlineMedium!.copyWith(fontSize: size, height: height),
  );
}

/// The mark on top of a sign-in screen. When [arriving], it comes from where
/// the splash had it.
class const ArrivingMark({super.key, required final Animation<double> arriving})
    extends StatelessWidget {
  static const _width = 56.0;

  @override
  Widget build(BuildContext context) {
    final height = MattyMark.heightOf(_width);
    final before = MattyMark.heightOf(Splash._mark);
    final splash = before + Splash._gap + _Name.size * _Name.height;
    return AnimatedBuilder(
      animation: arriving,
      child: const MattyMark(width: _width),
      builder: (context, mark) {
        final left = 1 - arriving.value;
        return _ComingFrom(
          middle: (MediaQuery.heightOf(context) - splash + before) / 2,
          left: left,
          child: Stack(
            alignment: .center,
            clipBehavior: .none,
            children: [
              Transform.scale(scale: 1 + (Splash._mark / _width - 1) * left, child: mark),
              if (left > .5)
                Positioned(
                  top: (height + before) / 2 + Splash._gap,
                  child: ExcludeSemantics(
                    child: Opacity(opacity: left * 2 - 1, child: const _Name()),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}

/// Paints [child] on its way from where its middle was [middle] down the
/// screen, with [left] of the way to go. Where it ends up may still move, as
/// the keyboard opens at the same time.
class const _ComingFrom({
  required final double middle,
  required final double left,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  _RenderComingFrom createRenderObject(BuildContext context) => _RenderComingFrom(middle, left);

  @override
  void updateRenderObject(BuildContext context, _RenderComingFrom renderObject) => renderObject
    ..middle = middle
    ..left = left
    ..markNeedsPaint();
}

class _RenderComingFrom(var double middle, var double left) extends RenderProxyBox {
  @override
  void paint(PaintingContext context, Offset offset) {
    final way = left == 0 ? 0.0 : middle - localToGlobal(size.center(.zero)).dy;
    super.paint(context, offset + Offset(0, way * left));
  }
}
