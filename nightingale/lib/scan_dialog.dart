import 'dart:async';

import 'package:flutter/foundation.dart' show Uint8List;
import 'package:material_ui/material_ui.dart';

import 'src/rust/api/editor.dart';

/// Read a printed score page by page, and say how far that is. Returns an alert, or an empty string if it went
/// well, or null if the user stopped it. `editorOpen` has the score then.
Future<String?> scanWithProgress(BuildContext context, Uint8List data) =>
    showDialog<String>(
      context: context,
      barrierDismissible: false,
      builder: (_) => ScanDialog(
        begin: () async {
          final begun = await scanBegin(data: data);
          return (begun.pages, begun.alert);
        },
        page: () async => (await scanPage()).alert,
        stop: scanStop,
      ),
    );

class ScanDialog extends StatefulWidget {
  /// Returns how many pages there are, and an alert.
  final Future<(int, String)> Function() begin;

  /// Read the next page.
  final Future<String> Function() page;
  final void Function() stop;

  const ScanDialog({
    super.key,
    required this.begin,
    required this.page,
    required this.stop,
  });

  @override
  State<ScanDialog> createState() => _ScanDialogState();
}

class _ScanDialogState extends State<ScanDialog> {
  int _pages = 0;
  int _done = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  /// A browser does nothing else while it reads, so let it show the dialog first.
  Future<void> _shown() async {
    await WidgetsBinding.instance.endOfFrame;
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }

  Future<void> _read() async {
    var alert = '';
    try {
      await _shown();
      final (pages, problem) = await widget.begin();
      if (!mounted) return;
      alert = problem;
      setState(() => _pages = pages);
      while (alert.isEmpty && _done < _pages) {
        await _shown();
        if (!mounted) return;
        alert = await widget.page();
        if (!mounted) return;
        setState(() => _done++);
      }
    } catch (e) {
      alert = 'This can’t be scanned: $e';
    }
    if (mounted) Navigator.of(context).pop(alert);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Scanning'),
    content: SizedBox(
      width: 320,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            _pages == 0
                ? 'Opening the file…'
                : 'Page ${(_done + 1).clamp(1, _pages)} of $_pages',
          ),
          const SizedBox(height: 16),
          LinearProgressIndicator(value: _pages == 0 ? null : _done / _pages),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () {
          Navigator.of(context).pop();
          widget.stop();
        },
        child: const Text('Cancel'),
      ),
    ],
  );
}
