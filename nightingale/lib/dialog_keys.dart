// The keys of the original's dialogs: `DlgCmdKey` and the filters of each dialog.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Return is OK, whatever was clicked last. What is typed, and the arrow keys, can choose
/// something. None of this while text is being edited.
class DialogKeys extends StatelessWidget {
  /// Null if it can't be OK now
  final VoidCallback? onOk;

  /// Returns whether the character means something here.
  final bool Function(String character)? onTyped;

  /// How far to the right and down
  final void Function(int right, int down)? onArrow;
  final Widget child;

  const DialogKeys({
    super.key,
    required this.onOk,
    this.onTyped,
    this.onArrow,
    required this.child,
  });

  static bool get _isEditing {
    final context = FocusManager.instance.primaryFocus?.context;
    return context != null &&
        context.findAncestorWidgetOfExactType<EditableText>() != null;
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        _isEditing ||
        keyboard.isMetaPressed ||
        keyboard.isControlPressed) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      if (event is KeyDownEvent) onOk?.call();
      return KeyEventResult.handled;
    }
    final arrow = switch (key) {
      LogicalKeyboardKey.arrowLeft => (-1, 0),
      LogicalKeyboardKey.arrowRight => (1, 0),
      LogicalKeyboardKey.arrowUp => (0, -1),
      LogicalKeyboardKey.arrowDown => (0, 1),
      _ => null,
    };
    if (arrow != null && onArrow != null) {
      onArrow!(arrow.$1, arrow.$2);
      return KeyEventResult.handled;
    }
    final character = event.character;
    // The space bar works check boxes and buttons.
    if (character != null &&
        character.trim().isNotEmpty &&
        (onTyped?.call(character) ?? false)) {
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _onKey,
    child: child,
  );
}

/// The up and down arrow keys change the number in a field: `HandleKeyDown`.
class NumberKeys extends StatelessWidget {
  final TextEditingController controller;
  final int least;
  final int most;

  /// Told the new text
  final ValueChanged<String> onChanged;
  final Widget child;

  const NumberKeys({
    super.key,
    required this.controller,
    required this.least,
    required this.most,
    required this.onChanged,
    required this.child,
  });

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowUp => 1,
      LogicalKeyboardKey.arrowDown => -1,
      _ => 0,
    };
    final now = int.tryParse(controller.text);
    if (event is KeyUpEvent || by == 0 || now == null) {
      return KeyEventResult.ignored;
    }
    final text = '${(now + by).clamp(least, most)}';
    controller.value = TextEditingValue(
      text: text,
      selection: TextSelection(baseOffset: 0, extentOffset: text.length),
    );
    onChanged(text);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _onKey,
    child: child,
  );
}

/// Command-period cancels any dialog.
class CancelKey extends StatelessWidget {
  final GlobalKey<NavigatorState> navigator;
  final Widget child;

  const CancelKey({super.key, required this.navigator, required this.child});

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.period ||
        !(keyboard.isMetaPressed || keyboard.isControlPressed)) {
      return KeyEventResult.ignored;
    }
    final state = navigator.currentState;
    if (state == null || !state.canPop()) return KeyEventResult.ignored;
    state.maybePop();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _onKey,
    child: child,
  );
}
