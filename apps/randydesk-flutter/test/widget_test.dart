import 'package:flutter/services.dart';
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

  test('RemoteIdInputFormatter blocks letters, formats IDs, and allows IPv4', () {
    const fmt = RemoteIdInputFormatter();
    TextEditingValue apply(String oldText, String newText, {int? oldCursor, int? newCursor}) {
      return fmt.formatEditUpdate(
        TextEditingValue(
          text: oldText,
          selection: TextSelection.collapsed(offset: oldCursor ?? oldText.length),
        ),
        TextEditingValue(
          text: newText,
          selection: TextSelection.collapsed(offset: newCursor ?? newText.length),
        ),
      );
    }

    // Letras y símbolos prohibidos tanto solos como mezclados
    expect(apply('', 'd').text, '');
    expect(apply('', 'dasdasd').text, '');
    expect(apply('', 'mi-servidor.local').text, '');
    expect(apply('', '.').text, '');
    expect(apply('', ':').text, '');
    expect(apply('123 4', '123 4a').text, '123 4');
    expect(apply('192.168.', '192.168.a').text, '192.168.');
    expect(apply('', 'ID: 832 618 306').text, '832 618 306');
    expect(apply('', '832-618-306').text, '832 618 306');
    expect(apply('', 'abc.123456789').text, '123 456 789');

    // Agrupado progresivo 3-3-3 y límite de 9 dígitos
    expect(apply('', '123').text, '123');
    expect(apply('123', '1231').text, '123 1');
    expect(apply('', '1231231').text, '123 123 1');
    expect(apply('', '832618306').text, '832 618 306');
    expect(apply('', '832 618 306').text, '832 618 306');
    expect(apply('832 618 306', '832 618 3069').text, '832 618 306');

    // Backspace sobre espacio auto-insertado elimina el dígito previo
    final back = apply('123 4', '1234', oldCursor: 4, newCursor: 3);
    expect(back.text, '124');
    expect(back.selection.baseOffset, 2);

    // IPv4 y puerto opcional permitidos sin letras ni puntos/dos puntos inválidos
    expect(apply('192', '192.').text, '192.');
    expect(apply('192.', '192..').text, '192.');
    expect(apply('', '192.168.1.25').text, '192.168.1.25');
    expect(apply('', '192.168.1.25:21118').text, '192.168.1.25:21118');
    expect(apply('', 'IP: 192.168.1.25').text, '192.168.1.25');
    expect(apply('192.168.1.25', '192.168.1.25.').text, '192.168.1.25');
  });
}
