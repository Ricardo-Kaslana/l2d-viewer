import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../data/motion_library_repo.dart';

/// App-wide motion library repository. Tests can override this provider with
/// a repository rooted at a temporary directory.
final motionLibraryRepoProvider = Provider<MotionLibraryRepository>(
  (ref) => MotionLibraryRepo(),
);
