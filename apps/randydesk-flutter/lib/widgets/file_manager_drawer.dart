import 'dart:math' as math;
import 'dart:ui' show ImageFilter;

import 'package:intl/intl.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path/path.dart' as p;

import '../ffi/native_platform.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

/// Formatea tamaños en `B`, `KB`, `MB`, `GB` o `TB`.
String formatBytes(int bytes) {
  if (bytes < 0) return '0 B';
  if (bytes < 1024) return '$bytes B';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var val = bytes / 1024.0;
  var idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024.0;
    idx++;
  }
  return '${val.toStringAsFixed(val >= 100 ? 0 : 1)} ${units[idx]}';
}

/// Formatea segundos restantes de transferencia (`~45 s`, `~1m 20s`, `~2h 15m`).
String formatEta(int? secs) {
  if (secs == null || secs <= 0) return '';
  if (secs < 60) return '~${secs.ceil()} s';
  if (secs < 3600) {
    final m = secs ~/ 60;
    final s = secs % 60;
    return '~${m}m ${s}s';
  }
  final h = secs ~/ 3600;
  final m = (secs % 3600) ~/ 60;
  return '~${h}h ${m}m';
}

String _getParentPath(String current) {
  final trimmed = current.replaceAll(RegExp(r'[\\/]+$'), '');
  if (trimmed.isEmpty || RegExp(r'^[A-Za-z]:$').hasMatch(trimmed)) {
    return '';
  }
  final sepIdx = math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  if (sepIdx <= 0) return '';
  final parent = trimmed.substring(0, sepIdx);
  if (RegExp(r'^[A-Za-z]:$').hasMatch(parent)) return '$parent\\';
  return parent;
}

class _TransferRecord {
  const _TransferRecord({
    required this.id,
    required this.direction,
    required this.name,
    required this.target,
    required this.time,
  });

  final int id;
  final String direction; // 'download' | 'upload'
  final String name;
  final String target;
  final String time;
}

/// Cajón lateral Obsidian Glass (`390 px`) para explorar, subir y descargar archivos remotos.
class FileManagerDrawer extends StatefulWidget {
  const FileManagerDrawer({
    super.key,
    required this.sessionId,
    required this.hostTitle,
    required this.bridge,
    required this.nativePlatform,
    required this.activeTransfers,
    required this.onCurrentPathChange,
    required this.onClose,
    required this.onToast,
  });

  final String sessionId;
  final String hostTitle;
  final RandyDeskBridge bridge;
  final NativePlatform nativePlatform;
  final List<FileTransferProgressDto> activeTransfers;
  final ValueChanged<String> onCurrentPathChange;
  final VoidCallback onClose;
  final ToastCallback onToast;

  @override
  State<FileManagerDrawer> createState() => _FileManagerDrawerState();
}

class _FileManagerDrawerState extends State<FileManagerDrawer> {
  final TextEditingController _pathCtrl = TextEditingController();
  final List<_TransferRecord> _history = <_TransferRecord>[];

  String _currentPath = '';
  List<RemoteFileEntryDto> _entries = const <RemoteFileEntryDto>[];
  bool _loading = false;
  String? _busyPath;
  bool _uploading = false;

  @override
  void initState() {
    super.initState();
    _loadDir('');
  }

  @override
  void dispose() {
    _pathCtrl.dispose();
    super.dispose();
  }

  Future<void> _loadDir(String targetPath) async {
    setState(() => _loading = true);
    try {
      final list = await widget.bridge.listRemoteFiles(widget.sessionId, targetPath);
      final sorted = List<RemoteFileEntryDto>.from(list)
        ..sort((a, b) {
          if (a.isDir != b.isDir) return a.isDir ? -1 : 1;
          return a.name.toLowerCase().compareTo(b.name.toLowerCase());
        });
      if (!mounted) return;
      setState(() {
        _entries = sorted;
        _currentPath = targetPath;
        _pathCtrl.text = targetPath;
      });
      widget.onCurrentPathChange(targetPath);
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'Error al listar archivos: $err');
    } finally {
      if (mounted) {
        setState(() => _loading = false);
      }
    }
  }

  Future<void> _handleUpload() async {
    setState(() => _uploading = true);
    try {
      final localPaths = await widget.nativePlatform.pickUploadFiles();
      if (!mounted || localPaths.isEmpty) return;

      for (final localPath in localPaths) {
        final uploaded = await widget.bridge.uploadRemoteFile(
          widget.sessionId,
          localPath,
          _currentPath,
        );
        if (!mounted) return;
        final name = p.basename(uploaded.isNotEmpty ? uploaded : localPath);
        final time = DateFormat('HH:mm').format(DateTime.now());
        setState(() {
          _history.insert(
            0,
            _TransferRecord(
              id: DateTime.now().microsecondsSinceEpoch,
              direction: 'upload',
              name: name,
              target: uploaded,
              time: time,
            ),
          );
          if (_history.length > 15) {
            _history.removeRange(15, _history.length);
          }
        });
      }
      widget.onToast(
        ToastKind.success,
        localPaths.length == 1
            ? 'Archivo subido: ${p.basename(localPaths.first)}'
            : '${localPaths.length} archivos subidos al equipo remoto.',
      );
      await _loadDir(_currentPath);
    } catch (err) {
      if (!mounted) return;
      final msg = err.toString();
      if (!msg.toLowerCase().contains('cancel')) {
        widget.onToast(ToastKind.error, 'Error al subir archivo: $msg');
      }
    } finally {
      if (mounted) {
        setState(() => _uploading = false);
      }
    }
  }

  Future<void> _handleDownload(RemoteFileEntryDto entry) async {
    setState(() => _busyPath = entry.path);
    try {
      final pickedPath = await widget.nativePlatform.pickSaveFile(entry.name);
      if (!mounted || pickedPath == null || pickedPath.trim().isEmpty) return;

      final localDir = p.dirname(pickedPath);
      final savedTo = await widget.bridge.downloadRemoteFile(
        widget.sessionId,
        entry.path,
        localDir,
      );
      if (!mounted) return;
      final time = DateFormat('HH:mm').format(DateTime.now());
      setState(() {
        _history.insert(
          0,
          _TransferRecord(
            id: DateTime.now().microsecondsSinceEpoch,
            direction: 'download',
            name: entry.name,
            target: savedTo,
            time: time,
          ),
        );
        if (_history.length > 15) {
          _history.removeRange(15, _history.length);
        }
      });
      widget.onToast(ToastKind.success, 'Descargado en: $savedTo');
    } catch (err) {
      if (!mounted) return;
      final msg = err.toString();
      if (!msg.toLowerCase().contains('cancel')) {
        widget.onToast(ToastKind.error, 'Error al descargar: $msg');
      }
    } finally {
      if (mounted) {
        setState(() => _busyPath = null);
      }
    }
  }

  Future<void> _handleCancelTransfer(int transferId) async {
    try {
      await widget.bridge.cancelFileTransfer(widget.sessionId, transferId);
      if (!mounted) return;
      widget.onToast(ToastKind.info, 'Transferencia cancelada.');
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'No se pudo cancelar la transferencia: $err');
    }
  }

  @override
  Widget build(BuildContext context) {
    final width = math.min(390.0, MediaQuery.sizeOf(context).width * 0.92);

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {},
      child: FocusScope(
        child: SizedBox(
          width: width,
          height: double.infinity,
          child: ClipRect(
            child: BackdropFilter(
              filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
              child: Container(
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.sidebar, 0.96),
                  border: const Border(left: BorderSide(color: Obsidian.borderStrong)),
                  boxShadow: Obsidian.shadowGlass,
                ),
                child: Column(
                  children: [
                    _buildHeader(),
                    _buildToolbar(),
                    Expanded(child: _buildEntryList()),
                    _buildTransfersFooter(),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildHeader() {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: Obsidian.border)),
      ),
      child: Row(
        children: [
          Container(
            width: 32,
            height: 32,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.cobalt, 0.15),
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.30)),
            ),
            child: const Icon(LucideIcons.folderOpen, size: 16, color: Obsidian.cobaltLight),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  'Gestor de archivos',
                  style: Obsidian.ui(size: 13.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                  overflow: TextOverflow.ellipsis,
                ),
                Text(
                  'Remoto: ${widget.hostTitle}',
                  style: Obsidian.ui(size: 11, color: Obsidian.textMuted),
                  overflow: TextOverflow.ellipsis,
                ),
              ],
            ),
          ),
          IconButton(
            onPressed: widget.onClose,
            tooltip: 'Cerrar gestor de archivos',
            icon: const Icon(LucideIcons.x, size: 16, color: Obsidian.textMuted),
            style: IconButton.styleFrom(
              padding: const EdgeInsets.all(6),
              minimumSize: const Size(28, 28),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildToolbar() {
    return Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.card, 0.60),
        border: const Border(bottom: BorderSide(color: Obsidian.border)),
      ),
      child: Column(
        children: [
          Row(
            children: [
              _SquareIconBtn(
                icon: LucideIcons.arrowUp,
                tooltip: 'Subir un nivel',
                onTap: () => _loadDir(_getParentPath(_currentPath)),
              ),
              const SizedBox(width: 6),
              Expanded(
                child: SizedBox(
                  height: 32,
                  child: TextField(
                    controller: _pathCtrl,
                    style: Obsidian.mono(size: 11.5, color: Obsidian.textStrong),
                    onSubmitted: (val) => _loadDir(val.trim()),
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: r'Raíz / Unidades (ej. C:\Users)',
                      hintStyle: Obsidian.mono(size: 11.5, color: Obsidian.textDim),
                      filled: true,
                      fillColor: Obsidian.canvas,
                      contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8),
                        borderSide: const BorderSide(color: Obsidian.border),
                      ),
                      focusedBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8),
                        borderSide: const BorderSide(color: Obsidian.cobalt),
                      ),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 6),
              _SquareIconBtn(
                icon: LucideIcons.refreshCw,
                tooltip: 'Recargar carpeta',
                onTap: () => _loadDir(_currentPath),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              const Icon(LucideIcons.hardDrive, size: 12, color: Obsidian.textDim),
              const SizedBox(width: 6),
              Text(
                '${_entries.length} elemento(s)',
                style: Obsidian.ui(size: 11, color: Obsidian.textMuted),
              ),
              const Spacer(),
              FilledButton.icon(
                onPressed: _uploading ? null : _handleUpload,
                icon: const Icon(LucideIcons.upload, size: 14),
                label: Text(
                  _uploading ? 'Subiendo...' : 'Subir archivo',
                  style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
                style: FilledButton.styleFrom(
                  backgroundColor: Obsidian.cobalt,
                  disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.45),
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                  minimumSize: const Size(0, 32),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildEntryList() {
    if (_loading && _entries.isEmpty) {
      return Center(
        child: Text(
          'Explorando directorio remoto...',
          style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
        ),
      );
    }
    if (_entries.isEmpty) {
      return Center(
        child: Text(
          'Esta carpeta está vacía.',
          style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
        ),
      );
    }
    return ListView.separated(
      itemCount: _entries.length,
      separatorBuilder: (_, _) => Divider(height: 1, color: Obsidian.a(Obsidian.border, 0.6)),
      itemBuilder: (context, index) {
        final entry = _entries[index];
        final downloading = _busyPath == entry.path;

        return InkWell(
          onTap: entry.isDir ? () => _loadDir(entry.path) : null,
          hoverColor: Obsidian.a(Obsidian.elevated, 0.55),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
            child: Row(
              children: [
                Icon(
                  entry.isDir ? LucideIcons.folder : LucideIcons.file,
                  size: 16,
                  color: entry.isDir ? Obsidian.amber : Obsidian.cobaltLight,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        entry.name,
                        style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.text),
                        overflow: TextOverflow.ellipsis,
                      ),
                      if (!entry.isDir)
                        Text(
                          formatBytes(entry.size),
                          style: Obsidian.mono(size: 10.5, color: Obsidian.textDim),
                        ),
                    ],
                  ),
                ),
                if (!entry.isDir) ...[
                  const SizedBox(width: 8),
                  OutlinedButton.icon(
                    onPressed: downloading ? null : () => _handleDownload(entry),
                    icon: const Icon(LucideIcons.download, size: 12),
                    label: Text(
                      downloading ? '...' : 'Descargar',
                      style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: Obsidian.text),
                    ),
                    style: OutlinedButton.styleFrom(
                      backgroundColor: Obsidian.elevated,
                      side: const BorderSide(color: Obsidian.borderSoft),
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                      minimumSize: const Size(0, 28),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                    ),
                  ),
                ],
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _buildTransfersFooter() {
    final active = widget.activeTransfers;
    return Container(
      constraints: const BoxConstraints(maxHeight: 215),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.canvas, 0.90),
        border: const Border(top: BorderSide(color: Obsidian.border)),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: Obsidian.a(Obsidian.border, 0.8))),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Text(
                  'TRANSFERENCIAS (LOCAL ⇄ REMOTO)',
                  style: Obsidian.ui(
                    size: 10.5,
                    weight: FontWeight.w600,
                    color: Obsidian.textMuted,
                    letterSpacing: 0.6,
                  ),
                ),
                Text(
                  active.isNotEmpty ? '${active.length} en curso' : '${_history.length}',
                  style: Obsidian.mono(size: 10.5, color: Obsidian.textDim),
                ),
              ],
            ),
          ),
          Flexible(
            child: ListView(
              shrinkWrap: true,
              padding: const EdgeInsets.all(8),
              children: [
                for (final tr in active) ...[
                  _LiveTransferTile(
                    transfer: tr,
                    onCancel: () => _handleCancelTransfer(tr.transferId),
                  ),
                  const SizedBox(height: 6),
                ],
                if (active.isEmpty && _history.isEmpty)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 10, horizontal: 8),
                    child: Text(
                      'Sin transferencias. Arrastra archivos sobre la pantalla para enviarlos.',
                      textAlign: TextAlign.center,
                      style: Obsidian.ui(size: 11.5, color: Obsidian.textDim),
                    ),
                  )
                else
                  for (final rec in _history) ...[
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                      decoration: BoxDecoration(
                        color: Obsidian.card,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(color: Obsidian.border),
                      ),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const Padding(
                            padding: EdgeInsets.only(top: 2),
                            child: Icon(
                              LucideIcons.circleCheck,
                              size: 14,
                              color: Obsidian.emerald,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  children: [
                                    Expanded(
                                      child: Text(
                                        '${rec.direction == 'download' ? '↓ ' : '↑ '}${rec.name}',
                                        style: Obsidian.ui(
                                          size: 11,
                                          weight: FontWeight.w500,
                                          color: Obsidian.text,
                                        ),
                                        overflow: TextOverflow.ellipsis,
                                      ),
                                    ),
                                    const SizedBox(width: 6),
                                    Text(
                                      rec.time,
                                      style: Obsidian.mono(size: 10, color: Obsidian.textDim),
                                    ),
                                  ],
                                ),
                                Text(
                                  rec.target,
                                  style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: 6),
                  ],
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _LiveTransferTile extends StatelessWidget {
  const _LiveTransferTile({required this.transfer, required this.onCancel});

  final FileTransferProgressDto transfer;
  final VoidCallback onCancel;

  @override
  Widget build(BuildContext context) {
    final isCancelled = transfer.status == 'cancelled' || transfer.status == 'canceled';
    final isError = transfer.status == 'error';
    final isDone = transfer.status == 'done';
    final isActive = transfer.status == 'active' || transfer.status == 'pending';

    final tone = isError
        ? Obsidian.danger
        : isCancelled
            ? Obsidian.amber
            : isDone
                ? Obsidian.emerald
                : Obsidian.cobalt;

    final etaText = isActive ? formatEta(transfer.etaSecs) : '';
    final statusLabel = isDone
        ? 'Completado'
        : isError
            ? 'Error'
            : isCancelled
                ? 'Cancelado'
                : transfer.direction == 'download'
                    ? (etaText.isNotEmpty ? 'Descargando · $etaText' : 'Descargando...')
                    : (etaText.isNotEmpty ? 'Subiendo · $etaText' : 'Subiendo...');

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.a(tone, 0.40)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  '${transfer.direction == 'download' ? '↓ ' : '↑ '}${transfer.fileName}',
                  style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: Obsidian.textStrong),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              const SizedBox(width: 6),
              Text(
                '${transfer.percent}% · ${formatBytes(transfer.speedBps)}/s',
                style: Obsidian.mono(size: 10, color: Obsidian.cobaltLight),
              ),
              if (isActive) ...[
                const SizedBox(width: 4),
                InkWell(
                  onTap: onCancel,
                  borderRadius: BorderRadius.circular(4),
                  child: const Padding(
                    padding: EdgeInsets.all(2),
                    child: Icon(LucideIcons.x, size: 12, color: Obsidian.dangerLight),
                  ),
                ),
              ],
            ],
          ),
          const SizedBox(height: 6),
          ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: LinearProgressIndicator(
              value: (transfer.percent.clamp(2, 100)) / 100.0,
              minHeight: 5,
              backgroundColor: Obsidian.canvas,
              valueColor: AlwaysStoppedAnimation<Color>(tone),
            ),
          ),
          const SizedBox(height: 5),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(
                '${formatBytes(transfer.bytesDone)} / ${formatBytes(transfer.totalBytes)}',
                style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
              ),
              Flexible(
                child: Text(
                  statusLabel,
                  style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _SquareIconBtn extends StatelessWidget {
  const _SquareIconBtn({
    required this.icon,
    required this.tooltip,
    required this.onTap,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(8),
        child: Container(
          width: 32,
          height: 32,
          decoration: BoxDecoration(
            color: Obsidian.elevated,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: Obsidian.borderSoft),
          ),
          child: Icon(icon, size: 14, color: Obsidian.textSoft),
        ),
      ),
    );
  }
}
