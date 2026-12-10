import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:live2d_viewer/data/settings_repo.dart';
import 'package:live2d_viewer/pages/home_page.dart';
import 'package:live2d_viewer/providers/model_provider.dart';
import 'package:live2d_viewer/widgets/app_logo.dart';

/// Empty model repository so the narrow shell can render without
/// touching the filesystem.
class _EmptyModelRepository implements ModelRepository {
  @override
  Future<List<ManifestEntry>> listModels() async => const [];
}

void main() {
  testWidgets('narrow home keeps the product mark centred', (tester) async {
    const surface = Size(411, 891);
    await tester.binding.setSurfaceSize(surface);
    addTearDown(() => tester.binding.setSurfaceSize(null));

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          modelRepositoryProvider.overrideWith((_) => _EmptyModelRepository()),
          settingsRepoProvider.overrideWith((_) async => SettingsRepo.empty()),
        ],
        child: const MaterialApp(home: HomePage()),
      ),
    );
    await tester.pumpAndSettle();

    final logo = find.byType(AppLogo);
    expect(logo, findsOneWidget);

    // The home card stretches its children to the card width. The mark
    // must keep its requested square size instead of absorbing that
    // width and painting itself against the left edge.
    final logoRect = tester.getRect(logo);
    expect(logoRect.size, const Size(96, 96));
    expect(logoRect.center.dx, closeTo(surface.width / 2, 0.5));

    // The block sits above the exact vertical centre, so the space below
    // the actions is clearly larger than the space above the mark.
    final settingsButton = find.ancestor(
      of: find.text('Settings'),
      matching: find.byWidgetPredicate((widget) => widget is OutlinedButton),
    );
    expect(settingsButton, findsOneWidget);
    final settingsRect = tester.getRect(settingsButton);
    final topGap = logoRect.top - kToolbarHeight;
    final bottomGap = surface.height - settingsRect.bottom;
    expect(bottomGap - topGap, greaterThan(100));
  });
}
