import 'dart:io';

import 'package:path_provider/path_provider.dart';

/// Test-only override for the platform `getApplicationSupportDirectory`
/// value. `flutter_test_config.dart` points this at a temp directory so
/// widget tests never touch the real user profile; individual repository
/// tests can point it at their own temp root.
Directory? debugApplicationSupportOverride;

/// Root directory for all Live2D Viewer user data.
///
/// Windows:
///   `C:\Users\<user>\.l2d-viewer`
/// Android (and every non-Windows platform):
///   `<application-support>/live2d-viewer`
///
/// The Windows location is intentionally a visible dot-directory under the
/// user profile so models, imported motions, and settings are easy to find
/// and back up without digging through `%APPDATA%`.
///
/// Tests set [debugApplicationSupportOverride] from
/// `test/flutter_test_config.dart` (or per-repository `setUp`) so they never
/// touch the real user profile.
Future<Directory> appDataRoot() async {
  final envRoot = Platform.environment['L2D_DATA_ROOT'];
  if (envRoot != null && envRoot.trim().isNotEmpty) {
    return Directory(envRoot.trim());
  }

  final override = debugApplicationSupportOverride;
  if (override != null) {
    return Directory(_join(override.path, 'live2d-viewer'));
  }

  if (Platform.isWindows && Platform.environment['FLUTTER_TEST'] != 'true') {
    final profile = Platform.environment['USERPROFILE'];
    if (profile != null && profile.trim().isNotEmpty) {
      return Directory(windowsDataRootFor(profile));
    }
  }

  final base = await getApplicationSupportDirectory();
  return Directory(_join(base.path, 'live2d-viewer'));
}

/// Ensure the app data root exists and return it.
Future<Directory> ensureAppDataRoot() async {
  final root = await appDataRoot();
  await root.create(recursive: true);
  return root;
}

/// Resolve a child of the app data root, creating it if needed.
Future<Directory> appDataDirectory(String relativePath) async {
  final root = await ensureAppDataRoot();
  final dir = Directory(_join(root.path, relativePath));
  await dir.create(recursive: true);
  return dir;
}

/// Build the Windows data root from a profile path.
///
/// Exposed as a pure function so path-formatting tests do not need to fake
/// `Platform.environment`.
String windowsDataRootFor(String userProfile) {
  var profile = userProfile.trim();
  while (profile.length > 1 &&
      (profile.endsWith(r'\') || profile.endsWith('/'))) {
    // Keep a drive root (`C:\`) intact; user profiles are never drive roots.
    if (profile.length == 3 && profile[1] == ':') break;
    profile = profile.substring(0, profile.length - 1);
  }
  return '$profile\\.l2d-viewer';
}

String _join(String parent, String child) {
  if (parent.endsWith('/') || parent.endsWith(r'\')) return '$parent$child';
  return '$parent${Platform.pathSeparator}$child';
}
