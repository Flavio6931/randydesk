import 'package:flutter_test/flutter_test.dart';
import 'package:randydesk_flutter/models/dtos.dart';
import 'package:randydesk_flutter/widgets/host_modals.dart';

void main() {
  test('host address formatting and normalization', () {
    expect(formatHostAddress('482910374'), '482 910 374');
    expect(normalizeHostAddress('482 910 374'), '482910374');
    expect(formatBytes(1536), '1.5 KB');
    expect(SessionTabState(sessionId: 's1', address: '123456789', title: 'PC').status, 'connecting');
  });
}
