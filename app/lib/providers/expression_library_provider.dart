import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../data/expression_library_repo.dart';

/// App-wide expression library repository. Tests can override this provider
/// with a repository rooted at a temporary directory.
final expressionLibraryRepoProvider = Provider<ExpressionLibraryRepository>(
  (ref) => ExpressionLibraryRepo(),
);
