import 'dart:io';

import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

/// Guard.swift and Guard.kt answer it.
const _channel = MethodChannel('matty/guard');

/// Whether a picture is what was copied last. The phone does not ask the user
/// for this, only once the picture itself is read.
Future<bool> hasCopiedPicture() async {
  try {
    return await _channel.invokeMethod<bool>('hasPicture') ?? false;
  } on MissingPluginException {
    return false;
  }
}

/// Where the copied picture is now kept as a file, or null without one.
Future<String?> copiedPicture() => _channel.invokeMethod<String>('picture');

/// Keeps a picture or a GIF that came from an Android keyboard as a file.
Future<String?> keyboardPicture(KeyboardInsertedContent content) async {
  final KeyboardInsertedContent(:mimeType, :data) = content;
  if (data == null) return null;
  final folder = await getTemporaryDirectory();
  final kind = switch (mimeType.split('/').last) {
    'jpeg' => 'jpg',
    final kind => kind,
  };
  final file = File('${folder.path}/${DateTime.now().millisecondsSinceEpoch}.$kind');
  await file.writeAsBytes(data);
  return file.path;
}
