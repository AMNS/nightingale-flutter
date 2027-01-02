import 'dart:io' show Directory, File, Platform;
import 'dart:typed_data' show Uint8List;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart' show rootBundle;
import 'package:material_ui/material_ui.dart';

import 'compare_screen.dart';
import 'menus.dart';
import 'src/rust/api/score.dart';

/// The folder of the project that the app was built in, or empty.
String projectRoot() {
  if (kIsWeb) return '';
  final root = findProjectRoot(startPath: Directory.current.path);
  return root.isNotEmpty
      ? root
      : findProjectRoot(startPath: Platform.resolvedExecutable);
}

/// The contents of a sample. They are in the project, not in the app. For the web,
/// scripts/build-web.sh puts them beside its assets.
Future<Uint8List> sampleBytes(int index) async {
  final file = 'assets/scores/${samples[index].file}';
  if (kIsWeb) return Uint8List.sublistView(await rootBundle.load(file));
  return File('${projectRoot()}/nightingale/$file').readAsBytes();
}

/// A sample score with a display title and the name of its file.
class SampleScore {
  final String title;
  final String file;
  final String format; // "ngl" or "nl"

  const SampleScore({
    required this.title,
    required this.file,
    required this.format,
  });
}

/// All of them, grouped by format.
const List<SampleScore> samples = [
  // ── NGL fixtures (Geoff's songs) ──
  SampleScore(title: 'Me and Lucy', file: '01_me_and_lucy.ngl', format: 'ngl'),
  SampleScore(title: 'Cloning Frank Blacks', file: '02_cloning_frank_blacks.ngl', format: 'ngl'),
  SampleScore(title: 'Holed Up in Penjinskya', file: '03_holed_up_in_penjinskya.ngl', format: 'ngl'),
  SampleScore(title: 'Eating Humble Pie', file: '04_eating_humble_pie.ngl', format: 'ngl'),
  SampleScore(title: 'Abigail', file: '05_abigail.ngl', format: 'ngl'),
  SampleScore(title: 'Melyssa with a Y', file: '06_melyssa_with_a_y.ngl', format: 'ngl'),
  SampleScore(title: 'New York Debutante', file: '07_new_york_debutante.ngl', format: 'ngl'),
  SampleScore(title: 'Darling Sunshine', file: '08_darling_sunshine.ngl', format: 'ngl'),
  SampleScore(title: 'Swiss Ann', file: '09_swiss_ann.ngl', format: 'ngl'),
  SampleScore(title: 'Ghost of Fusion Bob', file: '10_ghost_of_fusion_bob.ngl', format: 'ngl'),
  SampleScore(title: 'Philip', file: '11_philip.ngl', format: 'ngl'),
  SampleScore(title: 'What Do I Know', file: '12_what_do_i_know.ngl', format: 'ngl'),
  SampleScore(title: 'Miss B', file: '13_miss_b.ngl', format: 'ngl'),
  SampleScore(title: 'Chrome Molly', file: '14_chrome_molly.ngl', format: 'ngl'),
  SampleScore(title: 'Selfsame Twin', file: '15_selfsame_twin.ngl', format: 'ngl'),
  SampleScore(title: 'Esmerelda', file: '16_esmerelda.ngl', format: 'ngl'),
  SampleScore(title: 'Capital Regiment March', file: '17_capital_regiment_march.ngl', format: 'ngl'),
  // ── NGL fixtures (Geoff's wedding music, with extracted parts) ──
  SampleScore(title: '01 Mothers', file: 'wedding_01_mothers.ngl', format: 'ngl'),
  SampleScore(title: '02 Attendants', file: 'wedding_02_attendants.ngl', format: 'ngl'),
  SampleScore(title: '03 Bride', file: 'wedding_03_bride.ngl', format: 'ngl'),
  SampleScore(title: '04 Short Cue', file: 'wedding_04_short_cue.ngl', format: 'ngl'),
  SampleScore(title: '05 Short Cue Another', file: 'wedding_05_short_cue_another.ngl', format: 'ngl'),
  SampleScore(title: '06 Recessional', file: 'wedding_06_recessional.ngl', format: 'ngl'),
  SampleScore(title: '07 Postlude', file: 'wedding_07_postlude.ngl', format: 'ngl'),
  SampleScore(title: '08 Introduction', file: 'wedding_08_introduction.ngl', format: 'ngl'),
  SampleScore(title: '08 Introduction: Trumpet', file: 'wedding_08_introduction_trumpet.ngl', format: 'ngl'),
  SampleScore(title: '09 Yet Another Brief Cue', file: 'wedding_09_yet_another_brief_cue.ngl', format: 'ngl'),
  SampleScore(title: '10 Super Brief Cue', file: 'wedding_10_super_brief_cue.ngl', format: 'ngl'),
  SampleScore(title: '11 Penjinskya', file: 'wedding_11_penjinskya.ngl', format: 'ngl'),
  SampleScore(title: '11 Penjinskya: Cello', file: 'wedding_11_penjinskya_cello.ngl', format: 'ngl'),
  SampleScore(title: '11 Penjinskya: Viola', file: 'wedding_11_penjinskya_viola.ngl', format: 'ngl'),
  SampleScore(title: '11 Penjinskya: Violin I', file: 'wedding_11_penjinskya_violin_i.ngl', format: 'ngl'),
  SampleScore(title: '11 Penjinskya: Violin II', file: 'wedding_11_penjinskya_violin_ii.ngl', format: 'ngl'),
  SampleScore(title: '12 Swiss Ann', file: 'wedding_12_swiss_ann.ngl', format: 'ngl'),
  SampleScore(title: '12 Swiss Ann: Cello', file: 'wedding_12_swiss_ann_cello.ngl', format: 'ngl'),
  SampleScore(title: '12 Swiss Ann: Viola', file: 'wedding_12_swiss_ann_viola.ngl', format: 'ngl'),
  SampleScore(title: '12 Swiss Ann: Violin I', file: 'wedding_12_swiss_ann_violin_i.ngl', format: 'ngl'),
  SampleScore(title: '12 Swiss Ann: Violin II', file: 'wedding_12_swiss_ann_violin_ii.ngl', format: 'ngl'),
  SampleScore(title: '13 Prelude B', file: 'wedding_13_prelude_b.ngl', format: 'ngl'),
  SampleScore(title: '14 Wedding Invitation', file: 'wedding_14_wedding_invitation.ngl', format: 'ngl'),
  SampleScore(title: '15 Slowly', file: 'wedding_15_slowly.ngl', format: 'ngl'),
  SampleScore(title: '16 Prelude A', file: 'wedding_16_prelude_a.ngl', format: 'ngl'),
  SampleScore(title: '17 Prelude C', file: 'wedding_17_prelude_c.ngl', format: 'ngl'),
  SampleScore(title: '18 Prelude D', file: 'wedding_18_prelude_d.ngl', format: 'ngl'),
  SampleScore(title: '19 Yet Yet Another Brief Cue', file: 'wedding_19_yet_yet_another_brief_cue.ngl', format: 'ngl'),
  SampleScore(title: '20 Lovekit Machine', file: 'wedding_20_lovekit_machine.ngl', format: 'ngl'),
  SampleScore(title: '96 Don\'t Stop The Wedding', file: 'wedding_96_dont_stop_the_wedding.ngl', format: 'ngl'),
  SampleScore(title: '97 Short Vamp', file: 'wedding_97_short_vamp.ngl', format: 'ngl'),
  SampleScore(title: '98 Short And Nasty', file: 'wedding_98_short_and_nasty.ngl', format: 'ngl'),
  // ── Scores from Tim Crawford, with his permission (tc_*; the .ng1/.ng2 are older NGL files) ──
  SampleScore(title: 'Tim Crawford: 02', file: 'tc_02.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: 03a', file: 'tc_03a.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: 03b', file: 'tc_03b.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: 04', file: 'tc_04.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: 05', file: 'tc_05.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: 55-1', file: 'tc_55_1.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Ich bin ja', file: 'tc_ich_bin_ja.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Schildt', file: 'tc_schildt.ngl', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Alpher QT 16', file: 'tc_old_alpherqt_16.ng1', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Babbitt, Guitar 8', file: 'tc_old_babbitt_guit_8.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Babbitt, Guitar Piece', file: 'tc_old_babbitt_guitar_piece.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Berlioz, Valse (Proteus)', file: 'tc_old_berlioz_valse_proteus.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Berlioz, Valse (Proteus, tweaked)', file: 'tc_old_berlioz_valse_proteus_tweaked.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Berlioz, Valse (QT)', file: 'tc_old_berlioz_valse_qt.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Berlioz, Valse (Tremolo)', file: 'tc_old_berlioz_valse_trem.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Debussy, Images (play)', file: 'tc_old_debussy_images_play.ng1', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Debussy, Images (play, converted)', file: 'tc_old_debussy_images_play_converted.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Icebreaker 6', file: 'tc_old_icebreaker_6.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Killing Me Softly (play)', file: 'tc_old_killingme_play.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Kinderszenen 13/6', file: 'tc_old_kinderszenen_13_6.ng1', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: KM, Scellpoporch', file: 'tc_old_km_play_scellpoporch.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Komm, heiliger Geist', file: 'tc_old_komm_heiliger_geist.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Komm, heiliger Geist (QT)', file: 'tc_old_komm_heiliger_geist_qt.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: PM Calypso', file: 'tc_old_pm_calypso.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Ravel, Scarbo 10', file: 'tc_old_ravel_scarbo_10.ng1', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Schumann, Eusebius (play)', file: 'tc_schumann_eusebius_play.ng2', format: 'ngl'),
  SampleScore(title: 'Tim Crawford: Schumann, Reconnaissance', file: 'tc_schumann_reconnaissance.ng2', format: 'ngl'),
  // ── Tablature ──
  SampleScore(title: 'Tablature: Carcassi, Étude', file: 'carcassi_etude.ngl', format: 'ngl'),
  SampleScore(title: 'Tablature: Milán, Pavana II', file: 'milan_pavana.ngl', format: 'ngl'),
  SampleScore(title: 'Tablature: Weiss, Tombeau', file: 'weiss_tombeau.ngl', format: 'ngl'),
  SampleScore(title: 'Tablature: Spandex Sunrise', file: 'spandex_sunrise.ngl', format: 'ngl'),
  // ── Drums ──
  SampleScore(title: 'Drums: Slambang Sundown', file: 'slambang_sundown.ngl', format: 'ngl'),
  SampleScore(title: 'Drums: every drum of the kit', file: 'drum_kit.ngl', format: 'ngl'),
  // ── Notelist examples (classical/modern repertoire) ──
  SampleScore(title: 'Bach: Eb Sonata', file: 'BachEbSonata_20.nl', format: 'nl'),
  SampleScore(title: 'Bach: St. Anne', file: 'BachStAnne_63.nl', format: 'nl'),
  SampleScore(title: 'Binchois: De Plus en Plus', file: 'BinchoisDePlus-17.nl', format: 'nl'),
  SampleScore(title: 'Debussy: Images', file: 'Debussy.Images_9.nl', format: 'nl'),
  SampleScore(title: 'Goodbye Pork Pie Hat', file: 'GoodbyePorkPieHat.nl', format: 'nl'),
  SampleScore(title: 'Happy Birthday (multivoice)', file: 'HBD_33.nl', format: 'nl'),
  SampleScore(title: 'Killing Me Softly', file: 'KillingMe_36.nl', format: 'nl'),
  SampleScore(title: 'Mahler: Lied von der Erde', file: 'MahlerLiedVonDE_25.nl', format: 'nl'),
  SampleScore(title: 'Mendelssohn: Op. 7 No. 1', file: 'MendelssohnOp7N1_2.nl', format: 'nl'),
  SampleScore(title: 'Ravel: Scarbo', file: 'RavelScarbo_15.nl', format: 'nl'),
  SampleScore(title: 'Schenker: Chopin Diagram', file: 'SchenkerDiagram_Chopin_6.nl', format: 'nl'),
  SampleScore(title: 'Schoenberg: Op. 19 No. 1', file: 'SchoenbergOp19N1-21.nl', format: 'nl'),
  SampleScore(title: 'Webern: Op. 5 No. 3', file: 'Webern.Op5N3_22.nl', format: 'nl'),
];

/// What only developers see: samples to choose from, comparisons with the original, and a
/// slider for the size.
class DeveloperPanel extends StatelessWidget {
  /// Which of the samples is in front, if any
  final int? chosen;
  final ValueChanged<int> onChosen;
  final double zoom;
  final ValueChanged<double>? onZoom;

  const DeveloperPanel({
    super.key,
    required this.chosen,
    required this.onChosen,
    required this.zoom,
    required this.onZoom,
  });

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return SizedBox(
      width: 260,
      child: Column(
        children: [
          // App header
          Container(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
            decoration: BoxDecoration(
              color: colorScheme.primaryContainer,
            ),
            child: Row(
              children: [
                Icon(Icons.music_note, color: colorScheme.onPrimaryContainer),
                const SizedBox(width: 8),
                Text(
                  'Nightingale',
                  style: TextStyle(
                    fontSize: 18,
                    fontWeight: FontWeight.w600,
                    color: colorScheme.onPrimaryContainer,
                  ),
                ),
              ],
            ),
          ),

          // Score list
          Expanded(
            child: ListView.builder(
              itemCount: samples.length,
              itemBuilder: (context, index) {
                final score = samples[index];
                final selected = index == chosen;

                // Section headers, before the first score of each kind
                Widget? header;
                if (index == 0) {
                  header = _header('NGL Scores', colorScheme);
                } else if (index == 17) {
                  header = _header('Wedding Scores', colorScheme);
                } else if (score.format == 'nl' &&
                    samples[index - 1].format != 'nl') {
                  header = _header('Notelist Scores', colorScheme);
                }

                final tile = ListTile(
                  dense: true,
                  visualDensity: VisualDensity.compact,
                  selected: selected,
                  selectedTileColor: colorScheme.primaryContainer.withValues(alpha: 0.5),
                  leading: Icon(
                    score.format == 'ngl' ? Icons.description : Icons.text_snippet,
                    size: 18,
                    color: selected
                        ? colorScheme.primary
                        : score.format == 'ngl'
                            ? colorScheme.primary.withValues(alpha: 0.6)
                            : colorScheme.tertiary.withValues(alpha: 0.6),
                  ),
                  title: Text(
                    score.title,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: selected ? FontWeight.w600 : FontWeight.normal,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                  onTap: () => onChosen(index),
                );

                if (header != null) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [header, tile],
                  );
                }
                return tile;
              },
            ),
          ),

          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: SizedBox(
              width: double.infinity,
              child: OutlinedButton.icon(
                icon: const Icon(Icons.compare, size: 16),
                label: const Text('OG Compare', style: TextStyle(fontSize: 12)),
                onPressed: () {
                  final root = projectRoot();
                  if (root.isNotEmpty) {
                    Navigator.of(context).push(
                      MaterialPageRoute(
                        builder: (_) => CompareScreen(projectRoot: root),
                      ),
                    );
                  } else {
                    debugPrint('[OG Compare] Failed to find project root');
                  }
                },
              ),
            ),
          ),

          // Zoom slider
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            decoration: BoxDecoration(
              border: Border(top: BorderSide(color: colorScheme.outlineVariant)),
            ),
            child: Row(
              children: [
                const Text('Zoom', style: TextStyle(fontSize: 12)),
                Expanded(
                  child: Slider(
                    value: zoom,
                    min: Command.sizes.first,
                    max: Command.sizes.last,
                    label: '${(zoom * 100).round()}%',
                    onChanged: onZoom,
                  ),
                ),
                Text('${(zoom * 100).round()}%',
                    style: const TextStyle(fontSize: 11)),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _header(String label, ColorScheme colorScheme) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
      child: Text(
        label,
        style: TextStyle(
          fontSize: 11,
          fontWeight: FontWeight.w700,
          color: colorScheme.outline,
          letterSpacing: 0.5,
        ),
      ),
    );
  }
}
