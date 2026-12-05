# DECISIONS — receiver goals and behaviour kept on purpose

Read before any test or fix pass. Each entry is a goal an earlier pass fixed, or a behaviour KEPT
because real hardware does it. A change must not undo any entry; run the guard tests of the entries
it touches. Ref: `P1·n` = rx_findings.md item n (v0.8.92, ARCHITECTURE "v0.8.92: receiver fixes"),
`P2·n` = rx_findings2.md item n (v0.8.93, "second pass"), `P3·n` = rx_findings3.md item n.
Tests: `cargo test --profile fastdev --target-dir target-perf --workspace --lib -- <name>` (workspace since
v0.8.103, entry 294; files of `dsp`/`standard`/`stage`/`prof`/`pattern` now under `crates/ntsc_base/src/`,
`encoder`/`vbi`/`decoder` under `crates/ntsc_signal/src/`, `stages/` = `crates/ntsc_stages/src/`); present.rs and
main.rs tests with `--bin ntsc_synth`. "no test" = no guard; check by the reproduction in the findings.

## Owner rules (hard)
1. Realism first: things must not be perfect but realistic. Behave like a real analog set / device of
   the era, imperfections included. Unconfirmed findings: research real hardware first; if the
   present behaviour is realistic, keep it and add a KEPT entry here.
2. Options are not hardcoded: where a real designer had a choice, make it a parameter with a
   realistic default.
3. Backward compatible: never rename or reorder parameter keys or choice indices; append new choices
   at the end; new params need defaults; presets keep loading. Changing a default is allowed when the
   old one is unrealistic (say so).
4. The screen shows what the EYE sees on a CRT: brightness integrated over time, even on a rolling /
   off-rate / unlocked picture — not what a camera sees (owner decision for pass 3).
5. A change that needs to reverse any entry below goes to the owner first; do not make it.
6. P1·25 is excluded by the owner: no CRT gamma in the ABL beam current.

## Sync / deflection / screen
7. [P1·3] A crushed sync (~0.1–0.13 V) on a dark picture locks in both sync modes; the slicer re-seeds
   from the sync tip, not the mean picture level. Source: sync-tip-referenced separator. Test:
   `crushed_sync_on_dark_picture_locks`.
8. [P1·4] Analog H is a real φ1 flywheel AFC by default (`h_lock` 0.14, hold-in `h_range` ±5 %, h_hold
   acts); Fast / Slow differ. TDA2579C. Test: `analog_h_afc_is_a_flywheel_with_a_hold_range`.
9. KEPT [P1·4] "Digital (ideal)" stays an ideal line-locked timebase (nearest pulse within ±6 %, no
   AFC params). Owner design intent. Test: `analog_h_afc_is_a_flywheel_with_a_hold_range`.
10. [P1·19] `h_lock_ratio` is a coincidence detector (sync within ±hsync_w/2 of the oscillator), true
    on torn / shifted pictures. Test: `analog_h_afc_is_a_flywheel_with_a_hold_range`.
11. [P1·20] No sync: H free-runs at its own frequency (not phase-aligned to the source), no burst
    keyed, colour off. Test: `partly_patched_input_decodes_its_own_pins` (C only: no colour).
12. [v0.8.78] A digital set that never had sync free-runs and shows the noise, not a black screen.
    Test: `digital_set_shows_noise_without_sync`.
13. [P1·27] The cheapest separator (sync_q 0) keeps the field top straight on a perfect signal
    (equalising pulses meet the φ1 sawtooth near zero). Test: `cheap_separator_keeps_the_field_top_straight`.
14. [P1·28, P2·26] A better sync separator is never worse in any condition (quality monotonic).
    Test: `better_sync_separator_is_never_worse`.
15. [P2·26] Studio half of sync_q gates impulse noise (input noise gate `inv_depth`, V-integrator
    width gate `vint_gate`). Test: `studio_separator_gates_impulse_bursts`.
16. KEPT [P2·26] Above q 0.5: `min_w` stays 0.8 µs and digital `miss_max` 8 (both made q 1 worse in
    noise); white-noise jitter q 0.5 = q 1 (physics-limited). Test: `better_sync_separator_is_never_worse`.
17. [P1·29, P2·6] Off-rate line spacing (±0.2…±3 %, both sync modes, with/without sub_line) shows an
    evenly bright, spread / compressed raster: no dark gap rows, no bright rows. Real CRT. Test:
    `off_rate_line_spacing_leaves_no_gap_rows`.
18. [P2·5] Paired lines / 240p light their rows twice: mean screen brightness unchanged, only the line
    structure shows. Real CRT. Test: `paired_lines_keep_the_screen_brightness`; also
    `gradual_pairing_shows_line_structure`, `interlace_pairing`.
19. [P1·34, P2·30] V oscillator free-runs a little below the field rate (`v_free` 97 %, TDA1170 48.5 Hz
    for 50) and pulls in from both sides of the hold (lock zone −3…+12 %); no V sync rolls slowly
    (~1.8 Hz NTSC). Test: `v_hold_pulls_in_on_both_sides`.
20. KEPT [P2·30] Pull-in from a random phase takes up to ~30 fields (slow roll into lock of a real set).
    Test: `v_hold_pulls_in_on_both_sides`.
21. [P1·35] V-integrator mains hum follows the system (60 / 50 Hz, `il_mains` Auto). Test:
    `mains_frequency_follows_the_system`.
22. [P2·25] Mains hum has its own phase and wandering frequency (`il_mains_dev`): moves a 625-line
    picture too. UK/EU grid ±0.1–0.2 Hz. Test: `mains_hum_moves_a_625_line_picture`.
23. [v0.8.92] `VINT_DELAY` = ln 2.5 · τ: analog retrace lines up with the broad pulse within 0.2 µs.
    Test: `analog_retrace_lines_up_with_the_broad_pulse`.
24. [P2·4] Separator levels follow hum / DC wander line by line (`measure_levels` keyed per pulse,
    per-line `slice`, `sep_clamp`; slew limit 15 % of sync per pulse against porch impulses): 150 mV
    60 Hz hum, ±100 mV square → locked, no black rows. TDA2579 pin 6. Test:
    `separator_follows_hum_and_dc_wander`.
25. KEPT [P2·4] The cheap separator (`sync_tau` 10 lines) is still torn by 300 mV hum with harmonics
    ("very strong hum can still disturb a cheap set"). no test.
26. [P2·24] A weak sync (30–64 % of nominal) is sliced at once in every quality (no cliff at 65 %).
    Test: `weak_sync_is_sliced_at_once`.
27. [v0.8.88] The adaptive sync noise filter keeps lock in heavy white noise (rms 1.6× sync). Test:
    `sync_survives_heavy_noise`.
28. [P2·7] Fast φ1 gain while the coincidence detector is out of lock, in every AFC mode (Slow
    included; `afc_auto`). TDA2595 / TDA2579. Test: `slow_afc_catches_fast_while_out_of_lock`.
29. [P2·27] Normal φ1 runs fast from 3 lines before V sync to the first picture line (`afc_vbl`),
    except porch noise > 28 % of sync (S/N ≤ 19 dB). TDA2579. Test:
    `afc_fast_in_vertical_blanking_straightens_the_top`.
30. [P2·28] φ1 is causal: a sync error moves the next line, not the line it is measured on. Test:
    `afc_corrects_from_the_next_line`.
31. [P2·29] Each φ1 time constant has its own static gain (slow 2, normal 5, fast 3 kHz/µs); a gain
    switch keeps the frequency continuous. TDA2579. Test: `afc_static_gain_per_time_constant`.
32. [P2·31] il_pair / il_noise / il_hum / sub_line labels say "analog V". no test.

## Colour NTSC (and the NTSC / PAL shared colour path)
33. [P1·1] The comb's delay is a fixed delay line (whole half subcarrier cycles + `comb_err`,
    fractional fetch), not the measured line period: combs work on VHS playback. Glass / CCD 1H
    delay. Test: `comb_delay_is_a_fixed_delay_line`.
34. [P1·22, P2·15] The burst PLL is a 2nd-order lag-lead loop: crystal error leaves a small static
    error = Δω·T/G (`apc_dc`), no hue ramp along the line, slips and is killed outside `apc_hold`; runs
    on every keyed line incl. VBI. TDA3565, CA3126. Tests: `burst_pll_tracks_frequency_within_its_hold_range`,
    `burst_loop_static_gain_without_ramp`.
35. [P2·3] The burst PLL is stable at every setting in the parameter ranges (`apc_coeffs` places the
    poles). Real loops are designed stable. Test: `burst_loop_is_stable_at_every_setting`.
36. [P1·5] Burst loop and ACC work at any burst level (no 30 % gate); ACC reaches its full
    `acc_range`. TDA3565 ACC > 30 dB, NTE1813 killer −22 dB. Test: `weak_burst_acc_range_and_synchronous_killer`.
37. [P1·15] `acc_tau` acts with every ACC detector (real ACC: tens of ms). Test:
    `weak_burst_acc_range_and_synchronous_killer`.
38. [P1·32] ACC and killer detect the burst synchronously (vector average): noise alone reads as no
    burst, no noise bias. Test: `weak_burst_acc_range_and_synchronous_killer`.
39. [P2·17] Averaging ACC is aligned with the same filter run on the standard's burst pattern:
    saturation independent of sync mode, keying and ACC speed. Test: `acc_alignment_follows_keying_and_speed`.
40. [P2·13] Keyed lines without burst leave the oscillator at its frequency (PD_OFFSET is a share of
    the burst, no DC integrated). Test: `missing_burst_holds_oscillator_and_ident`.
41. KEPT [P2·22] Colorstripe raises saturation with the synchronous ACC (×1.24 / ×1.45), hue
    unchanged; phase-blind (average / peak) ACC ~1.0. US7545937, US6327422. Test:
    `colorstripe_moves_only_a_synchronous_acc`.
42. [P2·16] VIR correction limited to `vir_range` ±6 dB, `vir_hue_range` ±45°. US4344083. Test:
    `vir_correction_is_limited_to_its_range`.
43. KEPT [P2·16] VIR doubles saturation on VCR playback (×1.95: the playback comb halves the VIR
    chroma). US4400742, US4199779. Test: `vir_correction_is_limited_to_its_range`.
44. KEPT [v0.8.87] VIR target hue 0 (the knob only with *preference*); the colour knob is bypassed
    while VIR is locked. Test: `vir_corrects_hue`.
45. [P1·9] Chroma band-pass and demodulator low-passes follow `chroma_bw` / I / Q settings (−3 dB of
    the whole channel; I/Q: VSB band-pass, I 1.3 MHz < 2 dB); S-Video C not narrower. Test:
    `chroma_filters_follow_the_settings`.
46. [P1·14] Auto tint "Whole circle" moves greens toward cyan / blue (−I), not yellow; never
    collapses the circle. Test: `flesh_correction_pulls_toward_the_axis`.
47. [P2·21] Killer defaults `killer_hyst` 3 dB, `killer_delay` 2 fields: monochrome in heavy noise
    never turns colour on for a field. TDA3565 3.2 / 3.5 V; US4133002 RC killer. Test:
    `killer_ignores_noise_fields`; also `killer_hysteresis_and_delay`.
48. [P2·20] With the fast killer the status reports the field (on if any picture line coloured, plus
    the share). Test: `fast_killer_status_reports_the_coloured_share`.
49. [P2·44, P2·45] Status burst is a magnitude (V, ≥ 0) with a phase against the oscillator; SECAM
    not limited at nominal. Test: `burst_status_is_a_magnitude`.
50. [P1·21, P2·39] Component / RGB: `no_burst`; colour present = 16-px blocks with |U, V| > 1 %
    (finds a 40 × 40 logo). Tests: `colour_options_scope_and_status`, `component_colour_presence_finds_small_areas`.
51. KEPT [P1·37] NTSC-4.43 has no comb (fsc not a half-line multiple, as a real set): combs fall back
    to the notch, shown in status (`yc_fallback`, `yc_note`). Test: `colour_options_scope_and_status`.

## PAL
52. [P1·2] The PAL V-switch is a flip-flop toggled every line; the ident only corrects its phase.
    US4133002, USRE28823. Test: `pal_v_switch_is_a_flip_flop`. (v0.8.98, P3·11: the hold mechanism
    changed, entry 158.)
53. [P2·1] The PAL APC loop ignores the ±45° swinging burst (detector reference switched ±45° with the
    flip-flop = the averaging loop's result). US4133002. Test: `pal_burst_loop_ignores_the_swinging_burst`.
    (v0.8.98, entry 159: the swing follows the burst's own swing when that contradicts the flip-flop.)
54. [P2·1] The switched reference is used only while the ident confirms the flip-flop (`pal_id >
    PAL_ID_FLIP`; v0.8.98 of the ident after the ACC); otherwise the plain burst (v0.8.98: averaged over a
    line pair): no false lock 90° off. Test: `pal_loop_locks_from_any_start`.
55. [P2·2] An oscillator outside its hold range beats; the ident averages to ~0 and the killer cuts
    colour (ident not negated / rectified on a flip). Test: `unheld_oscillator_kills_the_colour`.
56. [P2·14] Without burst the ident holds (`pal_id_tau` 10 ms, `PAL_ID_FLIP` 0.05 — since v0.8.98 of the
    ident after the ACC); noise alone does not flip the V-switch. Test: `missing_burst_holds_oscillator_and_ident`
    (both halves).
57. KEPT [P2·14] In noise without burst the detector's noise random-walks the oscillator; the killer is
    the set's answer. no test.
58. KEPT [P2·13] `PALS/nob_pal.json` still drifts +30° in the lower half: the gate reads the cut burst
    tail (7 %, +31°) and the loop follows the only burst it gets. Full burst removal holds within
    0.5° (`missing_burst_holds_oscillator_and_ident`). no test for the drift itself.
59. [P1·33] PAL-D (`chroma_avg` on) is the PAL default (most sets since ~1970). Test:
    `colour_options_scope_and_status`.
60. [P1·31] `chroma_avg` acts only on PAL composite / S-Video (not component / RGB, not NTSC). Test:
    `colour_options_scope_and_status`.
61. [P1·38] Comb labels truthful per system ("Comb 2-line (NTSC 1H · PAL 2H delay)", "Comb 3-line
    (NTSC ±1H · PAL ±2H)"). Test: `colour_options_scope_and_status`.

## SECAM
62. [P1·6] Db / Dr line ident is a flip-flop corrected by the ident averaged over many lines
    (`secam_id_tau` 2 ms): no whole lines in the wrong colour in moderate noise. Test:
    `secam_ident_holds_in_noise`.
63. [P1·7] SECAM killer reads the synchronous ident, not porch peaks: B&W in noise stays B&W; weak
    carrier keeps colour to ≈ −20 dB. TDA9141 −23 dB. Test: `secam_killer_noise_and_level`.
64. [P1·16] SECAM chroma / luma aligned within 0.1 µs (encoder anti-bell with phase, BT.470; bell
    group delay per carrier). Test: `secam_chroma_luma_aligned`.
65. [P1·36] SECAM luma settings act (notch / no trap / ceramic trap, `y_roll`, `y_delay`,
    `secam_trap_bw`). Test: `secam_luma_settings_act`.
66. KEPT [P1·36] SECAM cannot comb: comb choices fall back to the notch, shown in status
    (`yc_secam`). Test: `secam_luma_settings_act`.
67. [P2·18] SECAM `chroma_bw` is −3 dB of the low-pass, same meaning as NTSC / PAL. Test:
    `secam_chroma_bandwidth_is_minus_3_db`.

## Luma / clamp / AGC
68. [P1·8] "None (AC coupled)" is a real AC coupling (`ac_tau`): blocks static DC, floats with APL.
    Test: `ac_coupled_input_blocks_dc_and_floats_with_apl`.
69. [P2·37] The AC coupling starts charged to a whole field's mean, V sync included. Test:
    `ac_coupling_starts_charged`.
70. [P1·23] Back-porch / sync-tip clamp has memory (`clamp_tau`), optional noise-adaptive slowing
    (`clamp_nf`). US4516042. Test: `clamp_memory_removes_noise_streaks`.
71. [P2·10] Adaptive clamp is not thrown by one line: the transient detector only keeps that line out
    of the noise measurement (2 lines, duty override). US4516042. Test: `adaptive_clamp_is_not_thrown_by_one_line`.
72. KEPT [P2·10] A 0.1 V step in 0.02 V noise takes ~58 lines with `clamp_nf` 1 (the patent's
    trade-off; 40–85 asserted, ≤ 16 without noise). Test: `clamp_memory_removes_noise_streaks`.
73. [P2·35] Back-porch clamp gate in the burst key (1 µs into it, whole subcarrier cycles: NTSC 9,
    PAL 12; ends ≥ 0.3 µs before active start). TDA2579C, TDA3565, TDA4670, US4811087. Test:
    `clamp_gate_spans_the_burst_and_rejects_hum`.
74. [P2·36] `clamp_tau` default 3 lines (hum −23 / −24 dB). US4811087 (no datasheet gives a consumer
    τ). Test: `clamp_gate_spans_the_burst_and_rejects_hum`.
75. [P1·13] Sync-tip clamp on component / RGB uses −300 mV sync. Test: `sync_tip_clamp_on_component_and_rgb`.
76. [P2·23] Sync-tip clamp is self-keyed (lowest 1 µs box, ±25 % line rate): holds black without H
    lock. Diode / peak clamp. Test: `sync_tip_clamp_holds_without_h_lock`.
77. KEPT [P2·23] Back-porch clamp on a torn picture gives dim, banded rows (flyback-keyed clamp). no test.
78. [P2·11] Sync-tip clamp level = tip − sync_level / agc: black right at any gain with the sync AGC.
    Test: `sync_agc_keeps_black_and_moves_gradually`.
79. [P2·12] Sync AGC is an RC (`agc_tau` 10 ms) over every H pulse, each line its own gain: smooth
    through the field. Test: `sync_agc_keeps_black_and_moves_gradually`.
80. KEPT [P2·12] The keyed AGC is not frozen in the vertical interval: copy-protection AGC pulses move
    it, gradually (~1 %). Test: `sync_agc_keeps_black_and_moves_gradually`.
81. [P1·11] ABL loop measures its own reduction (beam = bnom·yg + br·(1 − yg) + yo·ct·yg + yb). Test:
    `abl_measures_its_own_reduction`.
82. [P1·12] 0 % DC transmission shows every flat field at `dc_ref` (active pixels only, picture lines
    only, real-time τ). Test: `zero_dc_transmission_shows_every_flat_field_at_dc_ref`.
83. [P1·10] Peaking is a band boost at "Peaking centre" (delay-line aperture corrector), not a flat
    shelf. Test: `peaking_is_a_band_boost`.
84. [P2·33] Sharpness acts on component Y, not on RGB (inserted after picture improvement).
    TDA3505 / TDA4580. Test: `peaking_on_component_not_rgb`.
85. KEPT [P2·33] `y_delay` has no effect on component or RGB (documented). Test: `peaking_on_component_not_rgb`.
86. [P1·26] Luma resampling is band-limited (10-tap Kaiser sinc): flat to ≥ 5 MHz. Tests:
    `luma_resampling_is_flat_to_5_mhz`, `sinc_interpolator_is_flat_and_exact`.
87. KEPT [P1·26] Colour planes (≤ 1.5 MHz) keep linear interpolation. no test.
88. [P2·32] Luma resampler has its anti-alias cut at the pixels' Nyquist: no folding above 6.75 MHz
    (a real set attenuates, never folds). Test: `sinc_cut_does_not_fold_above_the_output_nyquist`.
89. [P1·24] Luma notch is a 4th-order band-stop (`notch_bw`), keeps luma toward ~3 MHz, rings only
    after edges (causal). US4677462. Test: `chroma_filters_follow_the_settings`.
90. [after v0.8.93] `notch_bw` default 1.0 MHz: ±0.5 MHz ≥ 12 dB down, no hard hanging dots on colour
    edges; some residue at sharp edges is realistic. US4677462, AN9644. no test (default not asserted).
91. [P2·19] The composite luma delay line matches the luma filters' delay (notch, ceramic trap,
    roll-off): luma edge where the S-Video one is. Test: `luma_delay_line_matches_the_luma_filters`.
92. KEPT [P2·19] Chroma filters are zero-phase (symmetric FIR) and combs have no luma delay; the
    luma delay compensation is built on that. Test: `luma_delay_line_matches_the_luma_filters`.
93. [P2·34] Clamp / coupling params grouped under *DC restore / ABL*; labels name input clamp vs tube
    coupling (keys unchanged). no test.

## VBI
94. [P1·18] Teletext reception is level-independent (run-in tone coherence, framing + Hamming decide).
    Test: `teletext_level_independent`.
95. [P2·9] A teletext packet needs the framing code 0x27 in this and a recent frame: RF noise is no
    service. US4638497. Test: `teletext_noise_is_no_service`.
96. [P1·30] Captions erase on loss of the line-21 waveform (`cc_loss` 1.5 s), of data (`cc_erase` 16
    s) and on input change. 47 CFR 15.119(f), Zilog Z86229. Test: `cc_erased_on_loss_of_data`.
97. [P2·8] Line 21 needs a qualified run-in (coherence ≥ 0.15, phase halves ±60°, amplitude, pedestal,
    start bits): noise is never caption data. Test: `cc_noise_not_data`.
98. [P1·18] VITC presence threshold 0.1 of white; the sync-pair check decides (v0.8.98: presence also needs a
    good CRC, entry 183). Test:
    `vitc_and_teletext_round_trip` (round trip only; the threshold itself is not asserted).
99. [P2·38] TV Composite out "VBI data" passes the received VBI (frame-synchroniser VBI pass; SCART
    pin 19); the out encoder's own VBI generators are off. Test: `vbi_passed_on_to_composite_out`.
100. KEPT [P2·53] VCR forward search shows VITC advancing at 1× (constant-lag model: no tape ahead of
     the record head); reverse search runs backwards at ×N. no test.

## Inputs / presets / modules
101. [P1·17] The selected connector is decoded with what is patched (open pin = 0 V); no fallback to
     Composite. Test: `partly_patched_input_decodes_its_own_pins`.
102. [P2·42] An open Composite jack is reported ("Composite: Video not connected"). Test:
     `open_composite_jack_reported`.
103. [P2·43] Receiver-tab hints per case (composite open, sync pin open, Y alone, colour pins open).
     no test.
104. [P2·40] A preset defines the TV fully (missing keys → defaults); with `tv_settings_in_nodes` the
     TV node wins, older presets: only the keys "receiver" names. Test: `receiver_keys_and_system_names`.
105. [P2·41, P1·41] System names via `System::parse` (labels, short forms, prefixes); unknown → keep
     system + warning. Tests: `receiver_keys_and_system_names`, `system_parse_aliases`.
106. KEPT [v0.8.90] Every TV's settings are its node params; presets still write "receiver" for older
     versions. Test: `output_keys_and_main_tv_settings`.
107. [P1·39, P2·46] simtest PSNR against the real pattern, computed from the picture written to
     `--out`. no test.
108. [P1·40] simtest builds the Standard after the preset; `--sys` overrides it. no test.
109. [P2·47] Source framing (Fit / Fill / Stretch) applies to still files from `--set` / presets.
     no test.
110. [v0.8.95] Receiver randomiser skips `input` and `TV_OWN` (v0.8.98: ordered pairs, entry 188); draws around the default (N(0, 0.35·d),
     uniform with probability d²). no test.

## Display / presentation
111. [P1·42] simtest `--screen` writes the screen picture (fields_out, fades). Test:
     `headless_screen_snapshot_fades`.
112. KEPT [P1·42] TV Composite out / Decoder R, G, B carry the decoded picture (`dec.frame` — since v0.8.98
     its frame-store copy `pair_frame`, entry 179 —, no phosphor
     fade), not the CRT screen. no test (`tv_composite_out_reencodes_its_picture` covers the
     re-encoding only).
113. [v0.8.96] Screen pictures by time, one per nominal field period; locked V = the per-set-field
     pictures byte for byte. Test: `screen_by_time_locked_is_per_field`.
114. [v0.8.96] Rolling / off-rate V: 2 pictures per frame, none a repeat. Tests:
     `screen_by_time_off_rate_v`, `rolling_picture_is_not_repeated`.
115. [v0.8.96] A fast V's third pass over a row replaces the oldest pass, it does not add light (12 %
     fast V no brighter than locked). Test: `headless_screen_snapshot_fades`.
116. KEPT [v0.8.96] Slow motion keeps one picture per set field (beam follows each field). no test.
117. KEPT [v0.8.96] Display default *Weave (every field)*; *Weave (frame pairs)* updates once a frame
     by design. no test.
118. [v0.8.97] Screen pictures carry row ages (newest line or line leaving the window). Test:
     `screen_row_ages`.
119. [v0.8.97] Beam scan advances evenly per refresh (165 Hz), whole fields when locked in Auto. Tests:
     `beam_scan_is_even_at_165`, `auto_stays_whole_when_locked`, `beam_scan_receiver_pictures`.
120. [v0.8.97] Back from slow motion the refresh estimate is kept (no 60 Hz assumption). Test:
     `restart_keeps_the_refresh`.
121. KEPT [v0.8.97] A late field: the beam waits, no catch-up burst; the main queue (8 fields) is not
     chased. Test: `beam_waits_for_a_late_field`.
122. [v0.8.97] Pictures without ages (frame pairs, capture card) go in whole; `scan_pres` appended
     (presets without it load Auto). Tests: `beam_whole_pictures_and_bob`, `capture_rate_conversion`.

## Encoder / devices
123. [P2·48] Encoder colour-difference pre-filters meet FCC 73.682(a)(20)(iii) (I/Q) and BT.470
     (PAL U/V, SECAM). Test: `chroma_prefilters_meet_the_standards`.
124. [P2·49] TBC velocity compensation takes burst steps of any size; a line without a usable next
     burst carries the previous velocity. Test: `velocity_compensation_takes_large_steps`.
125. [P2·50] VCR "Same as output standard" = the record deck's native system (÷4 decks record ÷4).
     Test: `same_as_output_follows_the_record_deck`.
126. [P2·51] Studio switcher VBI data follows the programme source (`vbi_mode`, or blanked); "A
     (bypass)" stays a bypass. Vision-mixer practice. Test: `vbi_data_follows_the_programme_source`.
127. [P2·52] U-matic low band luma 3.2 MHz: no teletext (S-VHS passes). Sony VO-9600, EP0123959. no test.
128. [P2·54] SDR positive-modulation TV AGC default "Black level (gated back porch)"; "Peak white" slow
     option. US 5272531, TDA9812. no test.
129. KEPT [P2·54] The SDR demo presets' 0.1 MHz opposite-band cutoff and ~0.1 V porch tilt (software-SDR
     mistuning); presets left as they are. no test.
130. KEPT [v0.8.86] RF video amplifier loss acts on the picture part of each line only (whole-line
     tilted sync); supply-ripple IF gain 1.5 %. Tests: `video_amp_streaks_picture_not_sync`, `ripple_hums`.

## Pass 3 (rx_findings3.md): loop risks
131. P3·1 (525-line noise dead zone): fix inside the slicer must keep the per-line levels and weak-sync
     goals (entries 24, 26: P2·4, P2·24) and entries 7, 27. Guards: `separator_follows_hum_and_dc_wander`,
     `weak_sync_is_sliced_at_once`, `crushed_sync_on_dark_picture_locks`, `sync_survives_heavy_noise`.
132. P3·12 (ident error drags loop / ACC): keep P2·1 — the PAL loop ignores the swinging burst and has
     no false lock (entries 53, 54). Guards: `pal_burst_loop_ignores_the_swinging_burst`,
     `pal_loop_locks_from_any_start`.
133. P3·11 / 13 / 14 (flip-flop sticks): the goal stays P1·2 (toggle every line, ident only corrects
     phase) with P2·2 and P2·14 (entries 52, 55, 56); only the hold-while-negative mechanism may change.
     Guards: `pal_v_switch_is_a_flip_flop`, `unheld_oscillator_kills_the_colour`, `missing_burst_holds_oscillator_and_ident`.
134. KEPT P3·22 (chroma pre-ringing): zero-phase chroma + luma delay compensation is P2·19's design
     (entry 92). Guard: `luma_delay_line_matches_the_luma_filters`.
135. KEPT P3·23 (VCR + TBC hue jitter) unless evidence: P2·49's velocity compensation (entry 124)
     causes it. Guard: `velocity_compensation_takes_large_steps`.
136. P3·2 vs P3·30 resolved by owner rule 4: the screen gives even, eye-integrated brightness on
     rolling / off-rate pictures; a shorter (P22) persistence must not bring back bands or flicker.
     Keep entries 17, 18, 113–115.
137. P3·7 (torn picture stands still): keep P2·7 and P2·27 (fast AFC out of lock and in vertical
     blanking; entries 28, 29). Guards: `slow_afc_catches_fast_while_out_of_lock`,
     `afc_fast_in_vertical_blanking_straightens_the_top`.
138. P3·3 (summed light clipped): fix must keep entry 18 (paired lines keep mean brightness).
139. P3·4 / P3·5: keep entry 14 (never worse) and entry 9 (digital stays ideal line-locked).
140. P3·6: keep entry 24's porch-impulse slew limit. P3·8: keep entries 7, 26 (~130 mV crushed and
     30–64 % weak sync lock).
141. P3·9: keep entry 113 (locked = per set field, byte for byte).
142. P3·17: keep entry 47 (3 dB hysteresis, 2-field delay). P3·18: keep entry 33 (fixed fractional
     comb delay). P3·20: keep entry 35 (stable at every setting).
143. P3·24 / P3·25: keep entries 39 (ACC alignment) and 78 (reference ÷ AGC at the wire).
     P3·27: same principle as entry 69 (coupling starts charged).
144. P3·26: keep entry 73's gate (burst key, whole cycles). P3·29: keep entries 86, 88 — a video-amp /
     CRT-driver roll-off is a separate stage with its own parameter; the resampler stays flat to 5 MHz.
145. P3·35 / P3·36: keep entry 99's principle (pass the received VBI, never insert own data).
     P3·38: keep entries 95, 98. P3·39: keep entries 128, 129.
146. P3·37 (range clamping): keys unchanged (rule 3); clamping values on load is allowed.
     P3·43: keep entry 110 (skipped keys).

## Pass 3 fixes, batch 1 (v0.8.98: sync / screen; P3·1–10, 30)
147. [P3·1] No keying (black level / amplitude / AGC reading) nor H count through the vertical sync
     (6 lines from the V integrator's trigger or a broad pulse): a real separator keys from the line
     oscillator, inhibited during V (TDA2579), not from every pulse. Noise-split pieces of broad pulses no
     longer run the levels down (525-line white noise 0.6–0.8 × sync, RF 17.5–19 dB, stays locked; Fixed
     filter loses at ~15 dB as labelled; 0.7 V rms 0.90 → 0.97). Test:
     `noise_split_broad_pulses_do_not_key_the_levels`.
148. [P3·2, P3·30, rule 4] Screen by time, V not in step (rolling / off-rate / 50 Hz on 525): each row's
     brightness = the eye's integral, g(τ) = |[t, t + D) ∩ [T − 2P, T)| / D, D = this + previous set
     field (exactly P / P_v for any instant); detail = the box's newest two passes, scaled. Locked (in
     step): unchanged box (entry 113 byte for byte). Fast V counts as locked (entry 115 kept: no
     brighter). Not for the first pictures (field lengths unknown). Test: `rolling_picture_is_even_to_the_eye`;
     guards `screen_by_time_locked_is_per_field`, `headless_screen_snapshot_fades`.
149. [P3·30] `persist_ms` default 1 ms (P22 1/e: Y2O2S:Eu ~0.2 ms, ZnS:Cu ~10 µs, ZnS:Ag ~1 µs,
     US5760542); was 15 ms. With entry 148 no bands come back. Test: `rolling_picture_is_even_to_the_eye`.
150. [P3·3] Row light above full white is not clipped: the excess spreads half to each neighbour row
     (the spot), mean kept (white 240p / il_pair 100: 255, was 127.5); keeps entry 18. Test:
     `paired_white_keeps_its_brightness`.
151. [P3·4] Studio gate: a pulse the gate touched within the slicer filter's reach of its leading edge
     (or during it; not broad pulses) is not used for timing (flywheel coasts). Quality ≥ 0.75 tears no
     more rows than 0.5 with impulses (entry 14). Test: `impulse_hit_pulses_are_not_timed`.
152. [P3·5] Digital (ideal) timebase: the line still starts on the nearest pulse (entry 9); a pulse > 1 %
     of a line off the expected time moves the next expectation halfway and the period ≤ 2 % of a line:
     one false pulse costs one line. Test: `impulse_hit_pulses_are_not_timed`.
153. [P3·6] Separator level following: the slicing level moves with the keyed black level's shift (one
     time constant); `sep_clamp` accepts a smooth ramp of the minima (step scatter < min(10 % span,
     20 mV)); its drop margin stays 30 % of the sync (10 % let a strong EQ's undershoot shift the levels);
     a keyed separator (q ≥ 0.5) moves black and slice with a rising tip on a rising ramp (V interval). 200 mV NTSC / 300 mV PAL hum with harmonics:
     typical set locked. The cheap separator (q < 0.5, not keyed) keeps entry 25. Tests:
     `separator_follows_strong_hum_with_harmonics`, `separator_follows_hum_and_dc_wander`.
154. KEPT [P3·7] A picture torn by an H hold beyond the hold range stands still: the out-of-lock fast φ1
     loop re-phases on the equalising pulses every field, as TDA2579 / TDA2595 do. A real set gives "a
     more-or-less stable torn picture" (repairfaq.org TV FAQ, sync problems: incorrect lock); "drifts
     smoothly" is a missing sync. no test (repro: rx_findings3 item 7).
155. [P3·8] `sync_min` (new, 50 mV, TDA2579C pin 5 0.05…1 V): the slicer's least hysteresis 0.45 ×
     it, and an H pulse less than 0.9 × it (less 3σ) deep below its porch window and less than twice that
     below its front porch is not separated (a sync deep below its front porch — a strong EQ's undershoot
     in the porch window — is kept). 14–49 mV no lock (digital 14 / 29 mV h ≤ 0.25),
     57 mV locks; weak sync 30 % (86 mV, entry 26) and crushed 0.1 V (entry 7) still lock. Test:
     `sync_below_the_chip_minimum_is_not_separated`.
156. [P3·9] Screen instants never go back (entering the step: the snapped instant skips a field if it
     would be ≤ the last + ½ P); in-step hysteresis 3 → 4 lines. Test: `screen_instants_never_go_back`
     (guard: the backward step was not reproduced before).
157. [P3·10] `il_mains_dev` label "(rms)" (OU walk). no test.

## Pass 3 fixes, batch B (v0.8.98: colour; P3·11–21, 23)
158. [P3·11, P3·13] PAL V-switch never sticks: the wrong-sign ident holds the flip-flop and, while held,
     the ident detector samples both swings (US4133002: "samples every pulse", the capacitor charges
     toward their mean): the ident goes to neutral and releases it (re-phased, or the cycle repeats).
     The level `PAL_ID_FLIP` is of the ident after the ACC (`pal_id · acc`; the ident detector is fed
     with the regulated burst). Before: the held flip-flop's ident read −sin(static error) (4.5–6.5° at
     90–150 ppm: killed for good); a 5 % burst never re-phased. The killer still reads the ident before
     the ACC (`killer_thr` unchanged). Test: `pal_v_switch_never_sticks`; guards entries 52, 55, 56.
159. [P3·12] PAL APC indifferent to a wrong flip-flop: while the ident confirms it the reference is
     switched ±45° (entries 53, 54), with the swing taken from the burst itself when that contradicts the
     flip-flop: `pal_ff`, the line pair's cross product (the burst turns −s·90° line to line) against the
     flip-flop, × (gk·acc)², over 3 lines, wrong below −0.7 → the other swing — only with the oscillator
     within 90° (pair in-phase > 0); beyond, the plain line pair (an unheld oscillator's beat keeps the
     ident ~0, entry 55; a −90° step with the break is pulled in). Unconfirmed: the plain detector averaged
     over two adjacent keyed lines with bursts within ±50 % (else no step). Break (`dl.json` delay step):
     V inverted only until the ident re-phases; oscillator and ACC unmoved (before: hue 62°, colour 0 then
     +26 %; now +5 % from the step's own −90° phase jump). Burst-less noise (`nob_pal.json`, 0.12–0.24 V):
     oscillator walk = batch A (rms 27.5 / 35.9 / 40.5 / 46.7° vs 27.5 / 35.9 / 39.8 / 43.9°); a line-pair
     detector alone had 62° at 0.2 V (each noise sample in two consecutive steps; the plain burst's
     signal is cos 45° of the switched one). Tests: `pal_v_switch_break_leaves_the_loop_alone`; guards
     entries 53–56.
160. KEPT [P3·14] PAL VCR still / slow / search: the deck breaks the V-switch sequence every field
     (US4258384: special playback alters the field order; PAL needs the chroma corrected — 1H delay or V
     inversion in professional VTRs — else a receiver demodulates wrong colour). The set re-identifies
     within its ident time (~110 lines at `pal_id_tau` 10 ms, needed for entry 55); the colour level is
     normal since entry 159. A deck-side correction would belong to the VCR module. no test (repro:
     rx_findings3 item 14).
161. [P3·15] VIR only with V locked (line 19 counted from the V sync), the reference checked on its
     70 IRE chroma pedestal, 50 IRE luminance and 7.5 IRE black references; present after 2 of the last 5
     fields, absent after 4 fields without (US4198651; was at once / 30 fields). Test:
     `vir_needs_a_locked_v_and_bypasses_the_hue_knob`; guards entries 42–44.
162. [P3·16] VIR in control without *preference*: the hue knob is out of the rotation (as the colour
     knob, entry 44). Test: `vir_needs_a_locked_v_and_bypasses_the_hue_knob`, `vir_corrects_hue`.
163. [P3·17] Fast killer aligned on the standard's burst / SECAM rest-carrier pattern (its filter run on
     `nomb` on every line): hysteresis as set (3 dB total: off < 8.4 %, on > 11.9 %), NTSC, PAL and
     SECAM; an unkeyed picture line reads no burst against the standard's: colour off. Keeps entry 47.
     Test: `fast_killer_keeps_its_hysteresis`.
164. [P3·18] Comb fractional delay through the 10-tap Kaiser sinc (`dsp::sinc_row`): only the phase
     error's loss (10 ns 0.986, 40 ns 0.806). Keeps entry 33. Test: `comb_delay_error_costs_only_its_phase_error`.
165. [P3·19] `y_roll` is the −3 dB point of its Q 0.6 section (`Biquad::lowpass_3db`). Luma delay line
     follows (entry 91). Test: `luma_roll_off_is_minus_3_db_at_its_setting`.
166. [P3·20] `apc_damp` acts below loop gain 1 (at 1 the loop is dead-beat); label / comment say so.
     no test.
167. [P3·21] Hue drift: two smoothing stages over `hue_drift_tau` (new, 60 s): no field-to-field jitter,
     amount = limit (rms 0.4 of it). Test: `hue_drift_is_slow`.
168. KEPT [P3·23] VCR + TBC line-to-line hue jitter: a direct-colour TBC corrects each line's chroma
     phase from that line's burst, and tape noise degrades that measurement (US4780770: burst filter "to
     suppress tape induced video noise which would degrade the phase error measurement"; random errors
     corrected line by line). Entry 124 (P2·49) kept. Guard: `velocity_compensation_takes_large_steps`.

## Pass 3 fixes, batch C (v0.8.98: luma / clamp / AGC; P3·24–29, 31–33)
169. [P3·24] The sync AGC sits ahead of the Y/C separation: the composite chroma gets the line's AGC
     gain as its burst does (the ACC reads the burst after the AGC; `decode_line` cg × agc). S-Video: C
     does not pass the Y wire's AGC (ACC and ident read C as it arrives; NTSC / PAL `line_params`,
     SECAM `line_params_secam`). Before: ×0.5 signal half the colour, ×1.5 one and a half; S-Video Y
     ×0.5 halved the colour. Keeps entries 39, 78. Test: `sync_agc_acts_on_the_chroma_too`.
170. [P3·25] AC coupling (clamp None) with the sync AGC: the no-shift reference is the bias after the
     AGC, at the wire `ac_ref / agc_at(t)` (all wires; same principle as entry 78). Before: NTSC ×0.5
     +66 codes, ×1.5 −31. Keeps entries 68, 69. Test: `ac_coupling_keeps_black_at_any_agc_gain`.
171. [P3·26] The adaptive clamp's noise detector (`clamp_nf`) does not sample the vertical interval
     (the lines above the picture by the set's own V): their porch window (to 0.3 µs before the
     picture, 10.1 µs on 625) may hold data — teletext's run-in from ~9.9 µs (EN 300 706 §6.3: 12.0 µs
     +0.4 / −1.0 to the penultimate run-in '1'). The noise is held over them. The clamp's own gate
     (burst key, entry 73) and calibration (entries 70–72) unchanged. Before: 100 mV hum, top 50 rows
     +2.2…2.6 codes with `clamp_nf`. The separator's porch window reads the same span; teletext on /
     off changes its picture by < 0.01 code (clean and 0.1 V noise): left alone. Test:
     `adaptive_clamp_ignores_vbi_data`.
172. [P3·27] The tube coupling (`dc_ratio` < 100 %) starts charged to the first field's picture APL
     (`Track::dc_apl` Option), as entry 69 for the input. Before: discharged (0 %): 196 / 230 at frame 2
     instead of 105. Keeps entry 82. Test: `tube_coupling_starts_charged`.
173. [P3·28] The saturation knob acts on the colour-difference signals ahead of the RGB matrix: not on
     the RGB input (TDA3505: "saturation control acting on the colour difference signals", contrast
     and brightness "operating on both the inserted and matrixed RGB signals"), unless `rgb_sat` (new,
     choice appended: "Yes (RGB matrixed to YUV)"); component as composite. Same rule in the ABL's
     beam current (`sat_knob`). Before: saturation 0 → grey RGB. Test: `saturation_knob_not_on_rgb`.
174. [P3·29] Video output stage (CRT driver) `crt_bw` (new, 5 MHz, 0 = ideal): 2nd-order low-pass Q 0.64
     (2 % overshoot), −3 dB at the setting, magnitude-matched (Vicanek) on the 13.5 MHz pixel grid
     (`Biquad::lowpass_matched_3db`, run as its impulse response, `crt_h`). TDA6107JF: 5.5 MHz small /
     4.5 MHz large signal (100 V p-p), 91 ns rise, 2 % overshoot; lower in circuit (flash resistor).
     After the RGB processor: every input, RGB too. Screen only (`dec.screen`: the light / `scr_frame`);
     `dec.frame` — the set's video outputs, TV Composite out, Decoder R, G, B — is before it, so entries
     86, 88 (resampler flat to 5 MHz, measured on the frame) and 112 hold. Before: the screen flat to
     5 MHz. Tests: `crt_driver_rolls_off_the_screen_only`, `matched_lowpass_follows_the_analog_stage`;
     guards `luma_resampling_is_flat_to_5_mhz`, `sinc_cut_does_not_fold_above_the_output_nyquist`,
     `peaking_on_component_not_rgb`.
175. [P3·31] SECAM keyed black level (separator levels, sync AGC) read in the burst key's gate
     (`level_window` = `clamp_window`: the zero-mean porch carrier averages out); the porch noise
     still in the breezeway (`porch_window`, around its own mean). NTSC / PAL unchanged. Before: the
     breezeway from 0.3 µs after the sync: a 1 µs sync edge +13 codes with the AGC. Test:
     `secam_agc_reads_the_porch_not_the_sync_edge`.
176. KEPT [P3·31] NTSC / PAL with a 1 µs sync / blanking edge (4× out of spec) and the AGC: −5 / −3 codes —
     the porch window ends 0.3 µs before the picture and reads the blanking's slow trailing edge. In-spec
     edges (≤ 300 ns) are exact. no test (repro: rx_findings3 item 31).
177. [P3·32] `clamp_tau_max` below `clamp_tau` acts as `clamp_tau` (the detector only slows the clamp);
     the label says "(at least the normal one)" (key unchanged). no test.
178. [P3·33] README: brightness 0 lifts black 1 % since v0.8.46 (sentence corrected). no test.

## Pass 3 fixes, batch D (v0.8.98: inputs / VBI / presets / modules; P3·34–46)
179. [P3·34] TV Composite out / Decoder module: a frame store of whole frames — `Decoder::want_pair`
     keeps `pair_frame` / `pair_vbi` = the woven frame and VBI lines when a frame's second field is
     complete (`last_field` 1; a non-interlaced signal every field). Both fields of one frame go out
     together, in order, one frame late, the VBI with them; chained TVs add a frame each (a frame
     synchroniser per TV). Before: the block-end frame (field 1 of n + field 2 of n − 1, order reversed
     on motion; VBI not delayed). Flash N (odd / even rows): direct 31 / 32; one TV 31 / 33 → 32 / 33;
     three TVs 31 / 35 → 34 / 35; Decoder 31 / 33 → 32 / 33; PAL 26 / 28 → 27 / 28; VITC 1:09 → 1:08
     (one TV), 1:06 (three). Entry 112 holds (decoded picture, not the screen). Test:
     `frame_store_pairs_the_fields_of_one_frame`; guards `vbi_passed_on_to_composite_out`,
     `tv_composite_out_reencodes_its_picture`.
180. [P3·35] Passed-on VBI chroma keeps its phase to its own burst under the output encoder's burst
     (`Encoder::rephase_vbi`): Δ from the received burst against the output line's subcarrier, PAL swing
     from the neighbouring passed line (burst turns ±90°), chroma demodulated (two one-cycle boxes) and
     remodulated (PAL V inverted when the swings differ). Only lines with coherent chroma (|Σw| ≥ ½Σ|w|,
     mean |w| ≥ 0.1 burst) and not already in phase: data lines (teletext, CC, VITC, WSS) pass sample for
     sample; SECAM untouched. Keeps entry 99 (received VBI, no own data). vsch0 + VIR downstream: yellow
     253/153/74 → 196/196/4 (direct 194/194/2). Test: `passed_vbi_chroma_follows_the_new_burst`.
181. [P3·36] Standards converter: its encoder's generators off (vits, cc, teletext, wss, vitc, vir,
     cp_mode) — no data of its own (entry 99's principle). New `vbi` (append, default off): the received
     VBI passed only between standards of the same lines, colour system and line length (frame-store
     pair, rephased as entry 180). conv_N2M CC "NTSC SYNTH…" → none; P2P / N2P teletext 100 % → none.
     Test: `converter_inserts_no_vbi_data`.
182. [P3·37] Every value from outside is limited to its parameter's range (`Param::clamp_value`:
     floats clamped, ints / choices rounded and clamped, toggles 0 / 1, non-finite keeps the value) in
     `ParamSet::set`, `copy_values`, preset `apply_set` (modulation was already clamped). Keys
     unchanged (rule 3). `peaking_detail` clamps its centre to 1–4 MHz (non-finite: 2.5): no crash at
     any value (peak_freq 0 → capacity overflow, 0.02 → index out of bounds before). Tests:
     `preset_values_are_limited_and_unknown_modules_named`, `peaking_is_safe_at_any_centre`.
183. [P3·38] VITC present only after a word with a good CRC in the last 2 s (the per-group re-timing
     manufactures sync pairs on any data with edges); once present, a sync-paired line with a bad CRC
     is a damaged VITC line, else it goes on to the teletext check. Entry 98's 0.1-of-white threshold
     unchanged. 625-line VCR playback with VITC off: `vitc_ok` Some(0.0) → None (SECAM-L, D/K, PAL-B/G,
     I); VITC on through the VCR: 100 %. Test: `smeared_teletext_is_not_vitc`; guard
     `vitc_and_teletext_round_trip`.
184. [P3·39] SDR positive-modulation black-level AGC: the porch gate is keyed by the line timing — a
     flywheel (gain 0.1 per line, ±hsync/2 capture) on each line's tip centre (the middle of the run of
     16-sample boxes below a fifth of the way from the lowest box to the line mean) — as US 5272531's
     gate from a sync separator / H PLL; before, the porch was read from each line's first lowest box,
     anywhere along a flat tip (gate inside the tip). sdr_pos −55 dBFS: mean 132.7 → 126.1 (clean 126),
     row SD 2.15 → 0.36; sdr_posN clean row SD 1.69 → 0.08. KEPT: in heavy noise (−35 dBFS) the rows
     still streak (~2 codes) and the picture darkens a few codes: a fast keyed AGC reads a short porch
     each line (the patent: "a quick time constant", line by line) and an envelope detector's output
     rises with noise. Entry 128 (default) and 129 (demo presets' tilt) kept: demo presets' mean
     unchanged (v_clean 131.1 → 131.0, row-to-row SD 0.36 → 0.25). Test:
     `sdr_black_level_agc_is_keyed_by_the_line_timing`.
185. [P3·40] A preset module of an unknown kind is left out with its cables and named in the load
     warnings (`patch_from_json_warn`; app status line, simtest "warning:"). Test:
     `preset_values_are_limited_and_unknown_modules_named`.
186. [P3·41] Receiver-tab hint, S-Video C alone: killer on → "a black screen" (no sync, no burst keyed,
     the killer cuts the chroma); killer off → torn rolling chroma. no test.
187. [P3·42] `DecoderStatus::v_div`: signal fields per set field while V locked (2 = triggered by every
     second V sync); `v_text()` "locked to every 2nd field (half rate)" in the app's status lines.
     v_free 80 / hold 38 / range 24: v_div 2. The behaviour itself is realistic (a triggered oscillator
     free-running near half rate) and kept. Test: `v_locked_to_every_second_field_is_reported`.
188. [P3·43] Receiver randomiser keeps entry 110 (toggles / lists fully random, input and TV_OWN
     skipped) and swaps a crossed pair a set orders (`RX_ORDERED`): afc_sens_slow ≤ afc_sens_fast,
     afc_sens_slow ≤ afc_sens (TDA2579 2 / 5 / 3 kHz/µs), abl_attack ≤ abl_release, acc_attack ≤
     acc_tau, clamp_tau ≤ clamp_tau_max. Before at damage 1: 49 % / 12 % / 22 % crossed. KEPT: V hold
     unconstrained (free-running above the field rate 11–29 % of draws = a mis-set hold knob that
     rolls the picture). Test: `random_settings_keep_ordered_pairs` (`--bin ntsc_synth`).
189. [P3·44] Switcher `drift` default 0.003 Hz (B ~50 ppm off: a free-running consumer source, its
     subcarrier ~180 / 220 Hz off, held by a receiver's colour loop, apc_hold 800 Hz); was 0.05 Hz
     (830 ppm, 3 / 3.7 kHz: colour killed on every TV — no colour source is that far off). sw_unl
     (drift 0.05 stored) unchanged; B with 0.003: colour on, burst 0.141. no test.
190. [P3·45] Delay module: time 0 is no delay (the tap is the input itself), below one sample
     interpolated with the last sample; was clamped to ≥ 1 sample. Test: `delay_time_zero_is_no_delay`.
191. KEPT [P3·46] VCR `tape_colour` not matching the signal (NTSC rotation on any PAL, PAL rotation on
     NTSC, MESECAM on PAL / NTSC) kills the colour — on PAL-B/G as on PAL-I / N / M (the finding's list
     was incomplete). The playback crosstalk comb assumes the tape system's line-to-line chroma phase;
     PAL's quarter-line offset under NTSC processing cancels the burst on alternate lines. Real decks:
     the wrong colour system plays black and white (digitalfaq forum, NTSC tapes in a PAL deck); NTSC /
     PAL-M VCRs detect the incongruent CH-1 rotation to switch systems (US5631996). no test.

## Owner reports after v0.8.98
192. [v0.8.99] "Keep sync pulses" / "Keep sync + blanking" tell sync from picture by pulse width
     (runs below −0.1 V ≥ spl/64 ≈ 1 µs), not level alone: saturated chroma troughs in the active
     line are picture. Source: sync separators slice by width (equalising pulse 2.3 µs vs half a
     subcarrier cycle 0.14 µs). Test: `keep_sync_ignores_chroma_troughs`.

## Radio-waves module (v0.9.x; design `scratchpad/rf/RF_DESIGN.md`, `src/rf/`)
Owner decisions (RF_DESIGN §I) are binding: true 2D, vertical polarisation only (TMz), absolute
levels with environmental noise (P3), drag-only motion. Tests: `cargo test … --lib -- rf_`.
193. [P1] 2D free space: A = ½H0^(2)(kρ) terminal to terminal (2D Friis P_r/P_t = G_t G_r λ/(4π²ρ),
     isotropic width λ/2π); 10 dB per decade, power ∝ λ. 0 dBFS at 100 m: −29.07 dB at 61.25 MHz.
     H0 by series (x ≤ 12) and the Hankel expansion to its smallest term (< 1e-10, SciPy values);
     ρ clamped at 0.05 λ. Tests: `rf_hankel_matches_scipy`, `rf_free_space_level_and_slope`,
     `rf_free_space_channel_matches_h0`.
194. [P1] Vertical only (owner I.6): every coefficient takes `Pol` (`#[non_exhaustive]`, only `V`);
     Γ_TE, the hard wedge and horizontal antennas (#8, #9) are not built. The Brewster test of B9.3 is
     TEz and is not run. no test (API only).
195. [P1] Materials ITU-R P.2040-3 Table 3 (a, b, c, d; MathWorks listing), plus plywood, water
     (81 / 0.01 and 5 S/m) and custom ε_r / σ; below 1 GHz extrapolated (the Recommendation: not hard
     limits except the ground types) and reported by `extrapolated`. Metal is PEC (Γ = −1, T = 0,
     opaque). Test: `rf_materials_follow_itu_p2040`.
196. [P1] Thin walls are slabs about their centre line: P.2040 R / T re-referenced by e^{+jk0 t cosθ}
     (rays go straight through, the image is about the centre line). Matches an independent
     characteristic-matrix slab to 1e-12, R = 0 at the half-wave resonance at 0° and 60°. Blocks are
     impenetrable half-spaces. Tests: `rf_slab_matches_matrix_and_resonance`,
     `rf_wall_reflection_and_transmission_match_closed_forms`.
197. [P1] UTD F(X) as the GPU will evaluate it: small-argument form below 0.01, 256-entry log table
     to 20, asymptotic form above (|error| < 1.3e-5). The design's 0.3 / 10 switch points leave
     5e-3 / 2.4e-4 (measured). Test: `rf_utd_f_piecewise_matches_exact`.
198. [P1] Wedge: KP 2D D (β0 = π/2) with Luebbers' face coefficients; penetrable wall ends and
     L-junctions scale the incident-boundary terms by (1 − T) (Burnside–Burgener). Default
     `LossyWedge::Reciprocal`: R0 at (φ' + π − φ)/2, Rn at (π + φ − φ')/2, T at (φ + φ' − π)/2 — equal
     to Luebbers' angles on every shadow boundary, symmetric under φ ↔ φ' (Γ(ψ) = Γ(π − ψ)), so the
     channel is reciprocal as a real one is; the published form is kept as an option (asymmetry 3.3×
     in the test case). Tests: `rf_reciprocal_wedge_heuristic`, `rf_reciprocity_with_diffraction_and_antennas`.
199. [P1] UTD against exact references: PEC half-plane vs the eigenfunction series ≤ 0.03 dB at
     1.5–5 λ, right-angle wedge ≤ 0.06 dB; incident shadow boundary −6.12 dB (−6.02 asymptotically, the
     face terms add 0.1 dB at 200 λ), no jump (< 1e-3 dB) across either boundary. Knife edge: a
     black (absorbing) screen matches Fresnel–Kirchhoff within 0.05 dB for ν ∈ [−2, 2]; the PEC screen
     differs up to 0.6 dB in deep shadow (its face-reflection terms: Kirchhoff is not a PEC solution) —
     kept, the PEC result is the physical one. Tests: `rf_half_plane_utd_matches_exact_series`,
     `rf_right_angle_wedge_matches_exact_series`, `rf_shadow_boundaries_are_continuous`,
     `rf_knife_edge_matches_fresnel_kirchhoff`.
200. [P1] Diffracted paths use the leading-order incident wave ½√(2/(πks'))e^{jπ/4} (UTD's own form):
     with the exact H0 the 1/(8kρ) term sits on one side of the edge only and swapping TX and RX
     changed H by ~4e-4. Test: `rf_reciprocity_with_diffraction_and_antennas`.
201. [P1] A diffracted path within 1e-9 rad of a shadow boundary takes the boundary's side from the
     geometric-optics path the tracer found or did not find (`Ev::D::side`), not from rounding of its
     angles: test points exactly on the ISB / RSB erred by the half field (2.6 dB) before. Test:
     `rf_half_plane_utd_matches_exact_series` (its 5° grid hits both boundaries).
202. [P1] Path search without reception spheres: every unique reflection sequence (FNV-1a lanes,
     bases 1373 / 7919) of a ray tree is a candidate for every target, the image method decides.
     Corridor of two PEC (and concrete) walls, 16 reflections, 2^16 rays: exactly the 33 analytic
     image paths, no duplicates, no collisions, delays to 1e-9 m. Test: `rf_corridor_image_set_is_exact_and_unique`.
203. [P1] Diffraction: vertices are targets of the TX trees (≤ 2 reflections), then sources of their
     own fans. Limits apply per chain between fixed points (TX, vertex, RX): ≤ `diff_incident_refl`
     (2) reflections and ≤ `max_trans` transmissions on each side, as the fans and their beams apply
     them; the path set is then the same in both directions. Test: `rf_reciprocity_with_diffraction_and_antennas`.
204. [P1] The amplitude cutoff (−120 dB) is applied exactly to the final paths (isotropic ends, f_ref);
     trees prune on estimates, fans 20 dB lower. Otherwise which end launched the rays decided
     which weak paths existed. Test: `rf_reciprocity_with_diffraction_and_antennas`.
205. [P1] Beams: adjacent records of one branch (`next`) form quads; where their ends hit different
     primitives the exact boundary ray through the obstacle's vertex is inserted (bisection snapped
     to the endpoint). The beam field (CPU heatmap form) equals the refined paths' field to 1e-6 dB
     (specular) / 1.2e-2 dB (with fans) at 150 random points. Test: `rf_beams_tile_and_match_paths`.
206. [P1] Antennas: 2D MoM of line currents, Z_mn = 73·H0(kd), Z_mm = 73 + jX (Schelkunoff),
     passive rods 73·(J0(0) − jY0(ka)) — Re = 73 keeps input power = radiated power (checked to 1e-6);
     pattern per unit forward wave √(η·73)·F(φ) carries mismatch and phase. Yagi reproduces the
     design measurement (61 / 67 / 73 MHz: 3.1 / 6.1 / −6.9 dBi2D, F/B −0.2 / 12 / −8.3 dB); dipole
     omni and 73 Ω at resonance. Tests: `rf_antenna_power_is_conserved`, `rf_yagi_matches_design_measurement`,
     `rf_dipole_is_omni_and_matched_at_resonance`.
207. [P1] LPDA defaults τ 0.93, σ 0.12, 150 Ω crossed feeder, open at the back, balun 2 (150 → 75 Ω),
     elements from 1.25 f_hi down to f_lo / 1.25: the flattest of a scan of τ 0.8–0.93, σ 0.06–0.18,
     50–150 Ω (2D MoM): 54–108 MHz 5.2–7.8 dBi2D, F/B ≥ 17.9 dB, |Γ| ≤ 0.43. Real VHF LPDAs: ±1 dB,
     VSWR < 2; the 2D model's stronger (1/√r) coupling leaves more ripple. Test: `rf_lpda_is_flat_over_two_to_one`.
208. [P1] Pattern LUTs refine their frequency grid by bisection until linear to 0.3 % of the peak
     (≤ 2^10 per coarse interval), and a pair's coefficient grid is the 33 coarse points plus those:
     a 6-element Yagi changes within 2 MHz, the lossless LPDA has a ~30 kHz resonance at 73.44 MHz;
     33 fixed points erred by 88 % / 16 % of the peak. Test: `rf_pattern_lut_matches_direct`.
209. [P1] Time limiting keeps 32 taps before t = 0 (`TimeLimit::pre`, 8-tap rising taper): a
     band-limited impulse rings before its delay, and cutting at t = 0 (design C6.3) put 0.3 dB ripple
     into H for short paths. The FIR carries a bulk delay of `pre` samples (0.6 µs at ×3 PAL) that P3
     must account for. Impulse arrival τ·fs ± 0.003 samples; H within 0.05 dB / 0.4° of the exact one
     in the inner 80 % of the band. Test: `rf_impulse_arrives_at_tau`.
210. [P2] Band cables carry absolute power (owner I.9): the complex envelope in √mW, rms-normalised
     (mean |x|² = mW; a carrier of P dBm has |x| = 10^(P/20)). The SDR maps it with its front end:
     `ant_fs_dbm` −10 dBm reads 0 dBFS at RF gain 0 dB (an SDR's ADC full scale at its antenna jack;
     HackRF: −5 dBm is its damage limit), `ant_db` an external amp / attenuator; its transmitters
     leave Band out at `tx_fs_dbm` −10 dBm for 0 dBFS (within a HackRF's TX gain range, 5–15 dBm
     max at VHF; equal to the RX full scale so a direct cable is unity). Source: HackRF FAQ. Tests:
     `sdr_band_tone_is_received_at_its_frequency_and_level` (−40 dBm → −30 dBFS ± 0.02 dB, RX 2
     ± 0.3 dB, every band width, NTSC / PAL, +6 dB antenna gain), `sdr_band_out_is_the_clean_transmitters`.
211. [P2] Band in is the antenna jack: summed into the band after the transmitters and before
     everything the receiver adds — the tuner error moves it like a station (rotation by lo_shift),
     then spurs, impulses, multipath, LO phase noise, LNA IIP3, ADC. The SDR's per-transmitter
     fading does not act on it (propagation is the radio world's). Tests: as 210 (20 ppm moves the
     carrier by −20e-6 × the LO), `sdr_band_out_into_band_in_equals_own_transmitters`.
212. [P2] A band of another rate or centre is resampled, not rejected (design D1.2's goal), by a
     fast-convolution resampler instead of D1.2's time-domain polyphase + rotation: rotating after
     a ×4 → ×2 decimation loses the part of the band that the centre offset brings in, and a sharp
     time-domain filter at 12 × fsv costs ~10³ MACs per sample. One block per TV line (overlap
     p = 114 / 144 video samples, frames are whole lines: no FIFO), Kaiser 80 dB kernel time-limited
     to p samples, integer-bin shift with exact block phases, residual ≤ 7 kHz as the carrier
     rotation. Ideal anti-alias: nothing from outside the reader's band (transition ≈ 0.6 MHz inside
     each edge); Real: the SDR's own anti-alias response at the true frequency, beyond the band it
     folds in (as its transmitters beyond the band do). That path is p/2 video samples late (3.98 /
     4.06 µs, about a real IF filter's delay); the same-band path is not delayed. Tests:
     `rf_band_resampler_keeps_level_and_images_are_small` (×2/×3/×4 every pair, ±0.01 dB,
     residue < −70 dB, delay phase < 1e-3 rad), `rf_band_outside_tones_cut_or_folded`.
213. [P2] A band cable between standards carries nothing (a band's rate is R × its standard's and the
     frame clocks differ) and is drawn red with "different standards: no band". Tests:
     `rf_band_other_standard_is_silent`, `rf_band_cable_between_standards_is_silent`.
214. [P2] Band out (choice 0, default) is the transmitters' clean sum: no fading, tuner error,
     anti-alias attenuation, noise or front end (those are the SDR's receiver's); a transmitter set
     beyond the band sits at its edge, as the ideal receiver places it. When nothing differs (no
     fading, ideal filter, no tuner error) the received sum less the noise is used (≤ 1e-6 of the
     peak; nothing of the receive path changes). Choice 1 re-sends the ADC's band at `tx_fs_dbm`.
     Loopback Band out → Band in vs the reader's own transmitters: band rms 5e-6 (ppm 0, ≤ 1 LSB of a
     16-bit ADC) / 6e-5 (20 ppm: the two paths' f32 block phasors drift apart), TV receiver output
     2e-6 / 2e-5 V rms — not the design's 1e-6 (float rounding of two sums; −84 dB at worst). Tests:
     `sdr_band_out_into_band_in_equals_own_transmitters`, `sdr_band_out_is_the_clean_transmitters`.
215. [P2] Kinds never mix: a band output only into a band input, never into a modulation jack
     (`Patch::connect` refuses, `sanitize` drops, the engine ignores); a band cable has no coax model.
     Both SDR band ports have the key "band" (design: `band_out`) so bypass passes Band in to Band
     out, as a bypassed device passes its input. Band modules are frame-only (loops through them
     close after one frame). Test: `rf_band_cables_through_the_engine` (carrier −30 dBFS through
     SDR → SDR, through a bypassed SDR, in a loop; mismatches refused / dropped).
216. [P2] Backward compatible: Band in is input 16, Band out output 3, the four settings appended
     with defaults; cables keep their ends (by key, index, pre-v0.8.30 map). Unpatched, the SDR is
     bit-identical: 212 + 13 regression patches unchanged. Test: `rf_band_old_patches_load_unchanged`
     (and the regression scripts).
217. [P3] The SDR's transmitters (design D3) live in `patch/modules/rf_tx.rs`, shared by the SDR and
     the RF field's built-in modulators: `prepare_video` / `prepare_audio` (the per-frame work, moved
     verbatim), `Mixer` / `Chunk::block` (the band mixer's per-block sums, `Sel::All` for the SDR,
     one transmitter for an RF feed), `recycle`. Same arithmetic in the same order: the SDR is
     bit-identical (212 + 13 regression patches vs p3e / p3sdre). Tests: the regression scripts,
     `up_chain_images_are_small` and every `sdr.rs` test.
218. [P3] Every (feed, probe) channel of a module has the same FIR length L, FFT size N = 4L and the
     same 32-sample precursor (`TimeLimit::pre`, DECISIONS 209), so every probe output carries the
     same bulk delay of 32 band samples (0.6 µs at ×3 PAL, 1.1 µs at ×2 NTSC) on top of the
     physical delays. Kept, not compensated: removing it needs 32 samples of look-ahead (a latency
     of its own); a common offset changes nothing the receivers see (relative delays, ghosts,
     fringes are exact; the resampled Band in path already adds 4 µs). Test:
     `rf_convolution_impulse_arrives_at_the_path_delay` (60 m and 437.5 m: τ·fs + 32 ± 0.005
     samples, also across an overlap-save block and a frame boundary).
219. [P3] Time limiting keeps as much of the 2D wake (½H0's 1/√(t² − τ²) tail) as the FIR window
     holds: the guard after each pair's last path is the room the job's longest path leaves (≥ P1's
     64). With the 64-sample guard the level 1.25 MHz above the band start (channel 2) erred 0.13 dB,
     now 0.06. Not fixed: within 1.25 MHz of the band edges the 32-tap precursor leaves up to 0.3 dB
     (depends on the path's fractional delay; inner 90 % of the band ≤ 0.01 dB). Measured: a
     512-tap precursor leaves < 0.02 dB at the edges (bulk delay 7–18 µs, ×3 NTSC FFT doubles) —
     open question for the owner (it changes DECISIONS 209's bulk delay). Test:
     `rf_level_matches_friis_at_the_calibration_distance` (edge tolerance 0.35 dB).
220. [P3] Absolute levels (owner I.9; orchestrator's calibration, "realistic" option): a TX antenna's
     `dbm` is its transmitter power at the terminals (a full-scale modulator: the sync-tip power of
     a negative-AM TV transmitter), its 2D pattern's gain on top (ERP = P·G); the 2D field is
     scaled by K(f) = λ/(4·cal_m) (power, per coefficient frequency) so that free space at the
     calibration distance `cal_m` (100 m) equals 3D Friis (λ/4πd)² at every frequency; beyond it the
     world's own 2D spreading (10 dB / decade, owner I.1 — no 3D spreading added). This replaces
     the "0 dBFS TX → −29 dBFS at 100 m" level mapping of B2 / H3 (the P1 test of the 2D shape,
     `rf_free_space_level_and_slope`, stays). Probe output: √mW (P2), into the SDR's front end.
     Tests: `rf_level_matches_friis_at_the_calibration_distance` (100 m and 200 m calibrations,
     ±0.01 dB inner band, 2 × / 4 × / ½ × the distance ±3.01 / 6.02 dB), `rf_probe_into_sdr_at_every_band_width`
     (0 dBm, 100 m, 72.3 MHz → −39.64 dBFS, want −39.63, NTSC / PAL × every RF / SDR width pair).
221. [P3] Environmental noise per ITU-R P.372-18 §6.1 Table 1 (unchanged since -13): F_am = c − d·log f_MHz,
     city 76.8 / 27.7, residential 72.5 / 27.7, rural 67.2 / 27.7, quiet rural 53.6 / 28.6, galactic
     52.0 / 23.0; median values, short vertical grounded monopole; man-made valid 0.3–250 MHz (beyond
     extrapolated: the Recommendation's only outdoor model). Man-made is power-summed with the
     galactic noise (above the ionosphere's critical frequency it reaches the ground and dominates
     the quiet-rural curve at VHF). Per probe N0(f) = kT0 (−173.98 dBm/Hz)·F_a(f)·(the antenna's
     azimuth-mean gain η(1 − |Γ|²): noise arrives from all around)·gain², coloured bin by bin, added
     in the overlap-save spectrum from a Gaussian table at a random place per block and jack
     (independent probes). Default Residential (owner I.9: on). Not modelled: the time / location
     deciles (Table 2), impulsiveness, the antenna's own thermal noise for η < 1 (far below F_a at
     VHF). Test: `rf_environmental_noise_follows_itu_p372` (residential −76.24 dBm over ×3 NTSC vs
     −76.25 model, city + 10 dB LNA, quiet rural; slope across the band ±0.02 dB of the model).
222. [P3] A new channel set crossfades linearly from the old one over the whole frame (both run
     for that frame, the noise identical in both), not over one hop (C6.4): a drag step of λ/8 then
     moves the phase over 33 / 40 ms, as real motion does, instead of within 115 µs (an FM click).
     Limitation: two very different channels pass through their linear mix (a step of λ/2 at once
     makes a brief null that moving through the field would not); P7 may interpolate per bin.
     Test: `rf_channel_change_crossfades_without_click` (WFM tone, probe stepped λ/8 per frame:
     max |d2| of the audio 7e-5 = steady; the abrupt switch 2.7e-3).
223. [P3] The channel is computed on a worker thread per module (`rf-worker`, latest job wins) whose
     tracing runs on a dedicated rayon pool of a quarter of the machine's threads (≥ 1), never on the
     engine's pool or thread; `process()` takes the newest set with try_lock and never waits. A job
     is sent when the scene (node data) or any setting it depends on changes (band, standard,
     tracer settings, calibration, noise, the modulators' carriers for auto-tuned antennas); the
     trace itself is reused when only levels, phases, gains or noise changed. Synchronous mode
     (`worker::set_synchronous`) makes `process()` wait for each new set: simtest and the tests only
     (reproducible runs). Until the first set the probes are silent. Test: every P3 test runs through
     it; `rf_update_time_of_the_examples` (ignored; office floor 6 396 paths 1.5 s on 1 thread).
224. [P3] Module id `rf_field` (*RF field (radio waves)*), not the design's `rf`: that id is the RF
     link device's (`wrap.rs`), saved in existing patches. Inputs v1–v4, a1–a4, b1–b4 (band), outputs
     p1–p4 (band) — owner I.10; frame-only, knobs once per frame. Its band keys are the SDR's
     (`start`, `rate`, same choices) so the band cable's label reads them; no `aa`: the radio world
     has no ADC (nothing outside the band is simulated; band inputs are aligned with the ideal
     filter), and the label reads a missing `aa` as ideal. Bypass: the probes have no same-key input
     → silence. Test: `rf_probe_into_sdr_at_every_band_width`.
225. [P3] Built-in modulators: the SDR's per-transmitter keys and ranges (v1_f … a4_emph) with the
     radio world's semantics — no fading, tuner error or anti-alias filter (propagation is the
     world's); the level is the modulator's re its TX antennas' power (default 0 dB = full power);
     a video TX's sound from Audio 1–4; no FM stereo pairing (the SDR's st_l / st_r) yet. One feed
     can drive several TX antennas (arrays: each its own power and phase). Test: as 220 (a1), the
     simtest chain (v1).
226. [P3] Scene JSON (design E3): strings for materials / types / feeds, `serde(default)` on every
     field, unknown fields kept (`flatten`), never renamed; unknown material → concrete (warned);
     antenna design frequency `f0` 0 = auto (a TX its feed's carrier, a probe the band centre);
     polarisation field kept, vertical only (I.6). Empty data = the default scene "Ghost from a
     building" (concrete, 150 m behind the receiver: a mild −16 dB ghost at +1 µs, as in a real
     city). Test: `rf_scene_json_round_trip_keeps_unknown_fields`.
227. [P3] Ghost check in the full chain (Source → Encoder → RF field → SDR Band in → TV, metal wall
     150 m behind the probe, 50 m from the TX): visible echo on every vertical edge; the composite
     fit gives the echo at 13.45 video samples, −9.1 dB, where the SDR's own 1.0011 µs multipath
     (14.33 samples, the same delay) reads 13.35 with the same fit (the VSB detector's quadrature
     part biases the fit by ~1 sample): the RF ghost is at its predicted delay. At the band itself:
     `rf_metal_wall_ghost_arrives_at_its_path_delay` (lag 42.987 vs 42.984 band samples, −8.25 dB vs
     −8.45 for √(50/350)).
228. [P4] The GPU tracer is an engine under the CPU reference's own path search
     (`trace_cpu::Engine`: ray trees with their unique reflection sequences, leg crossings), not a
     second tracer: candidates, the image method (f64), incident fields, joins, dedup of paths,
     boundary sides and the exact cutoff are one code path for every backend. Design C4 put the
     refinement on the GPU; f64 exactness and identical results across backends weigh more (it is
     a small share of the work; the legs it needs are batched to the GPU). The P3 tracer was
     refactored for it (a previous agent's work, kept after checking): bit-identical paths and
     trees on 7 scenes, every rf_ test, regression unchanged. Tests:
     `rf_gpu_paths_and_channels_match_cpu`, the regression scripts.
229. [P4] Leg validation stays the CPU's exact test: the GPU lists every primitive within an f32
     error band of the leg (t and u bounds from 1e-6·(extent + 100) m plus 4e-7·size / |sin θ|;
     certain opaque crossings block at once, > 16 candidates go to the CPU), the CPU repeats
     `Geometry::leg_crossings_in` on those, in primitive order. Leg results are therefore the
     CPU's bit for bit. Tests: the device self-test (600 legs), `rf_gpu_paths_and_channels_match_cpu`.
230. [P4] f32 ray trees (coordinates relative to the scene centre) propose sequences only; a GPU
     cast accepts a hit up to 1e-6·(extent + 100) m beyond a segment's end. Reason: snapped
     boundary rays and their mirror images meet endpoints exactly, which f64 resolves inside and
     f32 half the time outside (the self-test scene lost one sequence without it). Path sets equal
     the CPU's exactly on all example scenes and the self-test scene (both variants); the only
     difference found is a superset at an integer-corner alignment (mixed scene with second-order
     diffraction: +45 image-checked paths from 7 fan sequences of a ray from a wall end grazing a
     block corner back to that wall end; equal without boundary rays). Kept: both outcomes are
     rounding at a measure-zero coincidence, finding the valid path is the better one. Test:
     `rf_gpu_paths_and_channels_match_cpu` (examples exact; mixed: none missing, extras ≤ 5 %).
231. [P4] H kernel (design C6.2): C_p stays CPU f64 (antenna LUTs, UTD with the F(X) table,
     slabs; ½H0's series loses ~1e-3 in f32 near x = 12); the GPU sums the paths per bin. The delay
     phase τ·f (≥ 2·10^3 turns at 20 µs / 100 MHz) runs in 48-bit fixed-point turns (−τ·f_0 and
     −τ·Δf reduced mod 1 in f64, j·D added in wrapping integers: 6e-11 turn at bin 65 535), sin /
     cos by octant reduction and polynomials (< 1e-7; WGSL allows 2^−11 for the builtins). Channel
     sets of the examples (GPU vs CPU, through the worker): max |ΔH| 1.3e-7 – 4.9e-7 of each pair's
     peak (want < 1e-4). Tests: `hk::selftest` (≤ 1e-5), `rf_gpu_paths_and_channels_match_cpu`.
232. [P4] Backend choice (`tracer`, P3's choices and order kept): Auto = ray query if offered and
     its self-test passed, else the compute grid, else the CPU reference; a forced GPU backend
     falls back the same way. Auto uses hardware adapters only (lavapipe / WARP would trace on the
     CPU cores without the CPU tracer's quarter-of-the-machine cap); forced backends and tests may
     use them. Adapters: discrete → integrated, ray query first, Vulkan → DX12 → Metal. wgpu 30
     has ray query on Vulkan and on DX12 (tier 1.1, SM 6.5 — only with dxcompiler.dll on the
     PATH; the default FXC has none), not Metal: on Windows + RTX, Auto takes Vulkan's ray query
     (never run here). Any GPU error, a 30 s hang or a lost device → the next backend for that job,
     noted in the channel's warnings, the inspector's GPU line and the face ("fallback"); the
     failing variant is disabled on that device, a lost device recreated after 10 s, no adapter is
     not retried; a fallback trace is not cached. The GPU settings (`rays_log2` 16, `refl` 6) apply
     on the GPU, `cpu_rays_log2` / `cpu_refl` whenever the CPU traces (as in P3). Tests:
     `rf_gpu_forced_compute_fallback`, `rf_gpu_device_loss_falls_back` (destroyed device → CPU in
     2 ms), the P3 tests (Auto → CPU here: unchanged).
233. [P4] Self-test at device creation (design D6.3), per variant: a 512-ray tree (3 reflections,
     2 transmissions, boundary rays) on a gapped concrete room with glass and plasterboard
     partitions and a metal block — sequence set within max(3, 3 %) of the CPU's (the rounding of
     230; a broken pipeline differs wholesale); 600 legs exactly; H kernel within 1e-5. Ray queries
     are declared at function top (naga 30's invalid SPIR-V for one declared in a loop) and the leg
     self-test pre-fills its output with a sentinel (a pipeline that silently does not run).
     Measured here: lavapipe 0.45 s, both variants pass. Test: `rf_gpu_selftest`.
234. [P4] Dedup on the GPU without 64-bit atomics: open addressing on a 32-bit fingerprint of
     (tree, hash lanes) with the slot from a second mix; the entry keeps the representative's
     parent record and the sequence is read from its parent chain (so a sequence whose first ray
     the record cap dropped still exists, as on the CPU). `k_coll` counts records whose entry has
     another sequence or none (must stay 0). GPU sequence lists are sorted (length, ids): path
     order and so the CPU summation order are deterministic. Test: `rf_gpu_paths_and_channels_match_cpu`
     (collisions 0).
235. [P4] Forward compatibility, owner I.11 (curved reflectors as facet chains, after P5): every
     GPU primitive carries flags (bits 2.. free for "joint of a smooth chain: no diffraction") and
     a chain id (NONE now), so physical optics over a chain needs no new geometry layout; nothing
     of it is built. no test (layout only).
236. [P5] The heatmap (design C5, owner I.4) is computed from the traced beams, not painted: per
     cell the exact field of every beam quad covering it from the beam's virtual source (TX trees
     a·½H0(k|x − x_v|), vertex fans a·Σ_i E_i·D(φ, φ'_i; L_i)·e^{−jks}/√s, a interpolated across
     the beam, lossy regions exact), so fringes, shadows, reflections, diffraction behind edges and
     wall transmission follow from the physics. Absolute levels (owner I.9): each TX's field ×
     √mW·e^{jφ} × √K(f) (the channel's calibration, 220) = the power an isotropic lossless probe
     there receives at the heatmap frequency (dBm). Measured: heatmap at each example probe's cell
     vs the probe channel (worker channel set, inner-band bin) −0.000…+0.004 dB on CPU, ray query
     and compute (limit 0.2). Tests: `rf_heatmap_matches_probe_channel`, `rf_gpu_heatmap_matches_probe_channel`.
237. [P5] Sources (`hm_src`): All TX = coherent within a feed (one signal: an array, an SFN),
     power-summed across feeds (independent signals do not interfere on average — what a receiver
     measures); All TX power sum; TX k. Phase and Wave need one complex field: the coherent sum of
     every TX ("locked carriers", said on the face when feeds differ). Vertical polarisation only
     (I.6: no `hm_pol`). TX power / phase only weight the image: no re-trace. Test:
     `rf_heatmap_through_the_module` (+6 dB TX power → +6.000 dB, same field).
238. [P5] The heatmap is display only: it traces the scene itself at f_hm (TX trees, vertex
     incident fields and fans, no probes) on its own worker (`rf-heatmap`, one per module, on the
     tracer pool), which waits while a channel job is pending and starts at most `hm_rate` field
     updates per second (a change of view / levels / TX power: at once); the channel's job key,
     trace and convolution do not see any heatmap setting, `process()` never waits for it (but in
     synchronous mode). Tests: the regression scripts (identical), `rf_heatmap_through_the_module`.
239. [P5] GPU raster: the engine keeps its record buffers (`keep_records`), the rasteriser draws
     each record and its `next` as a quad (vertex pulling, one pass per TX, RGBA32F additive
     blending: Re, Im, beam count). Shared ray edges keep the fill rule (both quads compute them
     from the same record: each cell once); a beam's own edges (no neighbour quad: `k_flags`) are
     widened by a cell and tested exactly per cell in f32 world coordinates with the far and origin
     edges — the rasteriser's ~1/256-cell vertex snapping otherwise put cells within mm of a shadow
     boundary on the wrong side of the UTD term (half-field dots, up to 11 dB, along the knife
     edge's boundaries) and widened grazing slivers across walls (+17 beams, 21 dB, in the office);
     slivers < 1e-3 cell are not drawn. CPU vs GPU per cell, all examples: median ≤ 1.4e-4 dB,
     99 % ≤ 0.04 dB; residual 8 of 52 480 office cells > 1 dB (≤ 3.4 dB), within cm of walls at
     grazing incidence (kept: measure-small, beside a wall). Tests: `rf_gpu_heatmap_matches_cpu`,
     `rf_heatmap_beams_cover_once` (free space: every cell exactly once, CPU and GPU).
240. [P5] The heatmap grid is shifted by an irrational ((√2 − 1)/2, (√3 − 1)/2) of a cell: scenes
     use round coordinates, so shadow boundaries pass exactly through cell centres of an unshifted
     grid, where the beam's side and the UTD term's side are both rounding. A 1e-3-cell shift (tried
     first) still left centres ~1e-4 m from the boundary, within the GPU's f32 precision of the UTD
     side (~1e-6 rad at 60 m): a dotted line along the knife edge's shadow boundary at 640 cells
     (seen in the snapshots). Tests: `rf_gpu_heatmap_matches_cpu` (knife edge, 0 cells > 1 dB;
     unshifted: 37), the snapshots (`rf_heatmap_snapshots`, looked at).
241. [P5] Without FLOAT32_BLENDABLE (optional feature) the GPU sums in fixed point with i32
     atomics in the fragment shader (2^24 per unit field: ±128, resolution −144 dB), not an RGBA16F
     target (tried: median 0.6 dB, 99 % 2.2 dB off in the office's ~500-beam sums). Same results as
     float blending (median ≤ 1.8e-4 dB). Neither available → the CPU heatmap. Test:
     `rf_gpu_heatmap_matches_cpu` (forced fixed point).
242. [P5] Tracer fix: a tree's escape range is 4·extent + 100 m and at least far enough to reach
     every primitive from its root (`cast_range`, CPU and GPU): a TX farther than that from a small
     scene (one building in a large world, owner I.3 allows 2 km) never reached it — its
     reflections were missing. Path sets of every example are unchanged. Test:
     `rf_far_tx_reaches_a_small_scene` (10 m metal wall 1 km away: the reflection, CPU and GPU).
243. [P5] Beams of escaping rays are drawn to beyond the whole grid (`far_end`, a function of the
     record alone so shared edges stay shared): the escape range covers only the geometry (free
     space: 100 m). Test: `rf_heatmap_beams_cover_once`.
244. [P5] CPU raster (no hardware GPU; Auto never uses llvmpipe / WARP, 232): scanline over each
     quad's cell centres (half-open, the GPU's fill rule), f64, rows in bands on the tracer pool;
     UTD face coefficients from the surfaces' 257-point R / T tables at f_hm (as the GPU: 3× faster
     than slab evaluation). Resolution `hm_cpu_res` (256 cells across) lowered (≥ 64) so that trace
     + raster fit `hm_cpu_s` (2 s) on the pool, from the beams' cell count on a 64-cell grid and the
     measured ns per cell evaluation (P7's governor hook; 2 µs assumed before the first raster). A
     forced GPU tracer on a software adapter rasters at the CPU resolution. Measured: simple
     examples 28–96 ms at 256 cells; the office floor 3.1–3.2 s at the 64-cell floor (2.3–2.8 µs per
     cell evaluation, one tracer thread). Test: `rf_heatmap_update_time` (ignored).
245. [P5] Two-ray / two-source fringes and shadow-boundary continuity from the image: fringe
     spacing by FFT of a row vs analytic (TX before a metal wall and two TX on their axis: λ/2 to
     −0.004 %; 30 m off axis vs the analytic two-source intensity through the same estimator
     0.000 %); knife edge: the largest step across three cells 0.004 dB (incident shadow boundary)
     / 0.009 dB (reflection shadow boundary), limit 0.1. Tests: `rf_heatmap_two_ray_fringe_spacing`,
     `rf_heatmap_shadow_boundary_is_continuous` (+ `rf_gpu_…`).
246. [P5] Views (`hm_q`): Power (dBm, `hm_db_lo` −90 … `hm_db_hi` −10, the SDR's gradients), |E|
     (linear to the top level), Phase (a hue wheel: none of the gradients is cyclic, dimmed by the
     power level), Wave (animated): Re{E·e^{jΩt}} shown as ½ + ½·a·cos(arg E + Ωt) with a the power
     level (weak field fades to mid-scale; nulls stay as lines), Ω = k·world size / `hm_wave_s`
     (a front crosses the world in 3 s: visual only, the signal's delays stay physical, design A
     note 2). The UI recolours the stored phases at ~30 frames/s (no re-trace). Hover: level at
     the pointer. no test (UI; snapshots looked at, `rf_heatmap_snapshots`).
247. [P5] Example scene 6 "Two-element array" (design E3 #7: two dipoles 12 m apart on one feed):
     the two-source interference pattern (the owner's second reference). Appended (P3's indices
     unchanged). Tests: every example loop (P4 path sets, P5 heatmap).
248. [P5] Forward compatibility, owner I.11: nothing in the heatmap assumes a shape; a physical
     optics facet chain enters later as one more tree kind (each lit facet a secondary source
     with its PO strip integral, summed coherently as every beam is), RF_DESIGN §N.12. no test
     (layout only).
249. [P5b] Curved reflectors (owner I.11) are facet chains: the physics scene holds only
     `FacetChain {pts, mat, t}` (a polyline of thin slabs of any material, compiled after the
     blocks so the primitive ids of a scene without chains are unchanged); the shape exists only
     in `rf/shapes.rs` (parabola x = y²/4f, circular arc, polyline; vertex `pos`, axis `az`),
     called from the scene JSON (`chains`: `shape`, `pos`, `az`, `aperture`, `focal`, `radius`,
     `facets` 0 = auto, `pts`, `mat` metal, `t` 0.01; not written when empty). Nothing stores
     or computes a focal point, gain or pattern: every lit facet re-radiates whatever field the
     tracer brings it (any source, any position or angle) and the facets add coherently in H(f)
     and in the heatmap, so focusing, squint, defocus or no gain at all are emergent. Test:
     `rf_po_solver_has_no_shape_logic` (no solver, GPU or WGSL file contains "parab", "focal",
     a focus variable or a call into the generator; the chain type is points + material only).
250. [P5b] Physical optics, 2D TMz (vertical E): the Kirchhoff (tangent-plane) integral of the
     reflected field over each facet, E_s = k∫Γ(θ_F)·½σ·[c_i D(ρ_i)A(ρ_s) + c_s A(ρ_i)D(ρ_s)] ds,
     A = ½H0^(2)(kρ) (the channel's line-source units), D = −j½H1^(2)(kρ) (the exact normal
     derivative, ∂H0/∂ρ = −kH1), c = û·n̂, σ = sgn(c_i + c_s). For PEC at the specular point this
     is PO's J = 2n̂×H_i (Balanis, Advanced Engineering Electromagnetics 2nd ed. §7.10, line-source
     Green's function §11.3); with the exact derivatives Green's theorem makes an infinite PEC plane
     exactly the image field (the far-field form H1 ≈ jH0 left 2° of phase at kρ ≈ 12: measured
     and replaced). Γ at the local-specular angle cos θ_F = |û_i + û_s|/2 (the incidence angle of
     the mirror that sends û_i into û_s — the Kirchhoff rough-surface form, Beckmann & Spizzichino
     1963, Ogilvy 1991): θ_i at the specular point, symmetric under swapping the ends; slabs use P1's
     centre-line R_eff, so lossy / dielectric facets reflect with their Fresnel coefficient.
     σ (the lit side) and the symmetric Γ make the integral reciprocal and continuous through the
     facet's own line; behind a facet it is the small residue of the extinction theorem (zero at
     the forward stationary point). H1^(2) added (series ≤ 12, Hankel expansion above, < 1e-10 vs
     SciPy). Tests: `rf_po_flat_chain_matches_the_image_wall` (300 m chain of 300 / 40 / 1 facets
     vs P1's image-method wall, 54 and 97 MHz, 3 probes: metal ≤ 0.03 dB / 0.25°, concrete
     ≤ 0.085 dB / 2.6° — Γ(θ_F) differs from GO's Γ(θ_spec) at first order in 1/kρ near grazing),
     `rf_hankel1_matches_scipy`, `rf_po_reciprocity` (|ΔH|/|H| ≤ 1.2e-14 with a dish, a glass
     arc and a concrete wall, 55 / 70 / 96 MHz).
251. [P5b] No double counting between PO and the rest: the incident field stays geometric optics
     (direct rays are blocked by opaque facets, cross penetrable ones with the slab's T_eff at the
     crossing), the reflected field is PO only (a facet spawns no specular ray child, on the CPU
     and the GPU, and no image-method reflection), the chain's two rims are UTD wedges with the
     incident-shadow-boundary terms only (`WedgeKind::Rim`: terms 1–2 × (1 − T), R0 = Rn = 0) —
     the PO integral's end points carry the reflection-shadow-boundary half of the edge wave
     (their singular part is RSB-type: ½(c_i + c_s)/((û_i + û_s)·t̂) ∝ tan of the bisector angle;
     at the ISB numerator and denominator vanish together), so RSB terms would count it twice
     (Ufimtsev's PTD splits the same way: PO + fringe). Transmission through a penetrable chain
     stays GO: the straight-through point is PO's forward stationary point and it is never
     degenerate (∂²(ρ_i + ρ_s)/∂s² = cos²θ(1/ρ_i + 1/ρ_s); the surface curvature term vanishes
     there since û_s = −û_i), unlike reflection off a concave surface (a caustic, the reason PO is
     needed); its end points are the rims' ISB terms. Tests: `rf_po_joints_do_not_diffract_rims_do`
     (behind a 30 m dish the field is the rims' diffraction, −50.9 dB vs the facets' residue
     −61.5 dB; across a rim's incident shadow boundary 40 m beyond it the largest step between
     0.1 m points 0.08 dB), `rf_heatmap_matches_probe_channel` (dish: ≤ 0.002 dB).
252. [P5b] Joints of a chain are not diffracting vertices (owner I.11 a): a wall-end cluster of two
     facets of the same chain is skipped in `Geometry::build` (one place for every backend: the
     GPU traces the vertex fans the CPU geometry lists); a chain's free end is a `Rim`; a chain
     end touching a wall or block follows the wall rules (junction / skipped). The same polyline
     as plain walls has a diffracting vertex at every joint. Test: `rf_po_joints_do_not_diffract_rims_do`
     (7-facet dish: exactly 2 vertices, both rims; 8 as walls; every D event of the shadow's
     paths at a rim).
253. [P5b] The facet integral is a closed form per piece, exact enough for facets longer or
     shorter than λ: the facet is cut into m pieces with the amplitude and the phase quadratic
     through each piece's ends and midpoint, e^{−jε·4u(1−u)} expanded to ε² (|ε| ≤ 0.1 rad by the
     piece rule) and the polynomial × e^{−jΔu} integrated by moments (series below |Δ| = 4, the
     upward recursion above: errors × ≤ 6!/4⁶). m: kΦ''h²/8 ≤ 0.1 with Φ'' ≤ 1/ρ_i + 1/ρ_s (ρ the
     points' distances from the facet) and h ≤ those distances, ≤ 256 pieces. Facets are split
     where σ changes sign: the internal and the external division points of the feet by
     |h_i| : |h_s| (c_i + c_s = 0 is linear in s) — the external one lies on the facet behind a
     small or strongly curved dish; missing it flipped a facet's contribution by π along a line in
     the heatmap (seen in the "too small" snapshot, fixed). Tried first: linear-phase pieces with a
     mean correction — end-point slopes wrong, so the end terms of adjacent facets did not cancel at
     joints (0.06 dB on a flat chain of 7.5 m facets vs 300 facets; now ≤ 0.01 dB). Error vs
     4096-point Gauss–Legendre of the exact integrand over facets of 0.3–6 λ, near and far sources
     and observers, specular, far off it and behind: ≤ 1.7e-3 relative (0.015 dB; relative to the
     larger of the value and 2 % of the facet's specular scale); convergence ~h⁴. Test:
     `rf_po_facet_integral_is_accurate`.
254. [P5b] Path search (one PO bounce per path): every facet is a target of the TX trees'
     sequences with ≤ `diff_incident_refl` (2) reflections on other walls, refined by the image
     method to its centre (lit when nothing opaque is in the way: the illuminating field shadows
     facets, per facet); a lit facet's closed fan (`po_rays_log2`, 9) finds the sequences after it
     (≤ 2 reflections) and draws its beams; each (incident, out) pair is a path whose `Ev::P`
     carries the TX's virtual source and the RX's virtual position (images through the
     reflections), so wall → dish → probe and dish → wall → probe are built, with T / lossy on every
     leg. Not built: facet → facet (a dish lighting itself), vertex → facet, facet → vertex. A
     facet's scattered field passes through its own chain on its first leg (PO radiates its
     currents with the free-space Green's function: a smooth surface does not shadow its own
     scattered field); other objects block it, and after a reflection the chain does too. With the
     chain blocking its own facets' fields (tried first), every facet's grazing radiation switched
     off along the line through the next joint: straight seams behind and beside the dish in the
     heatmap. The feed pattern is taken at each facet's centre direction. Tests: `rf_po_reciprocity`
     (60 PO paths, 45 with a wall), the snapshots (looked at).
255. [P5b] Frequency: a PO path's coefficient is the facet integral at each grid frequency (no
     frozen pattern); pairs with PO paths get the coefficient grid refined (`Band::grid_po`: Δk·2L
     ≤ 0.1 rad between points, L the longest lit facet; the delay-free coefficient turns by up to
     k·2L across the band). Test: `rf_po_channel_follows_the_band` (the dish example's channel
     through the worker vs every PO integral evaluated at the bin: ≤ 0.0003 dB at 6 frequencies in
     the inner 80 %, the PO part itself changing 2.4 dB across the band; 3 MHz from the edges
     0.02–0.04 dB, P3's time-limiting edge error, DECISIONS 219).
256. [P5b] Heatmap (design N.12 realised): a lit facet is a fourth tree kind (`Root::Facet`, GPU
     tree table kind 3: endpoints, normal, surface table, incident fields as virtual source +
     coefficient + TX); a cell gets a·lf·Σ_i e_i·PO_facet(x_i → p')·e^{−jk(|c − x_i| + s)}, p' the
     cell unfolded into the facet's frame through the beam's reflections. CPU raster (f64, the
     surface's 257-point Γ table at f_hm) and GPU fragment branch (f32: A&S 9.4.1–9.4.6 for H0 and
     H1, the same pieces, splits and moments). Dish example: heatmap vs probe channel ≤ 0.002 dB
     (CPU, ray query, compute); GPU vs CPU median 2e-5 dB, 1 of 35 072 cells > 1 dB. Tests:
     `rf_heatmap_matches_probe_channel`, `rf_gpu_heatmap_matches_probe_channel`,
     `rf_gpu_heatmap_matches_cpu` (the examples include the dish).
257. [P5b] GPU tracer: primitive flag bit 2 = a chain facet (no specular child in `k_spawn`), the
     chain id in its word (NONE for walls / blocks: scenes without chains get the same words);
     facet fans are trees with a 1/√d pruning estimate and their chain as the root skip list. P4's
     reserved meaning "joint of a smooth chain" is not needed on the GPU: joints are excluded
     where vertices are made (CPU geometry, 252). Test: `rf_gpu_paths_and_channels_match_cpu`
     (dish example: 16 paths on both, |ΔH| 1.65e-7 of the peak, both variants).
258. [P5b] Facet count (owner I.11 b): by default the fewest facets, evenly spaced across the
     aperture, whose sag (largest distance facet ↔ curve, sampled 64 times per facet) is ≤ λ/16
     at the band's top (start + width); the face and the inspector use the module's band when it
     runs (`vals::F_TOP_MHZ`), else the default band (96.95 MHz); a band change re-traces with the
     new facets. A user count below the rule is kept and warned about. At VHF the rule gives
     few, long facets (the example's 30 m, f 12 m dish: 5 facets of ~6 m ≈ 1.1 λ at 55 MHz) — the
     rule's consequence, and the PO integral is exact for them. Test: `rf_po_default_facets_meet_the_sag_rule`.
259. [P5b] Emergent dish behaviour, measured (30 m, f/D 0.4, metal, line-source feed, 90 MHz,
     probes 3 km away): on-axis gain 12.84 dBi2D with the default 5 facets, 13.01 with 64, vs 2D
     aperture theory 13.03 (kD·η_taper·η_spill, a(y) ∝ (f + y²/4f)^−½, η_spill = subtended angle /
     2π; tolerance 0.5 dB: the facets' rms phase error 0.3 × the λ/16 sag's peak gives ≤ 0.1 dB
     Ruze loss, the PO end points ~0.1–0.2 dB); half-power width 5.81° vs 5.78° from the same
     aperture theory (λ/D = 6.36°); feed 1.8 m (0.15 f) across the axis: the beam squints
     −7.10° to the other side (beam-deviation factor 0.83, the textbook value for f/D 0.4), peak
     −0.17 dB; 6 m across: −2.06 dB; λ/2 toward the dish: −1.53 dB on axis; a 0.25 λ dish: on axis
     −0.24 dB re the feed alone and no beam (±90° within 5 dB). Tests: `rf_po_dish_gain_matches_aperture_theory`,
     `rf_po_off_focus_feed_squints_and_defocuses`, `rf_po_dish_too_small_has_no_gain`.
260. [P5b] Limits kept (realistic within the model, said here so they are not "fixed" later): a
     rim's diffracted field is shadowed by the other rim along the rim-to-rim line (a 0.5 dB step
     at diffraction order 1, 0.23 dB at order 2 — the order-limited UTD every wall end has since
     P1); a facet is lit or not as a whole (shadow resolution = facet length); the feed's pattern
     is sampled per facet; one PO bounce. Example scene 7 "Parabolic dish" (30 m metal dish,
     dipole feed at the focus, probes on the axis 240 m away and 20° off it) appended (P3/P5
     indices unchanged). Tests: every example loop (P4 path sets, P5 heatmap), the snapshots.
261. [P6] The editor is on the face (owner I.8; design E1's "Scene tab in the inspector" and the
     detached editor window are not built): tool bar, map, side panel (the selection's settings,
     or the scene's: world, examples, presets), overlays, status. The editing model is
     `rf/editor.rs` (no egui: tools as press / drag / release / click / double-click / key on the
     scene JSON), the face (`src/rf_face.rs`) only adapts the pointer and draws. The face is
     resizable by a handle; its size is the params `face_w` / `face_h` (Display, appended,
     0 = the `size` choice; a new `size` choice resets them), so it is saved with the patch and
     an old patch opens at its size choice. Tests: every `rf_editor_*`, `rf_face_size_saved_and_restored`.
262. [P6] Undo / redo per module within the scene (Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z): snapshots of
     the scene before each edit (not the presets or the module's settings), 200 kept; a drag is one
     step (pushed when it first moves the scene), Esc during a drag restores the scene and drops
     the step; panel fields coalesce per (selection, field) while changed within 1 s; an
     unchanged scene is no step; undo never leaves a dangling selection. Test:
     `rf_editor_undo_redo_sequences`.
263. [P6] Quality while dragging (design C7): the face marks the node data with the UNIX time of
     the last edit made while dragging (`Data::drag_t`, not written when 0); the module traces at
     `drag_q` (0.25, Tracer, appended) until `DRAG_HOLD_S` 0.3 s after it — rays × q in powers of
     two (/4), the trees' depth ≤ 3 read as reflections ≤ 3 and wall transmissions ≤ 2 (GPU and
     CPU limits), the heatmap √q of its cells across and q of its CPU budget — then the full job
     follows by itself (no further edit needed). A saved patch's old mark is ignored; synchronous
     mode (simtest, tests) never reduces. A change of the mark (or the presets) alone is no new
     scene: `set_data` compares the scenes (no re-trace). The probes carry the reduced channel
     while dragging (crossfaded like any new channel, DECISIONS 222). Why transmissions too:
     they dominate a building's cost (office floor at q 0.25 with 4 transmissions 0.68 s per
     update on one tracer thread, with 2: 0.20 s). Tests: `rf_drag_quality_settings`,
     `rf_drag_update_rate` (ignored, measured).
264. [P6] Overlays come from the channel worker (`worker::Overlay`, one per channel set, handed
     to the face once in `Viz::Rf::ov`): per (TX, probe) the 256 strongest paths (points, delay,
     the power a CW carrier at the TX's power and carrier frequency — its feed's carrier, the
     band centre for a band feed — receives through it), |H(f)|² at 512 points over the band
     (the time-limited channel the probe uses, bulk delay removed) and the power-delay profile
     |h(t)|² of the band-limited FIR from t = 0; dBm for modulator feeds, dB for band feeds (a
     cable's power is the cable's). Matched to the antennas by their scene id (ids from the
     editor are unique across kinds). The face draws paths within 40 dB of the strongest (≤ 200)
     and labels at most six without overlap. Test: `rf_overlay_paths_h_and_profile` (metal wall,
     isotropic TX: direct path = Friis at 100 m + 3.01 dB ± 0.05, reflection −8.45 dB ± 0.5,
     the PDP peaks at both path powers ± 1.5 dB with nothing between, |H| between the sum and
     difference of the two paths near the band centre).
265. [P6] A probe's level chip is the carrier power received from every TX whose feed has a
     signal (`vals::FEEDS_ON`: the feed's input patched), power-summed, each at its own carrier
     — not the jack output (that sums every probe on the jack and the noise; it is in the status
     line). A TX on an unpatched feed reads "(no input)": it radiates nothing (the module's
     silence, P3). no test (UI).
266. [P6] Tool rules: new objects realistic and mild (walls concrete 0.2 m, buildings 0.25 m,
     blocks concrete, lossy regions 0.05 dB/m — ITU-R P.833 woodland at VHF 0.02–0.1 —, TX /
     probe dipoles, a TX 20 dBm on Video 1, a probe on the first free jack, a dish 20 m metal f/D
     0.4); a building is four walls with exactly shared corners (L-junctions, B4) and dragging a
     wall end moves every wall end within 1 mm of it (the building stays closed); Ctrl snaps to
     the nearest vertex within 6 px, else the drawn grid (1 / 2 / 5 × 10^k m, ≥ 28 px); Shift is
     15° steps when drawing / aiming, 1/10 of the movement when moving; pick order: the
     selection's handles, antennas, reflectors, wall ends, walls, polygon vertices, the smallest
     block / region containing the point. Tests: the `rf_editor_*` tool tests.
267. [P6] The reflector tool (owner I.11) stores only the generator's parameters (`ChainJ`: shape,
     vertex, axis, aperture, focal length / radius, facets, material, thickness — P5b's JSON); the
     face draws the facets `shapes.rs` makes at the band's top and the λ/16 rule's facet count
     and warning; the focus marker of a selected parabola is an editor aid drawn from the
     generator's focal length on the face only. The solver files are unchanged (guard
     `rf_po_solver_has_no_shape_logic` passes; `editor.rs` and the face are not solver files).
     Test: `rf_editor_antenna_and_reflector_tools`.
268. [P6] The world size field takes 100 m – 2 km (owner I.3); a smaller world already in a scene
     (the office floor's 80 × 64 m) is shown and kept as it is (no clamping on display).
     Polarisation is not shown (I.6: vertical only; the JSON field is kept). no test (UI).
269. [P6] Keys: while the pointer is on an RF face (and no text field has focus) Delete /
     Backspace / Enter / Esc / Ctrl+Z / Ctrl+Y and the tool letters are the editor's; the patch
     bay's Delete (remove the module) and Ctrl+D are skipped then. The face tests the pointer in
     its own layer coordinates (`Ui::rect_contains_pointer` misses on the zoomed canvas layer).
     Checked in the app on Xvfb with xdotool (a selected wall deleted by the Delete key, the
     module kept; Ctrl+Z brought it back). no unit test (UI).
270. [P6] Example scenes unchanged (the seven validated by P3–P5b; design E3's street canyon and
     city block with trees not added: every example is a validation scene of the GPU / heatmap
     tests); a preset or scene with unknown fields loads and saves back with them. Test:
     `rf_editor_preset_load_with_unknown_fields`, `rf_editor_scene_json_round_trip_through_edits`.
271. [P7] A path's depth is the power its interactions took, not a count of walls: `depth_db`
     (Tracer, appended, 40 dB) ends a ray — and exactly a path's chain between fixed points
     (`refine_batch`: |Π R|·|Π T|·lossy at f_ref ≥ −depth, both directions alike) — once its
     reflections, wall transmissions and lossy regions have taken more than that; the counts stay
     as safety caps, `trans` 4 → 16 (range 0–8 → 0–16; `refl` 6 / `cpu_refl` 4 unchanged). Trees
     prune 6 dB deeper (`DEPTH_MARGIN_DB`: their rays' angles are estimates), the GPU's k_spawn
     the same (the record's |Π R·T| in its spare word, the floor in the tree's). Why: at VHF a
     0.1 m plasterboard wall loses 0.15 dB (|T|² of 8 walls −1.21 dB), so the count of 4 cut
     practically unattenuated paths — P5's hard-edged dark wedges beside the office floor where the
     TX is reachable only through 5+ walls (design B8.4: "an amplitude cutoff makes the truncation
     explicit"); ray launchers end rays by their loss (Altair WinProp SBR: "Max. path loss of
     rays … rays that encounter too much path loss will already be discarded"). 40 dB: a path
     40 dB below its unobstructed level is below the noise and the colour range wherever anything
     stronger arrives. Measured (office floor, CPU tracer 2^12 / 4 reflections, heatmap 128 cells
     against the deepest setting, transmissions 16 / depth 80 dB): the old count of 4 left 23 % of
     the cells > 3 dB off (56 % right of the building: the wedges), probes −0.7 dB; 8 transmissions
     without a depth 0.7 %; depth 20 / 30 / 40 / 50 dB with 12 transmissions 11 / 0.7 / 0.2 / 0.2 %,
     with 16 transmissions and 40 dB 1 cell of 13 056 (62 > 1 dB), probes within 0.01 dB from 30 dB
     on; cost (channel / CPU heatmap) 1.9 / 30 s → 3.4 / 62 s, 12 vs 16 transmissions the same —
     so 16 and 40 dB (on the GPU this is milliseconds; where the CPU budget does not allow, the
     governor's levels cut the depth, DECISIONS 275). `TraceParams::default`
     keeps ∞ (the P1–P6 references, e.g. the 16-reflection corridor). Test:
     `rf_depth_limit_by_loss_not_by_count` (8 plasterboard walls: the direct path at free space ×
     Π|T|² exactly, absent with the old count; 8 × 1.5 m concrete, −59 dB: ended at 40, kept at
     100; reciprocal; GPU ray query and compute the same path set), `rf_depth_default_measure`
     (ignored: the table).
272. [P7] Grazing corner-to-corner diffraction (`graze`, Tracer, appended, on): behind a block (the
     ghost scene's building; 2D: no roof) the field comes from double diffraction round its
     corners, along its sides — where TMz's leading-order field vanishes (a soft face: Γ → −1 at
     grazing) — so order 2 as built (its sector test rejects legs along a face) added nothing and
     P5's area stayed black. Now, from order 1 on, a lit vertex's straight leg along a face it
     shares with another vertex is a grazing pair (`Ev::D::slope` ±1 / ±2): ½[D1·D2 +
     σ/(jk·s12)·∂D1/∂u·∂D2/∂u'] / (√s12·√s_out) (`graze_pair`; Kouyoumjian–Pathak slope
     diffraction with the incident field's normal derivative (1/s12)·∂E/∂φ; ½ for the grazing
     incidence on the second edge, whose incident field is the total of incident and reflected;
     σ = +1 fixed by the exact solution); the second vertex's fan gets it as two incident fields
     (the leading term, and a slope term whose wedge factor is ∂D/∂u' — `Wedge::d_slope`: a
     one-sided difference over 1e-3 rad, the observation moved out of ±4e-3 rad round the
     stencil's shadow boundaries, where D jumps by the GO field it compensates: +52 dB at a point
     exactly on the boundary before), the same in the CPU raster and the GPU fragment (incident
     word 5). Reciprocal (the reciprocal heuristic's D is symmetric). Measured against an exact 2D
     TMz EFIE MoM of a PEC 20 × 100 m block (λ/12 segments, line source 200 m before it,
     61.25 MHz): local mean power behind the block within 2.2 dB (−36 … −53 dB re free space;
     before: no field), across the far corner's shadow boundary point by point within 1.8 dB,
     joining order 1's field above it; single points deep behind up to ±6 dB (the two routes
     round the block interfere; their relative phase is where the model errs: diffraction along
     the back face, a third order, is not built). The diffraction order stays 1 by default: order
     2 everywhere (every vertex pair, the fans' sequences) took > 10 s per channel update of the
     office floor's 24 vertices here (the CPU heatmap far longer) for no visible change but this
     one; the grazing pairs are a few per block corner. `TraceParams::graze` false keeps P1–P6.
     Test: `rf_grazing_double_diffraction_matches_mom` (also: order 2 with the pairs equal within
     1 dB, order 1 and order 2 without them: no field behind).
273. [P7] The precursor is a parameter, `pre_taps` (Tracer, appended, 8–1024, default 160 =
     `TimeLimit::default`): the longest that never lengthens the FIR at the default 20 µs delay
     spread (×3 NTSC allows 165; L stays 1024 / 2048 at every width and standard). Measured
     (free-space path, 8 fractional delays, the worker's guard), 1.25 MHz from the band edges /
     0.5 MHz / the middle 80 %: 32 taps 0.21–0.52 / 0.54–0.94 / 0.06 dB, 160 taps 0.03–0.12 /
     0.14–0.32 / 0.015 dB, 512 taps 0.02–0.05 dB (L doubles at ×2 NTSC / PAL and ×3 NTSC — per
     sample only +8 % convolution, but twice the H synthesis and memory, and a 9–18 µs bulk
     delay). The common bulk delay is now 160 samples (2.3–5.6 µs; DECISIONS 218's 32 samples),
     comparable to the resampled band-in path's 4 µs: patches mixing an RF-field path with a
     direct one see them that far apart. This answers DECISIONS 219's open question (the owner can
     set 512 for < 0.05 dB). Tests: `rf_precursor_default_keeps_band_edges`,
     `rf_precursor_error_vs_length` (ignored, the table), `rf_level_matches_friis_at_the_calibration_distance`
     (edges ±0.15 dB now), the impulse / ghost delay tests at the new bulk delay.
274. [P7] Heatmap levels `hm_range` (Heatmap, appended): Fixed (bottom / top, as before) or Auto
     (default): the top at the field's 99.5th percentile (rounded up to 5 dB), the bottom at its
     1st percentile (rounded down) but at most `hm_db_hi − hm_db_lo` (80 dB) below the top, at
     least 10 dB; cells without field excluded. P5's fixed −90 … −10 dBm left the small example
     worlds (−10 … −45 dBm) almost all top colour. The image carries the levels it used (the
     colour bar and the hover read them). Display only: no re-trace. Test:
     `rf_heatmap_auto_levels_follow_the_field`.
275. [P7] CPU budget governor (design §A.8 / C7 / F / G7; owner: the whole RF module ≤ 25 % of the
     machine): `cpu_cap` (Tracer, appended, 5–50 %, 25), one process-wide governor (`rf::budget`)
     for every RF module (the smallest cap asked for within 2 s holds). Measured, not assumed: the
     tracer pool's threads by their own CPU clocks (Linux `clock_gettime` on each thread's clock,
     Windows `GetThreadTimes`; elsewhere busy time × threads), the engine side (modulators, band
     feeds, convolution blocks, the GPU convolution thread) by every rayon chunk's wall time
     (design F; an upper bound under preemption). A token bucket (cap × cores CPU-s per s, 1 s
     deep) holds it: the channel worker waits for a non-empty bucket (≤ 2.5 s, then runs anyway:
     the probes must follow even when the engine side alone takes the cap; the face's CPU chip
     turns amber), the heatmap (display only) waits longer — its rate drops first (design F's
     order: heatmap rate, then trace quality). Quality: while updates are continuous (a job within
     1 s of the last one's end, decided when it arrives) the level (`reduce`: rays halved per level;
     from 2 reflections ≤ 4 and the depth −10 dB; from 3 reflections ≤ 3, transmissions ≤ 4; 4:
     diffraction ≤ 1) is the least whose steady period (measured cost ÷ the budget left by the
     engine side) stays within 2.5 s (C7); an isolated update keeps its run time within 2.5 s; the
     heatmap while continuous takes the least level whose job fits 0.8 of the bucket (no debt the
     channel then waits for). A reduced job is traced again at full quality once the updates stop
     and the bucket is not owed (same version, a new serial). The face: "quality reduced (budget)",
     "RF CPU x % of the machine (cap 25 %)". Synchronous mode (simtest, tests) never waits or
     reduces. The audio / video path never waits (the engine side is only measured). Measured here
     (2-core VM, 1-thread pool = 50 % of it, office floor dragged 10 s with a band feed into one
     probe at ×2, heatmap on): before the continuity fix 30.6 % with no reduction (levels [0, 0]);
     then three faults found by the governor test's trace (`RF_GOV_DEBUG=1` prints each job's
     level decision): (a) a newer job restarted the channel's 2.5 s budget wait, so a drag faster
     than the budget held the channel until it stopped — now 2.5 s in all, the newest job then
     runs; (b) the ladder halved rays first, which costs almost nothing on the CPU tracer — the
     office floor (CPU defaults, 4.2 CPU-s, 15 169 paths) with rays halved / quartered 97 / 96 %,
     depth 30 / 20 dB 85 / 47 %, transmissions 8 / 4 / 2 93 / 51 / 16 %, reflections 3 / 2 99 /
     93 % — so the ladder now cuts the depth from level 1 (rays still halve per level, for the GPU
     and the fans): 1 depth −20 dB; 2 + transmissions ≤ 4, reflections ≤ 4; 3 depth −25 dB,
     reflections ≤ 3; 4 transmissions ≤ 2, diffraction ≤ 1 (`rf_budget_levels_cut_the_cost`:
     4.13 / 1.62 / 0.68 / 0.42 / 0.10 CPU-s at levels 0–4, 15 169 / 5 535 / 2 311 / 1 633 / 273
     paths; the governor's level model is these ratios, `LEVEL_COST`, no longer ×2 per level); (c) a job that starts with the bucket owed (its wait ran out) is now
     levelled as a continuous one (its own run time alone would deepen the debt). Result:
     (d) the model is now the last measured level (replaced, not averaged, when a measurement is
     off by > 2×: another scene); (e) the heatmap's first estimate is the channel's level-0 cost
     of the same scene × `HM_PER_CH` 6 (measured: the office floor's CPU heatmap 23.1 CPU-s, its
     channel 3.8), the ratio then learned — before, its first office field ran at full quality
     for 23 CPU-s and held the channel reduced for minutes; it yields its budget wait to the
     channel (a new job or the channel's full-quality redo), and its own redo is at the best
     level the budget allows (no 23 s field); (f) an isolated job (the first of a drag, a single
     edit) must also be paid for within the 2.5 s lag from the bucket and the rate the engine side
     leaves (before: its run time only — on this VM the engine side takes 14–21 % of the machine,
     so one isolated level-1 office trace, 1.7 CPU-s, alone overran the window: 30.9 % in a suite
     run). Result (office dragged 10 s, 2-core VM, one tracer
     thread): 26.7 % of the machine in two runs after (f) (allowed 29.5 %; the engine side alone
     17–19 %), 11–12 channel updates in the 10 s at level 4; full quality 7.9–8.1 s after the
     release — the test's limit is 20 s;
     design C7's "full update under 2.5 s" cannot hold here at full quality: the office floor's
     level-0 trace alone takes 3.8 CPU-s on the one tracer thread 25 % of this machine gives,
     and the bucket's debt (~1–2 CPU-s) is repaid at ~0.2 CPU-s/s while the engine side keeps
     ~14 % of the 25 % (a finding for the owner; on 16 threads the pool has 4). In the full
     suite the bucket also owed the other tests' synchronous traces (the shared pool): the test
     now starts from a fresh budget (`Governor::reset_for_test`). Tests: `rf_budget_bucket_and_levels`, `rf_budget_levels_cut_the_cost`,
     `rf_governor_holds_the_cpu_cap`.
276. [P7] GPU (design D6.5): TIMESTAMP_QUERY (requested since P5) times every RF pass (`Ts`): the
     trace's level / dedup passes, legs, the H kernel, the heatmap's draws, the convolution; the
     GPU time feeds the governor's GPU bucket (30 % of the GPU's time; without timestamps the wall
     time waited) and the performance log's per-kernel table. Submissions are cut to ~2 ms by the
     measured cost per unit: the heatmap's draws in parts of records (`HU.p2`), legs in chunks, the
     H kernel by pairs (`HCfg.p1`), the convolution by blocks; the trace keeps one submission per
     depth level (an indirect dispatch: not split; the log shows each level's time for the owner to
     check). A software adapter (lavapipe) is not split (its "GPU" is the CPU's cores, no frame
     pacing to protect) and its GPU time is also counted as CPU time × cores. Parts give the same
     results: raster bit for bit, H exactly. Test: `rf_gpu_split_submissions_and_timestamps`.
277. [P7] `conv` (Tracer, appended): Auto (default, owner I.5) / CPU / GPU (one frame later). The GPU
     path runs `gpu::conv` (the CPU's overlap-save in WGSL: Stockham radix-2 with f64 twiddles, the
     same noise offsets, crossfade) on its own thread one frame behind: at frame n it gets frame n
     and hands out n − 1 — the GPU's, or, if not done in time, the CPU's from the kept state (the
     probes never wait and never miss a frame). Auto: the CPU unless its convolution took more than
     half the cap for ~3 s and a hardware GPU device already exists (the engine thread never makes
     one); back to the CPU when the GPU errs, is late for > 1/5 of its frames or costs the engine
     side more than the CPU convolution did (no new switch for 30 s). A switch repeats one frame (to
     the GPU: the added latency) or drops one (back). The first frame on a device is also computed
     on the CPU and compared (1e-4 rms): a pipeline that runs but computes wrong is disabled.
     Measured here (lavapipe): 2.0–2.7e-7 rms against the CPU, also in parts of one block; through
     the module exactly the CPU module's output one frame later. The convolution thread runs
     beside the device's run lock (which the tracer and the heatmap hold for a whole job): its
     ≤ 2 ms parts interleave with theirs (D6.5), wgpu's queue takes submissions from any thread
     (it records the last successful submission with a max), and its errors go to its own
     error scopes (`Ctx::scoped_job`; wgpu's are thread-local), so it neither takes nor leaves
     an error in the shared uncaptured slot the jobs under the lock check. Before, a heatmap
     job on a real GPU would have held the convolution's frames back for its whole length. (A
     suite failure of the module test showed "device lost … submission index 43 … last
     successful 41": that is `rf_gpu_device_loss_falls_back`'s own deliberately destroyed
     private device — its writes to destroyed buffers fail validation, so its submission never
     succeeds — reported through the process-wide GPU status log; not a race, not the shared
     device. The failure itself was timing: four patched jacks took the software GPU 0.65–1.0 s
     per frame against the test's 0.7 s spacing; the test now patches the probe it compares,
     0.25–0.42 s.) `RF_GPU_DEBUG=1` logs uncaptured errors and the convolution's frame times,
     `=2` every submission with its index, thread and whether the run lock is held. Tests:
     `rf_gpu_convolution_matches_cpu`, `rf_gpu_convolution_through_the_module_is_one_frame_later`.
278. [P7] CPU heatmap cost model per tree kind (`WORK_NS_TX` 330, `_INC` 230 per incident field,
     `_PO` 3600 per incident field, ns on one thread here) with one measured machine factor, instead
     of P5's 2 µs per cell for every kind (P5b: a reflector scene's first update overran its
     budget). Measured / modelled here: ghost 1.17, metal 1.19, knife 1.18, free space 1.97 (tiny
     raster, overhead); a second run (`RF_BENCH=1`) 1.41 / 2.71 / 1.83 / 1.50 — the machine
     factor exists for this spread; the office floor row (the test's diffraction order 2) did not
     finish within its 120 s cap, so the office / array / dish rows stay not measured. Test:
     `rf_heatmap_cost_model` (ignored; by default free space and the knife edge).
279. [P7] Not built, with reasons: (a) design C6.6's frequency-domain upconversion of the built-in
     modulators: it needs N = R·M FFT sizes and replaces the modulators' time-domain interpolation
     (the SDR's transmitters, D3: the RF feeds are the SDR's arithmetic) by a periodic block
     interpolation whose block-edge error the OLS does not discard, for every modulation (FM video
     included); the design marks it optional, the budget holds without it, and on the owner's
     16-thread machine the modulators cost ~0.1 core each (design F). (b) Sharing the heatmap's
     trace with the channel's (RF_DESIGN N.2): saves only on CPU-only machines (the GPU's trace is
     ms), and needs every record's amplitude, every incident field and the fans' pruning
     re-evaluated at the heatmap frequency to stay correct; the governor already cuts the CPU
     heatmap's trace with its level. Both stay in TODO.
280. [P8] The wedge of v0.8.100 (owner: after deleting / moving an antenna, a probe and a TX while
     the field was computing, the field never updated again; a new module stayed "tracing"):
     a GPU job took its device's run lock (`Ctx::run`, one job on a device at a time) on a
     tracer-pool thread, inside `pool().install`, then ran the CPU half of the trace
     (`trace_with`'s `par_iter`s, trace_cpu.rs 432 / 933 / 948 / 1167) on that pool. A rayon
     worker waiting inside a join executes other jobs of its pool — also the job another RF
     worker had just injected (an edit's channel trace while the heatmap traced; another
     module's job): that job asked for the same lock (gpu/mod.rs 257 `trace_on`, 338 `heat_on`,
     394 `synth_pairs` in v0.8.100) on the same thread below the frame holding it and waited for
     ever (std's Mutex is not re-entrant), or on a sibling whose stolen subtask the holder waited
     for. The lock stayed held: every later GPU job of every module (a new one's first) waited.
     GPU only (Auto with a hardware GPU — the owner's RTX — or a forced GPU tracer; the CPU
     tracer takes no lock in pool code), and only with a pool of ≥ 2 threads (16 threads: 4;
     this VM: 1, which never steals inside a join — why P4–P7's tests never saw it). The same
     flaw held the device-list lock (`STATE`) across `Ctx::create`, whose self-tests run on the
     pool. Fix: the run lock is taken only by the workers on their own threads before they hand
     the job to the pool (`Ctx::gate`, ≤ `GATE_WAIT_S` 10 s, then that job traces on the CPU and
     says so); the pool code knows it runs under that gate (`gpu::under_gate`: a thread-local
     the job sets and restores, so a job stolen into it is not under it); pool code that finds
     the lock not its job's never waits (`Ctx::hold`: one try, else "GPU busy" and the next
     backend, the variant not disabled); a device is made under a lock pool code only tries
     (`MAKE`; on the pool: "GPU starting"). Reproduced: `rf_pool_jobs_never_wait_on_the_run_lock`
     (a child process with a 4-thread pool; `RF_P8_LEGACY=1` / `RF_BENCH=1` also runs the
     v0.8.100 locking, `gpu::LEGACY_BLOCKING`). Tests: that one, `rf_stress_edits_mid_job_gpu`,
     `rf_stress_edits_mid_job_cpu`.
281. [P8] The governor could hold the field for ever too: a channel traced reduced was traced
     again only once the bucket was not owed (worker.rs 304), and the heatmap yields to that
     redo (heatmap.rs 795 / 854) — with an engine side (modulators, band feeds, the CPU
     convolution, measured by the wall time of its chunks) at or above the cap the bucket never
     fills: no redo, no heatmap, in every module (the governor is process-wide). Now the redo
     runs at the latest `REDO_MAX_S` 10 s after the updates stopped; the buckets' debt is bounded
     (`DEBT_MAX_S` 30 s of their rate: a 25 CPU-s CPU heatmap at 0.5 CPU-s/s owed 50 s); a GPU
     timestamp interval over `TS_MAX_NS` 10 s is an error (an unwritten / wrapped query: it owed
     the duty bucket hours), logged, not counted. The heatmap's own budget wait stays ≤ 20 s (P7:
     its rate drops first). Test: `rf_redo_runs_when_the_engine_takes_the_cap` (the engine side
     at twice the cap: levels [0, 2, 4] during the edits, the redo 15.6 s after them and the
     channel no longer pending, the newest heatmap 35.6 s after them — its own ≤ 20 s wait,
     waited for with `RF_BENCH`; the debt at its floor, −15 CPU-s). Async tests now end by
     waiting for their workers' jobs (`Rf::quiesce_for_test`): a trace left running on the
     shared tracer pool held up the governor test's warm-up past its cap in a suite run.
282. [P8] The watchdog (`rf/diag.rs`): every channel / heatmap job and GPU convolution frame is
     tracked (stages: gate, resolve, trace, paths → C_p, H, taps; field, image; device, GPU
     convolution); one past `job_limit` (Tracer, appended, 10–600 s, 120 s: generous — the office
     floor's full CPU heatmap is ~25 CPU-s here) is abandoned: logged with its stage, its device
     marked lost (the next job makes a new one: the stuck job holds the old device's lock), the
     tracer pool renewed when it was stuck on it (≤ `POOL_RENEW_MAX` 8 per process: the stuck
     threads stay), the buckets' debt cleared, and its module told: it replaces the worker (and
     the heatmap worker, which follows the channel's), its face shows "a job hung: abandoned by
     the watchdog, restarted (rf_log.txt)" for a minute (`vals::FAULT` 2), the stuck thread drops
     its result if it ever returns. A convolution frame abandoned sends the module back to the
     CPU convolution. Synchronous jobs (simtest, tests: reproducible runs that may take long)
     have no limit. Nothing is killed (threads cannot be). Test:
     `rf_watchdog_abandons_a_stuck_job_and_recovers` (a job hung by a test hook: abandoned at
     10.2 s, the next scene's channel and heatmap 0.2 s later).
283. [P8] A panic in a job is caught (`catch_unwind` round the pool work): logged with its stage,
     the worker's cache dropped, the face says "a job failed" (`vals::FAULT` 1), the worker goes
     on (before: the worker thread died with `busy` set, so the heatmap waited for ever). Every
     lock shared by RF threads is poison-tolerant (a panicked holder's data is taken over: the
     run lock, the device list, the governor, the mailboxes, the convolution's). Tests:
     `rf_worker_survives_a_panicking_job`, `rf_poisoned_run_lock_is_recovered`.
284. [P8] The RF job log for the owner: the last 200 events (each job's stages with times, its
     backend, fallbacks, GPU device made / lost, errors, panics, the watchdog's actions) in
     `rf_log.txt` next to the program (the performance log's place; `RF_LOG` sets another path;
     none from the unit tests), rewritten by the watchdog thread at most every 3 s and at once
     after an error (never on the engine thread), headed by the GPU state and the governor's
     report; its newest lines in the inspector, 30 in the performance log's RF section.
     `RF_DIAG_DEBUG=1` echoes them to stderr. Test: the watchdog test reads the ring.
285. [P8] Stress tests of the module as in the app run in a child process of the test binary
     with `RF_POOL_THREADS=4` (also a diagnostic setting of the app: the tracer pool's threads)
     and a hard limit the parent enforces (a wedge kills the child, not the suite): random edits
     (move / delete / add antennas, probes, TX, walls; powers; jacks; drags) while jobs run, the
     module removed mid-job and remade, a second module beside it; every burst must settle (the
     newest channel and heatmap) within 60 s. 5 s of edits per scene by default (CPU: the ghost and
     the office floor; the software GPU here: the ghost, the office with `RF_STRESS_ALL=1`),
     `RF_BENCH=1` 120 s and every scene. Tests: `rf_stress_edits_mid_job_cpu`, `_gpu`.
286. [P8] The built-in modulators on the face (owner: "the choice of modulation … and a
     frequency … so it is not randomly placed on the band"; owner I.8): a selected TX fed by
     Video i / Audio j shows that modulator's settings, and the tool bar's *Modulators* shows all
     eight (the TX each feeds, whether its input is patched) — bound to the module's existing
     params (`v{i}_mod` / `_f` / `_db` / `_dev` / `_snd` / `_snd_db`, `a{j}_mod` / `_f` / `_db` /
     `_dev` / `_depth` / `_emph`; no new state, keys unchanged), only what applies to the chosen
     modulation (FM deviation for FM video, deviation and pre-emphasis for WFM / NFM, depth for
     AM; DSB / SSB nothing more). The carrier is shown and set as an absolute frequency (band
     start + the param's offset, 0–3000 MHz bands), clamped to the band, its range beside it;
     each fed carrier is a tick on |H(f)|'s axis. A modulator's change is the feed's, not the
     scene's: its modulation, level, deviation or sound send no channel job; its carrier sends
     one (the paths' levels at the carrier, a TX on an automatic design frequency is the antenna
     for that carrier) that keeps the traced paths — the trace cache is keyed by the antenna's
     design (type, settings, an explicit f0), not by its pattern table: the pattern enters the
     trace only through the trees' amplitude cutoff (−120 dB), the path coefficients are
     evaluated with the new antenna. The heatmap of a TX on auto is drawn again (its pattern at
     the heatmap frequency changed). The description no longer says "in the inspector". Test:
     `rf_modulator_changes_do_not_retrace` (auto and explicit f0: no job for mode / level /
     deviation / sound, a carrier's set without a trace, its overlay at the new carrier).
287. [P9] Performance pass, behaviour unchanged (owner: "as quick as we can make it without changing
     its behavior", the office floor first): every change keeps the channel sets (H per pair, noise,
     overlay) and the CPU heatmaps (raw field per TX and cell, cover counts, image) bit for bit on
     the office floor, the two-element array, the parabolic dish and the ghost scene (module
     defaults, CPU tracer, fixed heatmap grid; `rf_p9_dump` into two directories, `cmp`), the
     regression patches identical. No default, quality level, governor constant (`cpu_cap`,
     `LEVEL_COST`, settle budget) or computed quantity changed: only how the same numbers are
     reached. Measurements (2-core VM, one tracer thread) in ARCHITECTURE *P9*. Tests:
     `rf_p9_dump`, `rf_p9_bench`, `rf_p9_edit_latency` (ignored; `RF_BENCH=1` / `RF_P9_DUMP`).
288. [P9] C_p from tables of distinct events (`channel::coefs`): a pair's paths repeat their
     reflection and transmission events (every diffracted path through a vertex carries its
     incident chain's walls once per out chain: office floor 49 930 reflections / 2 708 distinct,
     109 347 transmissions / 4 137 distinct). Each distinct (primitive, |cos θ| bits) is evaluated
     once per grid frequency; `path_coef_with` multiplies the tabled values in `path_coef`'s
     order (the same products). The exact cutoff of `trace_with` goes through it too (one
     frequency, in parallel; `Vec::retain` in order). Office C_p + H + taps 2.15 → ~1.0 s.
289. [P9] Slab and material arithmetic without repeats: `slab_rt_faces` takes the complex root
     √(ε − sin²θ) once (Γ from it, `gamma_s`; `gamma` took the same root again); the tracer's
     records take R and T from one slab evaluation (`Surface::refl_trans`, the values `refl` and
     `trans` return); `Material::eps_c` keeps the P.2040 power laws' results in a 256-slot
     per-thread cache keyed by (material, f bits) — the same value, computed once per frequency.
290. [P9] libm calls that cost more than the arithmetic around them, removed where the result is
     provably the same: `utd_f`'s `p.floor() as usize` → `p as usize` (equal for every p, NaN
     included); UTD's `round` → `physics::round_ha` (exact half-away-from-zero, sign of zero kept,
     `f64::round` beyond 2^52; test `rf_p9_round_ha_is_round`, 116 000 values incl. halves and
     random bit patterns); the Hankel expansions' |term| = |re| + |im| (each term is exactly real
     or exactly imaginary, so hypot(v, ±0) = |v|). These matter on targets without SSE4.1 (this
     VM's default x86-64); the Windows build (`target-cpu=znver4`) inlines floor / round anyway.
291. [P9] Work hoisted out of loops: the CPU heatmap computes a quad's interpolation angles
     (`RayTree::quad_w` / `QuadW`, `quad_weight` goes through it), its vertex's face tables, the
     UTD leading factor (`physics::utd_pre`; `utd_wedge` = `utd_pre · utd_sum`) and a facet's PO
     description once per quad at its first cell (most quads of a dense scene's fans cover 0–1
     cells); a fan's level-0 cell angle is reused when its virtual source is its origin. `synth_h`
     runs four paths' delay phasors side by side and still adds each bin's terms in path order.
     The tracer's casts take a slice, not a new `Vec`, for their skip list. The launch rays'
     amplitudes and pruning levels (a vertex fan: one wedge coefficient per incident field per
     ray, ~2 M on the office floor) are computed in parallel (`par_iter`, order kept) in
     `trace_tree` and in the GPU engine's launch: no gain on this VM's one-thread pool, a wall-time
     gain on the owner's 4-thread pool (not measured).
292. [P9] Not done, for the owner (each would change results or a decision): (a) the CPU
     heatmap raster is ~95 % UTD arithmetic per (cell, beam, incident field) — 42 M wedge
     coefficients on the office floor, ~0.4 µs each, every one distinct (sin / cos / log per
     term); faster needs approximations (f32 or polynomial sin / cos / log as the GPU's
     shader, or skipping incident fields far below a cell's strongest): small, but not bit-exact
     changes. (b) `cpu_grid`'s floor of 64 cells across ignores `hm_cpu_s` (2 s): the office
     floor's level-0 CPU heatmap costs ~18 CPU-s at 64 × 51 (the budget would give ~28 across);
     a lower floor changes the image size (P5 / P7 decision). (c) Sharing the heatmap's trace
     with the channel's (DECISIONS 279 b): the heatmap re-traces at its own frequency (~1.3 s of
     its office update). (d) GPU (lavapipe only here, so not measured): pipelines are built once
     per device (no per-job pipeline creation found); the GPU convolution allocates its feed,
     noise-offset, output and two part buffers and a bind group per frame and re-uploads H with
     the 2 MB noise table on every new channel set — pooling them is a candidate on a real GPU.
     (e) `cargo` profiles / target features unchanged (e.g. `-C target-feature=+sse4.1` for the
     Linux build would inline floor / round everywhere).

## Diagnostics
293. Hiccup recorder (`src/hiccup.rs`): always on (`hiccup::ON`, set by `main`) because the
     owner's drop-outs happen while another program runs and cannot be scheduled: a ring of the
     last ~30 s, written with relaxed atomics only (12 ns a record here), dumped automatically
     2 s after an audio under-run (≤ 1 per 30 s) by a low-priority thread. Nothing it does
     feeds back into pacing, audio, decoding or outputs; the only new calls on the hot paths are
     clock / thread-CPU reads, the record stores and (UI thread, once per update) a
     non-blocking `device.poll` plus one `on_submitted_work_done` probe. The surface acquire
     (`get_current_texture`) happens inside eframe and is not separately timed: the record
     carries the whole time outside the app's update (paint + acquire + present), and the GPU
     probe tells GPU queuing apart from a blocked present. Thread CPU on Windows:
     `QueryThreadCycleTime` (precise) rather than `GetThreadTimes` (clock-tick granularity),
     scaled by a calibrated cycle rate. Context-switch counts per thread are not recorded (no
     cheap per-thread API; wall − CPU of the work sections shows preemption). RF module GPU
     time is not recorded (reading `rf::budget::gov()` would create the governor early and
     change its token start).

## Build / workspace
294. Cargo workspace (v0.8.103, branch `ws-split`), for faster day-to-day compiles only — no
     behaviour change: files moved unchanged (only `crate::` paths rewritten to the new crate
     names), every test moved with its code, both regression sets identical. Crates:
     `ntsc_base` (dsp, standard, stage, prof, pattern) ← `ntsc_signal` (encoder, vbi, decoder:
     one crate because encoder → vbi → (tests) decoder → encoder) and `ntsc_stages` (the
     signal-chain stages) ← root package `ntsc_synth` (lib `ntsc_core` with everything else, bins
     `ntsc_synth` / `simtest`). The cuts follow the real `use crate::…` graph: these three groups
     only depend downwards, so no cycle had to be broken. `ntsc_core` re-exports them under their
     old module paths (`pub use ntsc_base::dsp;`, `pub use ntsc_stages as stages;` …) so the code
     above them and both bins are unchanged. Release profile unchanged (fat LTO, 1 CGU, opt 3,
     panic abort) and kept at the workspace root, where it applies to every member: with fat LTO
     all crates are optimised as one module, so cross-crate inlining in release is as before.
     fastdev (no LTO across crates) relies on `#[inline]` for small functions called across a
     crate boundary in per-sample loops: the per-sample `dsp` / `standard` / `prof` helpers already
     carry it; the functions without it that now cross a boundary are called per line / block /
     frame or once (design, setup), so none was added. NOT split (TODO 20): the radio-waves
     module `rf` and the patch engine / modules are mutually dependent (`rf::module` implements a
     patch module and uses `sdr` / `rf_tx` / `viz`; `patch` uses `rf::heatmap::RfImage`,
     `rf::worker::Overlay`, `rf::scene_json`, `rf::test_cap`; the rf test files p3, p5–p9 (61 of
     the 114 tests) use patches / presets) — separating them needs more than mechanical moves.


## CRTX (the CRT Simulator's tube as the display)
295. CRTX (v0.8.104): the owner's CRT Simulator (its own project folder, never
     modified from here) is imported unmodified as workspace crates `crates/crt_core` (tube physics,
     CPU), `crates/crt_gpu` (Vulkan ray-query renderer) and `crates/crt_audio` (crt_gpu's sound types;
     its room sound is not used). Update them by copying that project's crates again (since v0.8.108 crt_gpu's
     renderer carries this program's virtual-camera changes, 299a, which a fresh copy needs again); NTSC Synth's own
     code is `crates/ntsc_crtx` (host) and `src/crtx_ui.rs` (view, tab). The boundary is the CRT
     project's INTEGRATION.md: this program's receiver does everything up to and including the drive
     pulses its H and V oscillators send the deflection output stages and the cathode drive (sync
     separation, AFC, V oscillator, φ2, DC restore, AGC, Y/C and colour decoding, contrast /
     brightness / colour, ABL, the video output stage `crt_bw`, vertical blanking: rows 0..height carry
     picture); the tube does the deflection stages and yoke, gun, EHT, beam, mask, phosphor, glass,
     cabinet, room, camera. Hence the CRT app's test chassis (its sync, holds, contrast, brightness,
     beam limiter, video bandwidth) is not in the CRTX tab. Decisions taken:
     a. Drive (`decoder::DriveField`, `want_drive`): H drive = every timebase line's 0H minus the φ2
        residual `dx` (the 2D screen shifts the row right by dx; the tube gets the timing, so the row is
        not shifted), the V drive = `VEvent::t`, lines = the 2D path's own R'G'B' formula (test
        `crt_drive_matches_the_picture`: equal to the 2D picture's pixels within rounding with an ideal
        output stage) not clipped to 0…1 but to −1…1.5 (the tube cuts off below black and follows
        overdrive to 1.5; the 2D screen's clip at 0…1 is the 8-bit screen's), through `crt_bw`'s
        low-pass when set. Fields without enough lines still send H / V drive (black guns).
     b. The 2D screen work stops (`Decoder::picture` off: no RGBA rows, woven frame, screen light,
        pictures; no pacer / capture card) unless a recording runs — the recorder keeps taking the 2D
        picture (recording the CRTX view: TODO 21). The main TV's own receiver in the patch (Composite
        out patched) keeps its 2D picture: the Composite out re-encodes it.
     c. Picture to the UI by readback (INTEGRATION.md's implemented path): the tube keeps its own
        Vulkan device; each frame's RGBA16F output is copied to the CPU without waiting
        (`record_readback` / `take_readback`) and uploaded into a wgpu texture drawn by an egui paint
        callback, tone mapped as the CRT app's `present.frag` SDR path (roll-off s/(1+s/6)·1.1, sRGB,
        dither). One frame of latency, 8 bytes a pixel each way. A shared Vulkan device (zero copy) and
        HDR output: TODO 21.
     d. Pacing: the tube thread runs on its own clock at "Tube frames a second" (default 60, the CRT
        app's default) and draws real time × the speed slider of stream per frame (time-based, never a
        count of frames), at most 0.1 s a frame; it takes drive packets as it needs them. The drive
        queue (8 fields, as the 2D display queue: the same picture latency against the sound) is the
        simulation's back-pressure; while the tube takes none (start-up: device, calibration, shaders;
        a rebuild) or stalls past DISPLAY_STALL, the receiver goes on by the clock, a field per period,
        dropping the oldest (the tube jumps over the gap). Free-run ends as soon as the tube makes room
        within the clock's next field (test `crtx_drive_paces_the_simulation`). The tube's stream clock
        only goes forward (`DriveClock`: a new receiver or another drive source continues one field
        after the last drive).
     e. Opening CRTX switches the set on with the CRT app's power sequence (relay, scan and EHT up in
        0.3 s, degauss after 1 s through a PTC that is weaker when still warm, cathodes heating with
        2.6 s: picture after about 2 s, full after about 8; the set's power key — click it — and the
        tab's Power off: spot killer, scan collapse, afterglow). Closing CRTX unplugs it: it cools
        (cathodes 25 s, PTC 90 s), so reopening soon comes back fast. A calibrated tube is kept for
        reopening with the same construction.
     f. GPU budget: the CRT project's governor (cuts the frame into submissions of 4 ms alone,
        1.5 / 1.0 / 0.5 ms while another program's GPU work shows; budget 8 ms mean / 10 ms most, its
        settings in the tab) — it never changes picture or sound. The tube thread is the process's
        normal priority (below the UI thread). (Room sound and HDR: entry 296.)
     g. Not on the Linux test machine: Mesa llvmpipe runs the whole path (drive locks the tube at fH /
        field rate, frames come back at the view's size) but its screen stays dark — also with the CRT
        project's own bench drive, so it is the driver, not the drive; the lit-screen check
        (`tube_thread_draws_frames`, CRTX_TEST_LIT) is for a real GPU.
296. CRTX, everything of the CRT app's except DLSS (v0.8.105, owner: "put the RTX audio back in AND HDR,
     forget about DLSS"; v0.8.104 had left both out — that was not the owner's call to make, so 295's
     "room sound off" and "SDR only" are replaced here):
     a. RTX sound: the CRT app's whole sound path and panel (room by rays, heads / HRTF, ambisonics,
        exact reflections, traced echoes, small TV speaker, case, wave-solver bass with its auto
        coarsening, wave effects, ears, debugging views, arrival graphs, test sounds, volume), on by
        default as in the CRT app (`LiveParams::default`, not `hosted`). Its source is what NTSC Synth's
        speakers play (the programme, untouched up to there; or the chosen test sound): the ears
        (`ntsc_crtx::sound::Ears`: TV speaker, case, bass before, binaural, bass after, limiter) run in
        NTSC Synth's own output callback (`audio.rs` → `sound::process`, never waits), at the device rate;
        the room's worker and the GPU side run in the tube thread as in the CRT app's frame. Muted while
        the set is off and for 2.5 s after switching on (the CRT app's sound-unmute time); with the room
        sound off the speakers play the programme as before. The sound's delay (the convolution block,
        the bass's wait) is matched by the picture: the drive queue grows by that many fields
        (`DriveQueue::extra`). Needs the speakers on (Audio tab), as any sound here.
     b. HDR: the tube presents straight to the display (`ntsc_crtx::present`, the CRT app's
        `pick_format` / swapchain / `present.frag`: scRGB FP16, else HDR10 PQ, else SDR) on a child
        window the UI keeps over the video rectangle (Windows; `HTTRANSPARENT`, so the mouse reaches the
        program's window; shown once the tube presents there; moved with Detach video, the old one
        destroyed once the tube has moved on). No readback then. "Draw straight to the display (HDR)"
        (on by default on Windows) and "Allow HDR" in the CRTX tab; off, or when the window cannot be
        presented to, the v0.8.104 readback path (SDR tone map in this program's window) is used. Known
        cost of a child window: egui popups / tooltips that open over the picture are hidden behind it.
297. CRTX timing and sound fixes (v0.8.106):
     a. The tube's frame clock (`FrameClock`): the tube draws k frames per field of the TV's system
        (CRTX tab "Tube frames per field" 1–4: 59.94 / 119.88 / … or 50 / 100 / …), each frame exactly a
        k-th of a field of stream (× the speed), the frame grid starting on a retrace — the frames hold
        still against the scan (a free 60 against 59.94 beat into slow bands, owner). Frame slots run on
        the wall clock; a frame draws every slot passed since the last (more after a slow frame), at
        most 0.25 s of them, the rest skipped (the receiver dropped that drive). Replaces "real time of
        the frame, at most 0.1 s", which lost the excess of every frame slower than 0.1 s: the tube took
        the drive slower than real time, and with the receiver paced by the drive queue the sound
        drained (hiccup log 2026-11-08 19:44 UTC: 98 % of real time, receiver blocked on the queue
        79 %). Out of drive the frame stops on the grid. Guard: `frame_clock_keeps_real_time`, and the
        GPU test measures drawn + skipped + owed-for-want-of-drive against real time (within 3 %).
     b. The hiccup recorder gets the tube's frames (`tube` rows: real time, stream drawn / skipped,
        slots owed, queue depth, out of drive) through `ntsc_crtx::HICCUP`; the verdict names the tube
        when the receiver waited on its queue.
     c. RTX sound bug: a room made again (the output's rate changed — e.g. the speakers switched on
        after CRTX opened, the room first made at 48 kHz) installed its ears, then the old room's drop
        took them out: the speakers played dry until the sound was switched off and on. A room now
        removes only its own ears, and the old room goes first (`a_new_room_keeps_its_ears_when_the_old_one_goes`).
298. CRTX lag on a bright picture (v0.8.107). Cause, measured here (`bench_bright_cost`, CPU; the
     beam passes' size is the entry count by construction): the tube merges a beam run only while
     the gun current stays within 1.2 % of peak current (`crt_core`, `Crt::step`). The gun current
     is the drive to the power 2.35, so the same noise on the drive is a large current step at white
     and a small one at black: with noise of 0.01 on the drive (the receiver's RF noise), a dark
     field is 44 500 entries (runs of 4) and a mid-grey or white one 135 000–171 000 (every sample
     its own entry). `advance` took 6.7 → 12–13 ms a field (2-core cloud machine) and the beam
     passes 3.5 × the entries (RTX 4070 profile from the CRT app: beam samples 1.2 ms → ~4 ms).
     Two things of this program's own made it a lag of the whole program:
     a. The tube thread waited for the last frame's GPU work before its `advance`: CPU and GPU took
        turns, a frame took the sum. Now the frame's CPU part (settings, power, sound room, the
        drive, `advance`, the hiccup row) runs first, while the GPU may still draw the last frame;
        then the fence; then everything that touches the GPU (readback, rebuild — it drops the old
        tube's entries —, presenter, size, timings, record, submit). A late frame takes the longer
        of the two instead of the sum.
     b. The frame clock (297a) drew every slot passed since the last frame, up to 0.25 s: a tube
        slower than real time drew more each frame, each slower than the last (up to 15 fields a
        frame, ~4 frames a second, the GPU and a core taken all the time), and 15 noisy fields are
        2.5 million entries, of which the renderer takes 960 000 (`MAX_SAMPLES`): the newest fields
        were not drawn. Now at most 2 fields a frame (`FrameClock::most`, 2 × frames per field), the
        rest skipped: one late frame is caught up without loss, a tube too slow for real time
        drops fields at a steady rate instead of slowing down step by step. Real time is kept
        either way (skipped drive counts). Guard: `frame_clock_keeps_real_time`.
     c. Hiccup recorder: a second tube row a frame, `tubecost` (advance, the last frame's GPU work,
        beam entries, time waiting for the GPU, the frame slots' time); the dump's summary gives the
        tube's frames a second and their cost (`tube_cost`).
     Not changed (the CRT Simulator's crates stay unmodified, 295; owner): the run tolerance itself.
     A tolerance on the drive (gamma-encoded, as the eye sees steps) instead of the current would
     make the entry count independent of the level — TODO 22.
299. CRTX virtual camera (v0.8.108, owner: "a virtual camera inside CRTX that can move XYZ and
     rotates/twist using slider settings … the CCD camera module can take this camera's recording as
     input", for video feedback). Owner's choices: a second camera (not the view's), roll added in our
     copy of the CRT crates, a new source module.
     a. Exception to 295's "imported unmodified", owner-approved: `crates/crt_gpu/src/renderer.rs`
        is changed (a fresh copy of the CRT project's crates must carry these again):
        - `Camera::roll_deg` (twist about the line of sight, clockwise from behind) and
          `Camera::basis` (level right/up, turned by the roll) where `fill_globals` made its basis;
          the still-camera key includes the roll.
        - A second view (`SecondView`): its own descriptor set (every binding copied from the main
          set but the view's — `VIEW_BINDINGS`: uniforms, film, history, image, bloom, shade, frost,
          room-half, upscaler images; later writes mirrored in `write_buffers` / `write_tlas`), its
          own uniforms and target (`make_target` / `write_target`, out of `resize`) and readback
          (`record_copy` / `take_copy`, out of `record_readback` / `take_readback`). API:
          `set_second_view(size)`, `set_second_camera(camera)`, `second_size`,
          `record_second_readback`, `take_second_readback`.
        - Each frame, after the main view's last timestamp: emit (the phosphors' light onto its
          film; the per-slot glow and big-slot records the main camera pass has already read are
          written again for it), camera (half-room pass when on), frost, glare — profile labels
          "camera 2…". Its globals are the main's with its camera: one field's light summed (a video
          camera, not the eye's persistence), its own still frames (edge smoothing, jitter, still
          reuse — with the main's settings stillness —, frost history, shadow rays and their blend:
          the shade buffer is per view, and with the main's flag a moved second camera kept its old
          shadows: llvmpipe test, half the light), no metering (`reuse.w`), no macro stop-down, no
          debugging views, no upscaling. Shared with the main view: what the tube does for a view
          — the lit shape is tracked where either camera is close (`view_near`, boxes joined), but
          the spot's narrowing with zoom and the big-slot / glow level of detail follow the main
          view (the second camera close up while the view is far sees the wider spot).
     b. `ntsc_crtx::vcam`: `VCam` (on, position m, pan / tilt / twist °, field of view °, picture
        320×240 / 640×480 / 960×720), `Settings::vcam`; the tube thread sets the second view after
        the fence (between frames), its camera each frame, records its readback with the frame and
        puts finished pictures in `vcam::FEED` (the newest 9, RGBA16F); cleared when the camera goes
        off or the tube thread ends. CRTX tab: "Virtual camera" (sliders, From the view, Aim at the
        screen, Reset).
     c. Patch module "CRTX camera" (`crtx_cam`, Io, R / G / B out): each frame two pictures about a
        field apart (≥ 0.75 field: the older to the first field's rows, the newest to the second's —
        an interlaced camera's two scans), bilinear to 720 × the raster's rows, × 2^exposure, Rec.709
        OETF (what the Camera module's input inverts; highlights above 1 continue the curve, to 4).
        Held while no new picture comes; black without any. Guard `takes_two_pictures_into_the_two_fields`.
     d. The loop's delay is the drive queue (8 fields, + the RTX sound's delay fields while it plays)
        plus the readback (about a frame): longer than a real camera-to-monitor loop (1–2 frames).
     Guards: `virtual_camera_matches_the_view_and_twists` (GPU, llvmpipe: put where the view is, its
     picture equals the view's; twisted 180° it equals the view's turned, 1.8 %), `virtual_camera_aims`.
300. CRTX tube camera: Saticon and vidicon (v0.8.109, owner: "recreate a Saticon and Vidicon tube
     camera … the power of RTX Rays AND our electron path / Boris integrator … Do not recreate the
     lens … You can use 50% of our total available RTX rays on the 4070 … accurate debug visuals …
     the camera position and its tube and the rays and electron path … must NOT be an
     approximation … make the camera's control sliders smooth"). Owner's choices: three tubes only
     (R, G, B; the prism is the lens's side, not simulated), the debug view at true size only, the
     2/3" and 1" tubes. The virtual camera (299) is the lens: its picture is the light on the
     faceplates. Code: `crates/ntsc_crtx/src/tubecam/` (spec, fields, trace, prep, target, optics,
     gpu, `shaders/`), the "CRTX camera" source (`src/patch/modules/crtx_cam.rs`).
     a. Sources: Hitachi Saticon H8397A (2/3") and H8362 (1") data (1977); Hitachi vidicons (1964);
        Hamamatsu vidicon data (8844, 2/3"); Matsushita S4092; RCA/Hitachi 7735A (1"); patents
        US 4,587,456, US 4,716,468, US 4,682,077 (diode gun, mesh ~50 % open), US 4,668,891;
        Philips Technical Review 27 (1966, the Plumbicon camera's FET head amplifier: 200 Ω
        equivalent noise resistance, 25 pF input). Datasheet values used and what is fitted:
        `spec.rs` (each assumption says so where it is set).
     b. Electron optics (CPU, at setup; `fields.rs`, `trace.rs`): axisymmetric Laplace solve of
        the wall electrodes (G4 with the mesh, G3, ramp to G2; SOR), the mesh–target gap's uniform
        decelerating field, the focus coil from current loops (elliptic integrals), the yoke from
        Biot–Savart over saddle-coil wires (cos φ spacing) on a 3D grid. Electrons pushed with
        the Boris integrator, leapfrog, the step adapted (1/100 gyration, 1 % speed change, a
        spatial limit, ≥ 1 fs); stopped exactly on the mesh plane, energy set to the mesh's
        potential (the gun's field sum is good to a few volts in a thousand; the landing needs a
        fraction of a volt), traced to a 3 V surface; landing decided from the transverse energy
        and the cathode's thermal spread (Γ(2, kT)). The gun: a Gaussian crossover 2 mm (Saticon;
        vidicon 1.5 mm) behind a 30–40 µm G2 aperture (assumed), the electron through a point of
        each. Setup as a technician does it: the crossover's σ bisected until the traced spot's
        σ is the datasheet's (amplitude response at 400 TV lines read as the beam's, exp(−2π²σ²f²):
        H8397A 45 % → 6.6 µm; 7735A 30 % → 11.7 µm; 8844 25 % → 8.7 µm; H8362 8.9 µm assumed);
        focus by golden section over the coil current; the yoke's linear map and size from traced
        landings. G2 placed by the one-loop focus formula at the datasheet's field; the yoke's
        length per tube by traced scans for square landing. Found: focus fields 49.9 G (H8397A,
        datasheet 50), 51.8 G (H8362, 52), 50.1 G (8844, 50), 40.0 G (7735A, 40). Landing tables:
        17 × 13 nodes over ±0.52 of the raster, 256 electrons each: centre, a 16² density profile,
        the acceptance over −1.5…0.5 V. A tube is set up on a thread of its own (`prep`, ~10 s on
        this machine's CPU) and kept for the session; while it is, the source is black and the
        CRTX tab says so.
     c. Target (`target.rs` reference, `tube_target.comp`): the layer as capacitors (εr, thickness:
        Saticon 4 µm / 6.3, vidicon 2 µm / 4.5); photoconduction blocking (Saticon: j = s E (F/F0)^0.6)
        or ohmic (vidicon: j = K(V) E^0.65, K log-quadratic through the 7735A's three points); dark
        current (Saticon 0.5 nA; vidicon through 15/30/60 V, doubling per 9 °C); three traps (share,
        capacity, release); bias light; the beam's read dV = −(j A(V)/C) dt with the tables'
        acceptance. GPU: one invocation per element (2 a picture row by default; 1 or 3 by the
        source's "Target detail"), every frame: exposed over its slice of the camera's clock, read
        by each line of each field whose spot reaches it at the moment the spot's centre (the
        tables blended) is over it (8 steps across the spot), the charge to the sample the beam is
        at (fixed point, 1e-21 C) spread over the time the beam takes to cross the element's width
        (one sample each took a sub-step's charge at first: elements and samples beat into curved
        vertical stripes, seen in the picture test), none past the field's end (the 525 raster's
        last half line, blanked as a camera's is). Fits (tests): sensitivity H8362 0.296 µA at 10 lx (datasheet
        0.3), 7735A 0.189 µA (0.2); lag at 1/20 s (the third field after the read as the light
        goes out, against a dark run: the earlier test took 1/30 s and the last dark field as
        black) Saticon 2.3 % from 0.4 µA with 5 nA bias (< 3 %), vidicon 19.4 % from 0.2 µA (20 %:
        its first trap fitted to share 0.5, release 50 ms). GPU against CPU (same tables, Saticon
        1", 10 lx): 0.2986 against 0.2963 µA; lag 2.8 against 3.3 %.
     d. Optics (`tube_optics.comp`, ray queries against an acceleration structure of the tube's
        surfaces, `optics.rs`): rays from the exit pupil (the f-number's cone, telecentric:
        assumed) aimed through the faceplate at points of the layer; Fresnel at the front, into
        the layer (absorbed over its optical depth per band), a share sent back diffusely, the rest
        out of the beam side to the mesh (its open share passes, its wires reflect diffusely, 0.4)
        and the electrodes and G2 plate (0.15); from inside the glass, Fresnel and total internal
        reflection at the front (halation); rim and target ring black. Energy split
        deterministically at each surface (deposits exact; one branch followed carrying the sum),
        so the direct light has no ray noise; what lands after the first pass is flare (128 × 96
        cells a tube, fixed point). The light on an element: the lens picture × the share taken at
        once (D) plus the flare there, over the share taken in all (A): the datasheets' sensitivity
        is for a whole lit target. Fitted: the diffuse share to the datasheet flare (a black patch
        a tenth of the picture high in white, green tube, f/4): Saticon 0.04 → 0.89 % (1 %),
        vidicon 0.28 → 4.75 % (5 %, the H8397A's figure for vidicons); red flares more (4.5 % on
        the Saticon: a third of red crosses the layer to the mesh and electrodes). The halation
        ring at 2 t tan θc (4.4 mm on the 1") is there (test). Budget: the source's share (≤ 50 %)
        of the renderer's measured ray capacity a frame; rays a cell follow last frame's queries
        (8–4096, a quarter a frame at most); the renderer's own frames plan with the rest
        (`set_rays_taken`).
     e. Clock and scan: the camera's time runs with the time the CRT draws: each tube frame it scans
        as long as the frame drew (`advance`'s to − from, at most 2 fields), on from where it
        stopped, with that frame's lens picture. Stream the drive skipped (a late frame) the camera
        skips too, so its fields stay whole; it is not locked to the TV's raster (a camera is not,
        unless genlocked). (First tied to the stream's positions: on a slow GPU every frame skips
        stream, every frame was a jump and no field was ever whole — the llvmpipe end-to-end test.) The scan is the patch's raster: its line
        timing, each field's first picture line, its rows (field parities), 720 samples. A field
        the slice finishes is copied back and handed to `tubecam::FIELDS` (the newest 5): signal
        currents (A) per tube, line, sample, and the black (dark + bias) current.
     f. The source "CRTX camera": Pickup (Lens picture — 299's path, kept —, Saticon, vidicon;
        default Saticon), tube size, iris (f/1.4–22) and auto iris (green's mean to 40 % of white,
        its 98th percentile under 100 %, a seventh of the way a field), target voltage (vidicon),
        beam current (× rated), focus (× best), bias light (nA), faceplate temperature, the RTX
        share, target detail. Electronics per tube: the FET's noise (its 200 Ω across 25 pF: a
        current noise rising with frequency) and the beam's shot noise, a 5.5 MHz 2-pole
        Butterworth, black set (the dark and bias current), white balance (exact: the bands'
        shares through the layer's response, so it holds at every level), gain (the rated white
        current = 1 × 2^exposure), aperture correction (cosine, 2 samples and the field's lines
        either side), gamma correction to Rec.709 of the light (the vidicon's 0.65 undone), white
        clip 110 %. SNR on white 40.6 dB (5.5 MHz, unweighted; test). The output is camera video
        (R′G′B′) for an Encoder.
     g. Debug view (CRTX tab, Tube camera → Show it in the room; `tube_overlay.comp`): lines into
        the CRTX picture at true size where the camera stands: the lens's point, its view's corner
        rays and lines to the target's corners (the image it forms: the target at the image
        distance scan height / 2 / tan(fov/2) behind the lens), the tube's glass, scanned area,
        mesh, G4, G3, G2 and its aperture, the focus coil's winding space and the yoke's wires as
        the fields were computed from them, the electrons' paths traced for the tables (centre,
        corners, edges' middles), where the beam lands now, and the light's rays the optics
        traced this frame from the brightest cell of the chosen tube (their light by brightness).
        On top of the picture, no depth test (a debug view).
     h. Exception to 295 extended (crt_gpu, owner-approved for the CRT crates' use here):
        `second_output`, `second_drawn`, `second_light_fields` (300m), `set_rays_taken`, `Accel`
        public with `accel_triangles` / `accel_instances`.
     i. Sliders (owner: "stepped and staggered"): egui's smart aim rounded drags to centimetres and
        whole degrees (off, fixed decimals); the camera glides after its sliders, critically
        damped, 50 ms (`vcam::Follow`), pan and twist the short way round. Guard `follows_smoothly`.
     j. Not modelled: the lens and prism (owner); the beam's space charge; the charge pattern's
        own lateral field on the landing beam (tables traced to a uniform surface: no beam
        bending at sharp highlight edges); the mesh's pitch (moiré); spectral response beyond the
        three bands; the dark current's shading. Run on llvmpipe only: the cost on the RTX is not
        measured.
     k. (v0.8.110, owner: "CPU showing 220% … the crt is flickering … my actual CPU showing 20%")
        The electronics took 28 ms a field on one thread, two fields a frame: the patch thread's
        frame (the CPU meter: its time over the frame period) passed real time and the CRT's drive
        ran dry, one core busy. Now each line runs in parallel (rayon; its noise seeded by the
        field and the line), one 64-bit draw makes each Gaussian (Irwin–Hall of its four 16-bit
        parts, as `Rng::gauss`), the gamma corrector is a 4096-entry table: 6.8 ms a field on this
        2-core machine, less with more cores. Guard `bench_electronics` (timing, --ignored).
     l. (v0.8.111, owner: "CRTX starts running at 30 FPS when the virtual camera is on. It should be
        at 60fps") The optics' rays followed the share of the measured ray capacity alone: up to
        half the GPU's rays a frame on top of a frame the renderer already fills, the tube's passes
        outside the renderer's timing; a frame past one refresh is shown at 30 a second. Now the
        tube's passes are timed (GPU timestamps: optics, target, debug view; the CRTX tab shows
        them) and the optics get only the time the frame has left: the frame's GPU work (the
        renderer's last frame, the target, the debug view, the optics) within 88 % of the period,
        the optics within the source's share of it, never more rays than the share of the measured
        capacity; down by half at most, up by a quarter a frame (`rays_for`). The target's charge is
        summed per workgroup in shared memory, one global add per field, line and sample of its
        block, instead of a global add per read: the same signal (GPU against CPU unchanged), about
        a twentieth of the global atomics. The target itself is not governed (its cost is its
        elements', set by Target detail): if it alone passes the period the frame still drops, and
        the CRTX tab's GPU line shows it. Guard `optics_get_the_time_the_frame_has_left`.
     m. (v0.8.112, owner: "Every 1 or 2 second a brightness flash overcomes the camera now and it
        freezes during that too") Three faults found in the code (not seen on the RTX):
        1. The virtual camera's picture sums the fields its frame drew: a late frame (two fields)
           holds twice the light, and the tubes took it as one field's — a flash with each late
           frame, and v0.8.111's budget ran frames near their edge. The renderer now says how many
           fields' light the second view's picture holds (`second_light_fields`: the frames it sums
           × the drawn time × the field rate); the tubes divide by it. Guard: the GPU target test
           runs on a picture of twice the light marked as two fields (the same 0.2986 µA).
        2. The auto iris never worked: the patch engine sets every module's knobs from their nodes
           each frame (`sync_nodes`), so the f-number it wrote to the Iris knob was undone each
           frame. It keeps its own f-number now (the knob: where it starts, and the manual
           setting), a step each field read, about half a second to settle; the CRTX tab shows the
           f-number in use. Guard `auto_iris_holds_its_own_setting`.
        3. A lapse of the source's request (a second) or a tube being set up destroyed the camera:
           the GPU waited, the target was made anew at 0 V and read bright on its first field. It
           is kept through lapses now, made anew only after 5 s without the source; a fresh target
           starts at the beam's landing floor (where the centre's acceptance falls to 2 %).
        Also: the frame's GPU work is kept within 75 % of the period (was 88 %), and after a late
        frame the optics halve at once.
     n. (v0.8.113, owner: "After a minute of usage with the virtual camera … it starts visually
        lagging/freezing/staggering. Only the camera.") The source took the newest field of each
        parity every frame of the patch: whenever the newest was a first field (an even camera
        field) the frame put it in the first field's rows and the field before it in the second's,
        so the TV showed the newer field first — the motion stepped back and forth — and fields
        were repeated or dropped as the patch's frames fell against the camera's. Which parity was
        newest depended on the phase between the patch's frames and the tube's fields; a skip of
        the CRT's drive (a late frame: the camera's clock skips too, 300e) moves that phase, so a
        session could start right and turn after a while. Now the source sends the camera's own
        frames — its fields 2m and 2m + 1, first field's rows then second's — each once and in
        order, one more kept in reserve against the patch's frames coming a little early or late:
        a frame again only when none waits, down to one in reserve when more wait (a frame
        synchroniser; at most a frame more of delay). `tubecam::KEPT` 5 → 8 fields. Not seen on
        the owner's machine by me: the fault is in the code (the order), the timing that turned it
        on is the RTX's. Guard `sends_the_cameras_frames_in_order`.
     o. (v0.8.114, owner: "You have reintroduced the old bug where the virtual camera flashes white
        ever second or two and freeze a frame") The fault is in m.1's normalisation: the second
        view's picture is the screen's light, which is what the frames drew (a frame that drew a
        quarter of a field holds a quarter of a field's), plus the room's own light (lamp, sun,
        sky: a power, the same whatever the frame drew); the tube divided the whole picture by
        the fields the frame drew, so a frame that drew a quarter of a field lit the room four
        times over for its quarter field: a field holding a few short frames got the room
        several times (the white flash), and the drive's shortfall that made them stalls the
        camera's fields (the frozen frame). Also, with an eye window of several frames (a
        display above the field rate: 2.4 frames at 144 Hz) the fields were the window's frame
        count × this frame's drawn time: a short frame took its neighbours' light as its own.
        Now camera.comp multiplies the room's own light by the fields (`room.x`: 1 for the main
        view; the second view's `second_light_fields`), which are the eye window's drawn time
        (each frame's, weighed as `eyeSum` weighs them) × the field rate; the tube divides by
        them as before. A frame that drew nothing gives the tube nothing (its slice is empty) and
        no blow-up. The screen's part is left as the renderer makes it: its light of a frame lags
        the drawing (the phosphor's stored light comes out in the next frame), so a quarter-field
        frame after full ones held about twice its share here (the main view as well); the tube
        integrates it over the frame's slice, where that evens out. Dividing the screen's part in
        the shader instead (tried) made the raw lens picture (pickup "Lens picture") spike on
        such frames and blew up on a frame that drew nothing. The raw lens picture holds the
        frames' light, the room's too (equal to before at a steady frame rate). Not seen on the
        RTX by me; which v0.8.113 change made short frames more frequent on the owner's machine
        is not established (Analog sync, its default since 301, costs the receiver 2.4 ms a frame
        more here). Guard `virtual_camera_room_light_is_per_field` (llvmpipe, --ignored: the
        room per field within 3 % at a field, a quarter field, 144 Hz and a frame of nothing).
     Guards: `signal_current_matches_the_datasheets`, `lag_matches_the_datasheets`,
     `setup_focuses_and_sizes`, `boris_is_exact_enough`, `coil_fields_are_right`,
     `electrostatics_solve`, `yoke_field_is_a_saddle_coils`, `gpu_target_matches_the_cpu`,
     `optics_keeps_energy_and_gives_the_flare`, `overlay_draws_the_tube_where_it_is`,
     `tube_camera_reads_fields_and_draws_itself` (the tube thread end to end: fields read, the debug
     view drawn, rays traced where the virtual camera's picture has light, a dark scene's black =
     the model's dark + bias within 30 %; llvmpipe's room stays nearly dark, so the light path end
     to end is the RTX's to show), `tube_picture_for_a_look` (writes a test scene's fields for a
     person to look at) — GPU, llvmpipe, --ignored —, `tube_fields_through_the_electronics`,
     `follows_smoothly`, `sends_the_cameras_frames_in_order`, `virtual_camera_room_light_is_per_field`.
301. Receiver: Sync defaults to Analog (CRT) (v0.8.113, owner: "In the receiver, make Analog the
     default type for Sync"): a new receiver (decoder) gets the free-running H / V oscillators and
     the flywheel AFC; saved receivers keep theirs (the patch stores the value). The tests that were
     written against the old default name Digital explicitly (`analog_h_afc_is_a_flywheel_…`,
     `fast_killer_status_…`); the regression patches change (they used the default): built with
     the old default the outputs equal v0.8.112's baselines to the byte, so the change is the
     default alone; new baselines from the Analog build.
302. RF heatmap: a vertex fan's UTD sum as a (φ, s) table (v0.8.113, owner: "heavy
     optimisations to the RF module especially the generation of wave … If it takes a lot of time
     for a render or calculation to finish then assume it is just too slow for my needs"). The
     owner's log (v0.8.112, RTX 4070): the office floor's 640-cell heatmap 1.5–2.2 s, its GPU
     raster 3.6 ms a part over ~400 parts, GPU duty 88 % against the 30 % cap (later jobs then
     waited at the gate up to 1.6 s). Measured here: the office floor's fan beams cover each cell
     363 times (the TX's 36), with 36 incident fields a fan: 98 % of the raster's work is one
     wedge coefficient per (cell, fan beam, incident field) — decision 292a's "would need
     approximations". The sum Σ_i e_i·D(φ, φ'_i; L_i) depends on the cell's departure angle φ and
     distance s alone (the beam's amplitude, lossy regions and e^{−jks}/√s stay exact per cell),
     so each fan (and TX) gets it once on a grid (`rf::fantab`): angle nodes 8 per narrowest UTD
     transition √(2/kL_max), every incident field's shadow / reflection boundary a node holding
     both sides (D jumps there by the GO field it smooths; interpolated across, the jump would
     smear into a streak of wrong cells along each boundary), a grazing slope term's band edges
     too; distance levels 0.3 apart in ln L_ref (L_ref = s·s_ref/(s + s_ref), s_ref the farthest
     incident field's s'); linear in both. CPU: a fan takes a table where it is cheaper than its
     cells' sums (its quads' areas), built in parallel; GPU: always, a compute pass
     (`fantab.wgsl`) on the same layout before the draws. Accuracy against the per-cell sum
     (`rf_fan_tables_match_the_exact_sum`): ghost scene 99 % of lit cells within 0.03 dB (most
     0.18 dB: a cell 0.4 m from a vertex, nearer than the first level); office floor at 128
     cells 99 % within 0.12 dB, the most 1.2 dB in interference minima ~45 dB under the
     brightest cell (330 beams cancelling magnify the ~0.3 % per-value error); GPU against CPU
     (both tables) as before (`rf_gpu_heatmap_matches_cpu`, office 99 % within 0.02 dB). Time
     (this 2-core VM, one tracer thread, CPU raster): office floor 128 cells 70.7 → 5.1 s, 512
     cells 17 s (the per-cell sum: ~18 min by its cell count); lavapipe: the GPU-against-CPU test
     of all seven examples 12 s. The RTX's time is not measured here: its fragments now do a
     lookup instead of ~36 wedge coefficients. Not bit-exact (decision 287's rule was P9's: this
     change was asked for as heavy optimisation).
303. RF trace: a fan's pruning levels on its table's angle nodes (v0.8.113): each fan's launch
     rays (2^11) took Σ_i |e_i·D_i| exactly — 1.8 M wedge coefficients a trace on the office floor
     (the CPU part of the GPU trace that grew with the scene, decision 291) —; now the sum at the
     ~400 nodes of the fan's `fantab::Layout` (both sides at boundaries), linear between: ~5×
     fewer. The levels differ by the interpolation (~0.3 %) from the exact ones: a ray at the
     −140 dB pruning floor may go the other way; paths are still cut exactly at −120 dB.
304. RF heatmap: the straight lines (v0.8.113, owner's picture of the office floor: "fix these weird
     straigh lines in the wave solving. that looks like artifacting but if this is true to science
     then leave it"). Not science: along x = 70 m right of the building at 5 cm (`rf_office_line_jumps`)
     the field stepped by up to 8 dB from one cell to the next along straight lines; a real field
     is continuous there (a geometric-optics step is smoothed over a Fresnel zone by diffraction).
     The steps are GO beam edges (a beam on one side passes other walls than its neighbour) whose
     diffraction the model lacks. Found and fixed:
     a. Junctions of two penetrable walls lit from between them — a room's corner from inside, the
        building's corners from a TX whose field crosses the building: the field passing the corner
        goes on through one wall on one side of its shadow boundary and through the other wall on
        the other side (the TX's field through the top-right corner: 5.5 dB, the top wall at a
        grazing angle against the right wall). UTD's wedge takes only sources in its exterior
        (`in_sector`): no diffracted field, the step stayed — the long lines from the building's
        corners. Now such a field is the junction's incident field of a kind of its own
        (`Incident::tb`): the half-plane's incident-shadow-boundary terms (n = 2, the form the
        wall ends use, Burnside–Burgener) × (T0 − Tn) at the boundary's angles, no reflection-
        boundary terms (`Wedge::d_tb`); a fan also where only such fields light the vertex. At
        x = 70: 48.6 m 3.4 dB step → 0.08 dB, 15.4 m 3.3 → 0.02 dB. Heatmap only: the channel's
        paths do not include them (a probe moved across such a line still steps; TODO 18).
     b. A fan's rays started half a ray step from its faces: a sliver along each face's line had
        none of its field. Now a ray along each face (1e-6 rad off it).
     Left (TODO 18): a field from outside a room passing its corner into the room (its shadow
     boundary in the junction's interior: the fan covers only the exterior); a fan's own beam edges
     at other vertices (second-order diffraction; order 2 is the module's own setting, not timed
     here); thin lines along the office's collinear wall lines (y = 28 m, 36 m: vertices in a row,
     each fan grazing past the next; the steps come from the fans' grazing slope terms, the same
     in the per-cell sum); `slope_phi`'s bands use 2π periodicity also for n ≠ 2 (a band at a
     270° wedge's faces that is no boundary). At x = 70 m, 22 cell-to-cell steps of over 1.5 dB
     remain between 22 and 42 m (23 before; the corners' lines, the longest, are gone): most of
     the fan of lines right of the building is of these kinds.
305. Cable TV plant: accuracy (v0.8.114, owner: "check its accuracy, fix issues with it, things that
     don't make sense, bugs or things that are accurate but not working as intended"). Checked on
     the stage's composite (`simtest DUMP`, against the same plant without the impairment): CTB
     −40 dBc → 1.17 IRE rms, mostly line to line (horizontal streaks); CSO −40 dBc → 2.7 IRE
     (the +1.25 MHz cluster passes the IF at twice the carrier's gain, as VSB does); XMOD −40 dB
     → 1.2 IRE dips in the interferer's sync; hum 3 % p-p → 3.6 IRE p-p at blanking with the AGC
     off (the keyed AGC, ~1 ms, follows most of it, as keyed AGC does); C/N 47 dB → 0.96 IRE rms
     (the circular IF noise's in-phase half through the Nyquist response: video S/N about C/N
     − 7 dB unweighted). The figures follow 47 CFR 76.605 (C/N ≥ 43 dB; coherent disturbances
     ≥ 51 dB under the carrier, 47 dB on coherent systems; hum ≤ 3 % p-p). Fixed:
     a. The synchronous detector lost the carrier past about ±120 kHz of fine tuning (the knob
        goes to ±500 kHz): the picture beat (PSNR 4–10 dB from 150 kHz). The type-2 loop's
        pull-in force falls as 1/Δf and its block delay; real PLL demodulators catch about
        ±1 MHz with a frequency detector. Now while unlocked (a lock indicator, the smoothed
        i/(|i| + |q|), under 0.35 until it passes 0.7) the de-rotated carrier's phase step a
        block, smoothed, steers the NCO. ±500 kHz: PSNR 20–22 dB (the IF slope's own effect, as
        the envelope detector's). Guards `sync_detector_catches_the_tuning_range` (fails without
        the aid: 1.08 V against 0.012), `sync_detector_locks`.
     b. The CSO clusters ±0.75 MHz (STD plan) were 3 dB under the ±1.25 MHz ones and grew with
        the lineup: only channels 5 and 6 (2 MHz off the comb) make them, about two beats
        against 15–35 at +1.25 MHz: now 12 dB under, not scaled with the channel count.
     c. CSO sat ±1.25 MHz from the carrier for every standard (a 6 MHz plan's): now from the
        standard's raster: 6 MHz ±1.25, 7 MHz (CCIR band III, S channels: 0.25 MHz carrier
        offset) ±0.25, 8 MHz (UHF, hyperband: 7.25 MHz offset) ±0.75; HRC zero-beats on any.
        Guard `cso_follows_the_channel_raster`.
     d. XMOD took the interferer's sync tips as its carrier peaks also in positive modulation
        (SECAM-L), where they are its lowest: there the peaks are white.
     e. XMOD's drift default 3.7 → 0.3 lines/s: two independent sources differ in line rate by a
        fraction of a hertz (studio ±3 ppm); 3.7 lines/s swept the windshield-wiper bar across
        the picture almost four times a second (the default plant synthesises no XMOD: the
        default picture is unchanged by it).
     Not changed: the hum the keyed AGC follows; CTB's visibility (the level is the definition's,
     the cluster's power in dBc); the scramblers for SECAM-L (Discret) still not modelled. The
     regression's CATV patches change (all six; the other patches and the SDR set unchanged).
306. Cable TV plant: the panel (v0.8.114, owner: "redo the UI of the module to include, in a layout
     that makes sense, its many settings in the module's panel ... If the CATV has a signal chain
     you can reflect that in its UI with knobs placement that are grouped together, linked by lines
     or icons, graphs etc.. be creative"). The module's face (`catv_face`, 768 × 663 patch units)
     holds every setting, along the chain: HEADEND (scrambling, inversion, depth, sound / tag
     level, modulator C/N; the RF envelope round H blanking as sent, the clear one behind) →
     TRUNK & FEEDER AMPLIFIERS (the cascade drawn, count, output level, span loss, NF, hum; each
     amplifier's input) → CABLE (tilt, channel RF, ingress, two echoes; their impulse response)
     → SET-TOP CONVERTER (detector, AGC, descrambler, fine tune, LO phase noise, descrambler
     skew, AGC times; the AGC's working time constant, the tag's C/N) → out, the flow drawn from
     the Video in jack to the Video out jack; DISTORTION (plan, lineup, CTB / CSO / XMOD
     references, drifts) summed into the cascade (⊕). AT THE TAP: C/N, C/CTB, C/CSO (and the
     ±0.75 MHz pair), C/XMOD, hum, C/ingress against the FCC limits (green with 3 dB to spare,
     amber met, red not; ratios as the trade quotes them). OPERATING WINDOW: C/N and the beats
     over the output level, the window where all meet the limits shaded; click or drag sets
     the output level. CHANNEL AT THE TAP: a spectrum analyser's view (30 kHz RBW): carrier,
     sound, the beats where the raster puts them, ingress band, noise floor, a typical picture's
     sidebands through the plant's response (VSB, tilt, echo ripple), the set-top's IF curve at
     its fine tuning; drag sideways to fine-tune. Everything drawn comes from the same functions
     the stage uses (`catv::figures`, `response`, `envelope`, `cso_offset`). The knobs and lines
     are the editor's own (glide, modulation jacks, double-click default); the face gives them
     short captions and words for some values ("off", "none", whole numbers). Scrambler choices
     renamed short ("Gated sync 6/10 dB", "SSAVI"; presets keep the index). Checked in the app on
     Xvfb (screenshots); guard `places_cover_every_setting` (every setting placed, none
     overlapping).
307. Cable TV plant: speed (v0.8.114, owner: "optimize the CATV module so it runs better"). This
     machine (2 cores, SSE2 build; the owner's is AVX-512 with 16 threads), simtest's stage time:
     the default plant 6.6 → 4.9 ms a frame, a busy one (32 amplifiers at 44 dBmV, scrambled, hum,
     ingress) 10.6 → 9.1; the stage alone (`bench_catv`) while the fine tuning turns: 28.9 → 7.8
     ms a frame. Done:
     a. The noise table (a 2^18-point FFT pair, 24 ms) was built anew at every change of the
        fine tuning: now built once (for the salt) and turned by −2π·tune·t/fs (the same
        spectrum moved; `noise_follows_the_fine_tuning`).
     b. The locked carrier loop updates once every 4 blocks (2.2 µs; ωn 10 kHz) with each block
        de-rotated by its own phase; hunting, every block (the frequency aid): the sequential
        loop 1.4 → 1.0 ms. Its references' phasors are worked out in the parallel pass (as
        rf.rs).
     c. Beats under −70 dBc after the IF are not synthesised (was −80; visible from about −57):
        the default plant's CSO (−78) no longer costs 0.5 ms.
     d. The noise is added in the filter's hops (the hop still in cache).
     Tried, not kept: two real hops in one forward FFT (three FFTs for two hops: no faster, the
     FFTs are rustfft's AVX ones); each sample's reference phasor computed on its own instead of a
     carried rotator (no faster with SSE2 or AVX-512). Section profile: simtest PROF=1, sections
     72–83.
308. Cable TV plant: the sound (v0.8.115, owner: "We need audio L/R/MONO input and output").
     The programme audio goes over the channel's aural carrier through the plant instead of
     passing by it (`catv_sound.rs`). Headend: "Sound (modulator)": Auto = BTSC stereo where the
     standard has it (NTSC-M, PAL-M: (L+R)/2 at 25 kHz, the pilot 5 kHz at fH, dbx (L−R)/2 on
     2fH at 50 kHz, line-locked, as the RF link builds it), mono FM on the others (A2 / NICAM
     stay the RF link's), SECAM-L AM 80 %; or Mono (a modulator without a BTSC encoder: (L+R)/2
     on both sides). The aural carrier at `snd_db` (now "Aural carrier level (carries the
     tag)"), the in-channel tilt at its offset (the amplifiers' noise is flat: the tilt moves the
     sound's C/N), the two micro-reflections (FM multipath: inaudible at cable's few µs,
     −115 dB of 3rd harmonic at −10 dBc / 1 µs), hum (heard on AM sound, about hum/2/depth;
     the FM limiter drops it), noise at the plant's C/N (the vision carrier's density). Set-top:
     "Sound IF": intercarrier (the beat against the vision carrier as the IF passes it: for a
     weak aural carrier the envelope detector's 4.5 MHz term is Re(S·V*/|V|), so the vision
     carrier's own phase, sample by sample: the quadrature the vestigial sideband and the
     Nyquist slope give the picture, more of it tuned down the slope; with the synchronous
     detector the beat forms against its loop's carrier, which follows that phase within the
     loop's band, 311) or quasi-split (that
     reference through a 2 kHz loop: a real QSS takes it from a flat SAW without the slope;
     here the narrow loop keeps the line rate out instead, −18 dB at fH); the tuner's LO (fine
     tuning, phase noise) cancels either way; a phase discriminator; the RF link's BTSC decoder
     (pilot PLL, dbx expander, its noise detector's blend to mono) or the mono path;
     de-emphasis (the exact inverse of the 48 kHz pre-emphasis); out ≈ 2.6 ms later (the picture:
     one line). Measured (tests `sound_through_the_plant`, `sound_whine_from_the_picture`): a
     200 Hz tone within 0.1 dB; BTSC separation 42.7 dB; at C/N 26.9 dB the decoder is mono;
     PAL-B/G FM and SECAM-L AM within 0.01 dB; intercarrier mono's line-rate whine (the sync's
     quadrature at fH under the de-emphasis) −64 dB re full deviation, −58 tuned 400 kHz down,
     quasi-split −76, BTSC's pilot filter takes it out of the sum (−129). The field-rate buzz real
     intercarrier sets add (the detector's and IF's AM-to-PM conversion) is not modelled. Not on
     the sound: XMOD and the beats (they fall on the vision carriers and ±0.75 / ±1.25 MHz from
     them), the scrambler's tag (AM under the limiter), the IF's sound shelf (it takes the
     carrier and its noise alike). Cost: ≈ 3 ms a frame here when it is made (BTSC decoder 1.0,
     the reference's per-sample phasors 0.6; the rest in vectorisable passes, noise from a
     table); profile section 84; made only when something takes it (311). The picture is
     bit-identical to v0.8.114.
309. Cable TV plant: the audio jacks (v0.8.115, same request). Audio L / R / mono in and out
     (`wrap.rs`: AUDIO_JACKS now has catv; MONO_JACKS = catv: a third jack each way). In: L and R
     when patched replace the programme audio riding with the video (one alone: both sides, as
     the RF link's); mono feeds the sides L / R leave unpatched. Out: L, R and (L + R) / 2, at the
     video rate. On the module the video jacks sit on the last port row, just over the face's
     flow lines into the headend and out of the set-top; the sound's above them (port indices
     unchanged: video 0, L 1, R 2, mono 3).
310. Cable TV plant: the panel, revised (v0.8.115, owner: "This empty space between the
     sections can be slightly narrower to allow for better readablility of the input and output
     path ... Drop down menu stick out of the sections"). Gaps between the blocks 30 → 24, side
     margins 8 → 14 (face width unchanged, 760): the in and out flow lines run down the middle
     of the margins (they had 3 px). Choice / toggle lines inset 4 px from their block's sides
     (they ran to the borders); guard: `places_cover_every_setting` now also checks every
     setting lies inside a block, a line's field 3 px clear of its sides. New: "Sound" in the
     headend (its envelope glyph and knobs one line lower: headend row 178 → 200), "Sound IF" in
     the set-top (row 218 → 240), "V/A" (visual-to-aural ratio at the tap, headend level and
     tilt) against 76.605(a)(5)'s 10 to 17 dB, the set-top's "aural C/N" (the tag rides on it),
     the spectrum's sound carrier with the tilt. Module 768 × 764.
311. Cable TV plant: the critic's review (v0.8.115, owner: "send it to a criticism agent that
     will verify your work in depth ... Once that is done you will verify and ensure that the
     critic agent's recommendations are true"). An Opus agent reviewed the stage, the sound, the
     panel and the jacks (read-only; it ran the built binaries); each finding checked here.
     True and fixed:
     a. The panel drew the standard the app started in after a change of standard (a preset's,
        the Start choice): `PatchUi::std` was set once. Now the app keeps it at the patch's
        standard (the one it runs in; the main one when it runs in several, as the per-node
        badges then take over).
     b. 47 dB was applied to every beat and the ingress on IRC / HRC: 76.605(b)(8)(ii) gives 47
        only to the disturbances "frequency-coincident with the visual carrier" on coherent
        systems. Now CTB 47 on IRC / HRC, CSO 47 on HRC only (on IRC it sits ±1.25 MHz off the
        carriers: 51), ingress 51; the operating window shades and draws each beat's own limit.
     c. The sound path ran with nothing taking it (≈ 3 ms a frame): by default the speakers play
        the programme audio. The engine now tells the cable plant whether its sound is taken —
        the TV's sound as received (Audio / record), any module downstream but a TV or a
        visualiser (a device carrying it on, a listener) — and the device checks its own audio
        jacks; otherwise the stage gets no audio and the programme audio passes (as v0.8.114);
        the path starts afresh (muted, faded in) when wanted. simtest's `--audio-out` takes the
        TV's sound. The default stage no longer pays for it (section 84 at 0; the stage 5.4 ms a
        frame here under load, v0.8.114 4.9); the regression identical to v0.8.114 (pictures and
        audio).
     d. Intercarrier ignored the vision detector: with the synchronous detector the beat forms
        against the loop's regenerated carrier (ωn 2π·10 kHz, ζ 0.707: −3 dB at 20.6 kHz; one
        pole on the IF's amplitude-weighted average, as a PLL's phase detector weighs it). The
        line-rate whine (mono, tuned right): envelope detector −64.0 dB, PLL −66.1; guarded in
        `sound_whine_from_the_picture`.
     e. A click at the start (−9 dB re full deviation at 1 ms): the discriminator started from
        an arbitrary phase and the vision filter from zero. Now the first step starts from the
        first sample, the output is silent 2 ms and fades in over 5 (peak −65 dB).
     f. A carrier could go negative (64 amplifiers × 5 % hum; XMOD over 0 dB): it now cuts off
        at 0 (the hum's dip, the XMOD factor, the AM sound's hum).
     g. The operating window's "50 dBmV out" ended at 54: now "50 dBmV" from its own place.
     h. The meters' legend said "3 dB to spare" where V/A and hum turn green at 1 dB / 1 %: now
        "room to spare · at the limit · not met".
     i. The spectrum's picture sidebands are a typical still picture's through the plant's
        response, not the signal's: labelled "typical picture" (and in the hover text).
     j. The set-top block holds the TV's functions too (detector, sound IF, AGC): titled "SET-TOP
        & TV RECEIVER"; its notes now give the sound in use (BTSC / FM mono / AM; intercarrier,
        with the PLL, or quasi-split) and the aural C/N with its bandwidth (it read like the
        visual's 43 dB limit).
     k. Busy plant: the descrambler's IF gain evaluates its raised-cosine edges only (the flat
        middle at the full gain: the same values; 0.52 → 0.40 ms here, the tag detector's noise
        draws remain), the XMOD interferer runs in two plain loops (0.78 → 0.45 ms with the
        headend envelope). Both bit-identical.
     l. Docs: README's device row (CATV's jacks, the sound on demand).
     True, not changed (the owner's call):
     m. The distortion references' defaults are better than a 1990s power-doubler hybrid's
        datasheet (Philips BGD502: CTB −65, CSO −62, XMOD −68 dB max, 77 channels flat at
        44 dBmV; here −72, −74, −70), and datasheets measure CW carriers while 76.605 and the
        drawn beats are time-averaged with modulated carriers (lower; by how much depends on
        the programme — the critic's estimate, CTB −12 / CSO −8 dB, is its own, unsourced). The
        references are now documented as modulated, time-averaged levels; the defaults stay.
     n. XMOD takes one interferer's sync as 100 % AM; by the NCTA definition (interferers 100 %
        square-wave modulated, in step) a sync swings a carrier's power 0.56 → 1, about 7 dB
        less, and unsynchronised channels each carry a share. The critic's fix (each
        interferer's whole envelope, several of them) would also put a faint drifting copy of
        this channel's own picture in it (the interferer is this signal delayed). Not changed.
     o. The sound runs at fs/32 (447 / 554 kHz) where BTSC without SAP needs under 47 kHz:
        decimating by 4 before the decoder would save about 1 ms when the sound is made. Not
        done (the decoder is the RF link's, calibrated at fs/32).
     p. Decimal points vanish in the editor's small text at some zooms ("87 5 %"): seen on
        Xvfb in these screenshots, editor-wide (every module's knobs); not checked on Windows.
     q. Nothing on the panel shows the BTSC decoder's stereo / mono state (the face is drawn
        from the settings, not the running stage).
312. Device faces: the video jacks on top (v0.8.116, owner: "Video input and output should on top
     of audio input to keep consistency with every single other modules"). The cable plant's
     video in / out moved from the last port row (309) to the first, the sound's under them, as
     on every other module (port indices unchanged). The faces with a panel (`face_layout` in
     `patch_ui.rs`, the cable plant's and the VCR's) place their ports in index order from the
     top.
313. The old Camera (tube / CCD) archived (v0.8.116, owner: "Archive (won't show up in menu) the
     old "Camera (Tube/CCD)" module, deprecated and useless now"). `modules::ARCHIVED` lists it;
     the browser and the add menu use `modules::menu_list()` (every module but those). It is
     still built when a patch names it: old patches load and run unchanged.
314. CRTX camera: Video in (v0.8.116, owner: "Add a video input to the CRTX virtual tube camera
     module that when patched in uses that as input to the camera. can be a simulated image plane
     in front so the RTX works with it"). A composite on the new jack is decoded (the receiver at
     its default settings: an ideal one, one frame late, as the Decoder module) and becomes the
     picture in front of the lens (`vcam::PLANE`): linear light, the display's gamma 2.4 undone,
     white at *Video in: white* (10–1000 cd/m², default 100, a monitor's), filling the view. The
     tube thread uploads it (`tubecam::plane`: RGBA16F, half floats) and binds it where the lens
     image goes, one field of light, scaled by the exposure: the tubes' optics (the RTX rays
     through the faceplates: halation, flare), the targets (lag, dark current, gamma) and the
     beams film it as they film the room. CRTX must be open (the tubes run there); the virtual
     camera need not be on (the tube is asked for whenever a picture stands there). The lens
     picture (no tube) is that light exposed and Rec.709-encoded. Unpatched, the picture is
     taken away; one older than 0.5 s is not used. Tests: `films_its_video_input` (the lens
     picture of a grey composite within 0.03; the plane's size and level; gone when unplugged),
     `tube_camera_films_the_picture_in_front_of_the_lens` (ignored, GPU: on llvmpipe each
     tube's median current ≈ 16× its dark current, the test asks > 3×). Not run on the RTX.
315. VCR: accuracy (v0.8.116, owner: "check its accuracy, fix issues with it, things that don't
     make sense, bugs or things that are accurate but not working as intended ... I also invite
     you to consult https://blog.opengbh.net/posts/0017-vhs-playback-simulator/ and
     https://blog.opengbh.net/vhs_playback.html ... Double check it"). Fixed:
     a. The tape speed (print-through's reel turn, the audio head's azimuth loss, the panel)
        took a 5.5° track angle for every format: VHS 36.3 mm/s (real 33.35, 9 % fast),
        U-matic and Video8 10 % slow. Now each format's own angle (`FormatSpec::track_deg`),
        fitted to the speeds: VHS SP 33.35 / 23.39 mm/s (525 / 625), Betamax I 40.0 / 18.73
        (625), U-matic 95.3, Video8 SP 14.345 / 20.051.
     b. U-matic wrote at 8.54 m/s on 525 lines too: that is the 625-line figure (110 mm drum
        at 1500 rpm); at 1800 rpm 10.26 m/s.
     c. U-matic PAL low band's colour-under was 923.8 kHz, the high band's (Hi-SP 924 kHz).
        Low band PAL is quoted at 685.99 kHz (palsite's U-matic page): now 43.875 fH = 685.5
        kHz, the nearest ×8 fH (the format has guard bands: no comb, nothing to cancel).
     d. Betamax II / III (525) kept Beta I's 3.5 MHz sync tip: 3.6 MHz (Beta I 3.5, 1.3 MHz
        deviation; II / III 3.6, 1.2: Sencore TT189).
     Checked and right: the blog's VHS figures — writing speed 5.80 m/s, heads at ±6°, EP a
     third of SP, FM 3.4–4.4 MHz, colour-under 629 kHz, the recorded wavelengths (9.2 µm at
     629 kHz, ~1.5 µm on the FM), the azimuth loss as a sinc — are the stage's. Not taken: the
     blog's exp(−0.75·deg) azimuth fit (the author calls it unverified; at 0.1° it gives
     −0.65 dB where the sinc gives −0.07). Its simulator page's script could not be read here
     (the fetch tool drops scripts; the proxy refuses the site to the shell). Its front view of
     the tape path is the panel's picture (316). A robustness sweep (135 runs across the
     settings) ran without a failure. The regression's
     pictures are unchanged (the VHS default and the six VCR patches do not touch a–d).
316. VCR: the panel (v0.8.116, owner: "redo the UI of the module to include, in a layout that
     makes sense, its many settings in the module's panel instead of having the user dig into the
     settings menu ... If the module has a signal chain you can reflect that in its UI ... be
     creative"; and of the blog's tape-path figure: "would be good for a visualisation in the
     module UI"). The face (`vcr_face`, 1012 × 922 patch units) holds all 66 settings. Top: TAPE
     PATH — the tape threading the deck (full erase head, supply guide, upper video drum with
     heads A and B, take-up guide, audio / control head, pinch roller, capstan) with what the
     settings do to them (erase head worn, heads worn or clogged, audio azimuth, tape creased /
     shedding / mouldy / crinkled), the tape speed in the transport mode; TRACKS ON THE TAPE —
     front view (the slanted tracks of the two azimuths, the audio and control tracks, the head's
     path at its tracking error), side view (the head stack). Then the chain, left to right:
     RECORD (format, speeds, decks, AGC, tape colour, generations; the format's figures) → TAPE
     → HEADS & TRACKING → PLAYBACK; under them TAPE HISTORY, SERVOS & TIME BASE, RF ENVELOPE (the
     FM level off heads A and B down the field, as `deck::geom_tape` places the heads with the
     servo settled: tracking, linearity, interchange curve and bow, azimuth error, head / track
     widths, worn heads and aged tape, clogs; `vcr::rf_envelope`; a tracking level in dB; drag
     sideways: the tracking control) and TRANSPORT; at the bottom SOUND and the RECORDED
     SPECTRUM (the colour-under and the FM band from sync tip to peak white against the
     playback RF channel, `vcr::figures`). The knobs and lines are the editor's own, with short
     captions and words for some values. Checked on Xvfb (screenshots of the whole face); guard
     `places_cover_every_setting` (every setting placed once, inside its block, none
     overlapping). The panel follows the patch's standard (311a).
317. VCR: speed (v0.8.116, owner: "once that is done, you will optimize the module so it runs
     better"). Measured with the stage alone (`vcr::tests::bench_vcr`, Zen 4 code generation as
     the owner's build, 2 threads here; its output hash unchanged by each change, and the
     regression identical): a picture without burst, VHS SP 10.8 → 10.0 ms a frame; with an old
     recording under it, dropouts, edits, sharpness and noise reduction 20.5 → 16.5. Done (all
     bit-identical in the bench):
     a. The colour killer's gain decayed into subnormal floats after ~800 lines without burst
        (black and white, a tape of another colour system) and the final sum's gain × chroma
        cost ~100 cycles a sample: snapped to 0 below 1e-12 (far under the luma's last bit).
        burst/ACC/sum 1.5 → 0.4 ms.
     b. Sharpness (the peaking biquad) ran as one sequential recurrence: now in parallel
        chunks, each pre-rolled 256 samples from rest (its poles decay > 1e-40 in that), the
        first continuing the carried state. 3.2 → 1.6 ms on 2 threads, less with more.
     c. The burst gate's sync search starts at the expected edge and goes outward (the nearest
        edge first, the earlier on a tie, as before): a few samples a line instead of a line.
     Tried, not kept: the record FM phase as four interleaved add chains (no faster: the loop
     waits on the tape ring's cache misses). The rest is FIR filtering already vectorised
     (v0.6.2–v0.6.3 notes in ARCHITECTURE).
318. VCR panel: the tape path and track drawings removed (v0.8.117, owner: "Actually remove these
     visuals, they are useless and take up too much space"). The face starts with the chain
     (RECORD → TAPE → HEADS & TRACKING → PLAYBACK); 172 patch units shorter. Reverses the top
     row of 316 (the blog's tape-path figure is no longer drawn).
319. Mastered modules (v0.8.117, owner: "To the left of the CATV module name in the module
     selector list put a green dot. this green dot signifies the module has been mastered and I
     won't have to do more work on it for now. I need to keep track of which modules are done for
     release"). `modules::MASTERED` lists them (the Cable TV plant); the browser and the add menu
     paint a green dot before their names (every name keeps the dot's room, so names stay
     aligned; a painted circle: the UI font has no "●" glyph). A module joins the list when the
     owner signs it off.
320. VCR realism after a critic's review (v0.8.117, owner: "go over the VCR module with a critic
     agent and fix issues that it finds. it needs to find massive issues with realism first ...
     he needs to be a good critic of the visuals of the VHS and what is lacking"). An Opus agent
     rendered ~47 pictures (photos, test cards, multiburst, sweep; NTSC and PAL) through
     v0.8.116 and ranked 7 problems; each was reproduced here before fixing (renders old / new).
     1. Every failure (tracking band, pause / search bars, worn tape) became a mosaic of picture
        columns copied downwards: the dropout compensator flagged every sample under −16 dB with
        no hysteresis and repeated a position up to 16 lines. Now a detector as on a deck
        (`DOC_ON` −26 dB for `DOC_DELAY` 1 µs starts a dropout, `DOC_OFF` −20 dB ends it,
        `DOC_HOLD` 1.5 µs more), at most 3 repeats (`DOC_MAX`), each pass 4 % lower
        (`DOC_LOSS`), and a line more than 40 % lost not compensated (`DOC_GIVE_UP`): bars and
        bands show noise and streaks.
     2. A tracking error was uniform grain (the heads retraced straight tracks exactly). New
        *Head path vs tracks* (`path_res`, 0.35 track, a bow down the field, also on the panel's
        RF envelope): the error forms a band that the tracking control moves.
     3. No edge signature by default (sharpness 0 = no peaking). The knob's centre is now the
        playback deck's own enhancement (`DeckType::sharp0`: 0.35, budget / rental 0.45, pro
        0.15); every dub adds it again. The peaking band is causal (ringing after edges).
     4. The time base was studio-stable (8 ns line to line). New *Time-base flutter* (40 Hz –
        1 kHz, 30 ns); jitter 10 → 15 ns, A/B skew 0.25 → 0.5 µs, flagging 0.15 → 0.5 µs. (A
        first try at 120 ns flutter / 25 ns jitter tore verticals and banded the hue: too much.)
     5. Degradation was flat (head wear 0.5: +3.9 dB noise), then a cliff (the mosaic). Wear,
        age, head wear: 12 / 8 / 5 dB of C/N per unit (were 8 / 6 / 3); default dropouts 0.3 /s;
        dropouts deeper (0.005–0.15 of the RF) so the compensator hides the deep ones and the
        rest sparkle; the RF noise rises with frequency (`noise_tilt_into`, the head amplifier
        after the RF equaliser), so dropouts demodulate white. Measured on flat grey (8-bit RMS):
        luma noise SP 2.6 → 3.5 (the default enhancer lifts it), head wear 0.5: 6.1.
     6. Dubs did not smear the colour (+19 % at three generations): the chroma band-passes are
        Gaussian now (`gauss_bp_taps`; one pass as before, the series narrows by √n), and a new
        *Chroma delay error* (`yc_delay`, 100 ns, chroma late) adds up over dubs.
     7. Colour noise was luma noise leaking into the TV's chroma: the colour-under's noise +6 dB
        (`CU_NOISE`): streaky colour noise (R − G on grey: 3.7 → 6.9 RMS).
     Not changed (TODO 26): flagging depends on the TV's fast AFC in vertical blanking (its own
     setting); EP crosstalk beat on 2-head decks; wear and age cost noise, not luma detail; the
     colour bleed is symmetric, shifted by the delay error. The critic's extreme combination
     (worn rental deck + EP + wear 0.6 + age 0.6 + head wear 0.5) is now below the FM threshold:
     snow. The six VCR regression patches change; every other patch is unchanged.
321. VCR speed (v0.8.117, owner: "Once that is done you will make an optimization pass on the
     module"). `bench_vcr`, Zen 4 code generation, 2 threads, three alternating runs: the
     realism changes cost ~+0.3 ms a frame (the enhancer on by default); the sharpness band as
     a causal FIR (the biquad's impulse response to 1e-6, summed tap by tap, vectorised)
     instead of the parallel pre-rolled recurrence: picture controls 0.85 → 0.55 ms, NTSC
     10.65 → 10.25 ms a frame, the heavy case 15.0 → 14.5 (the FIR equals the biquad to one
     8-bit level on a few pixels). Left: FIR filtering (vectorised already) and the tape ring's
     cache misses.
322. VCR defaults toned down (v0.8.118, owner, of SMPTE bars through a default VCR with a 4-head
     Hi-Fi record deck: "Output seems a little too degraded when left on the default values ...
     It shouldn't be this degraded, right?"). Right: 320 raised several defaults at once and
     together they made a first-generation SP recording look like a worn tape. Measured against
     v0.8.116 (vertical luma edge, flat 50 % grey, 8-bit RMS): line-to-line edge jitter 12 → 53
     ns, luma noise 2.9 → 3.8, colour noise (R − G) 4.0 → 7.5. Now: flutter 30 → 10 ns, jitter
     15 → 12 ns, A/B skew 0.5 → 0.35 µs, flagging 0.5 → 0.3 µs, the colour-under's noise +6 →
     +3 dB, the decks' own sharpening 0.35 / 0.45 / 0.15 → 0.2 / 0.3 / 0.1, the head-path bow
     0.35 → 0.25 track: 22 ns, 3.2, 5.5 (a consumer deck without a TBC: within the critic's
     20–40 ns; VHS SP ~40 dB unweighted). The mechanisms of 320 stay; the settings reach the
     worn looks.
323. VCR sound rebuilt as physical models (v0.8.119, owner: "do deep extensive work on the audio
     simulation of it. Then, optimize it"). `vcr/audio.rs`, one record / playback pass a
     generation; the deck records every track its format has and plays what its output select
     picks. Sources: Sencore Tech Tip 190 "How VCR Hi-Fi stereo works" (carriers VHS 1.3 / 1.7
     MHz, Beta four carriers A 1.38 / 1.68, B 1.53 / 1.83, Video8 L+R 1.5 / L−R 1.7; ±30° Hi-Fi
     azimuth; the carrier mute falls back to the linear track; Hi-Fi 20 Hz–20 kHz, 0.005 %, 80 dB;
     a VCR's linear track 50 Hz–8 kHz, 0.2 %, 45 dB); "Audio record and playback" (television-
     and-video-engineering blog: ±150 kHz deviation, the 26 µm Hi-Fi track under the video, the
     2:1 compander 80 → 40 dB with a detector weighted above 1 kHz, pre-emphasis rising 2 → 20 kHz,
     the bridging pulse at the head switch, the drop-out hold; linear 1 mm, 10 / 6 kHz, 43 dB);
     Audio magazine May 1983 (Beta Hi-Fi measured 71.2 dB A-weighted, no companding); the IASA
     replay-equalisation table. Estimates (no source found): Beta / Video8 deviation ±100 kHz, the
     compander's 4 / 60 ms, the carrier-to-noise ratio (set so the raw channel is −64 dB re 0 dB
     and the expanded floor −99), the decks' switch points and audio-head azimuths.
     1. **Record:** level, ALC (stereo-linked peak, 2 ms / 1.5 s, at most +12 dB; on).
     2. **Linear track** (VHS / Beta mono (L+R)/2, U-matic two tracks, Video8 none): record
        pre-emphasis (+9.5 dB shelf 2.5 → 7.5 kHz) into tanh tape saturation (1 % third harmonic
        at the nominal level, 4 % at full scale; treble saturates first); the transport: capstan
        eccentricity at v / π·4.5 mm (2.4 Hz at VHS SP), pinch roller (13 mm), the drum's drag at
        the field rate, random flutter (~10 Hz), tension wander (~0.3 Hz) — scaled so the
        DIN-weighted figure at SP is the setting × the decks' `wf_mul` (measured on a 3.15 kHz
        tone: 0.11–0.19 % for 0.15 %), the excursion soft-limited (the capstan servo); snags;
        wrong-speed playback (an EP tape at SP: 3× the pitch; the head loops over the last half
        second of tape, 5 ms cross-fades). The playback losses at λ = v / f — gap sinc(πg/λ)
        (1.2 µm), spacing exp(−2πd/λ) (0.5 µm with the record losses; a clog adds up to 3 µm),
        azimuth sinc(πw tanθ/λ) — made up by the deck's EQ for its speed (≤ +12 dB) and its
        low-pass at the format's bandwidth: one linear-phase FIR (63 taps + the azimuth box,
        ≤ 255). Measured: SP flat to 8 kHz, −3 dB at 10 kHz; EP −1 dB at 5 kHz, −9 dB at 8 kHz.
        Hiss through the EQ alone (bright at EP), modulation noise (−48 dB, more on old tape),
        drop-outs (debris: treble loss as the spacing; missing oxide: dips), print-through.
     3. **Hi-Fi (AFM)**, as complex baseband at 384 kHz around each carrier: 20 kHz band limit,
        pre-emphasis, the feedback 2:1 compressor (its gain from the weighted RMS of its own
        output: the expander, fed forward from the same detector on the tape signal, is its
        exact mirror while the channel is clean), the deviation limiter. The carrier follows the
        heads over their tracks down each field (`carrier_level`: tracking, linearity, bow, the
        decks' head heights, the video servo's tracking offset of the last frame (`Deck::
        trk_now`), snags; VHS: its own 26 µm heads over 26 µm tracks (EP: the 19 µm pitch);
        Beta / Video8: the video heads), tape condition and drop-outs (a third of the video's
        depth in dB), a phase jump at each head switch (the heads' timing × the carrier; Beta:
        random), no carrier where the record and playback decks switch at different points
        (`hsw_us`, *Hi-Fi head-switch point error*), the old recording's carrier (co-channel:
        capture). The discriminator is the phase step between samples, wrapped (a weak carrier
        clicks: the FM threshold); the deck holds its output through a 12 µs bridging pulse at
        each switch and while its drop-out detector sees no carrier; decimated 384 → 96 → 48
        kHz; expander; de-emphasis. Measured: ±0.2 dB 100 Hz–18 kHz, THD+N −56 dB at −12 dBFS,
        raw channel −64 dB re 0 dB, expanded silence −99 dBFS; a 40 µs switch-point error:
        silence −72 dBFS (the buzz), the tone's residual −56 → −55 dB.
     4. **Output select** (the stored "Audio track: Linear / Hi-Fi" index keeps its meaning:
        0 Normal, 1 Auto): Auto falls back to the linear track 2 ms after the carrier (1 ms
        smoothed) drops under −15 dB, returns after 300 ms over −12 dB (play start: the linear
        track until the servo locks; a worn rental deck flips between them; tracking 0.3 track
        off at SP: mono); Hi-Fi only mutes on 50 ms without carrier (30 ms smoothed), so a
        marginal carrier plays, hissing and buzzing; Mix; Video8 plays its AFM or nothing.
     5. Deck types: `hsw_us`, `wf_mul`, `ac_az_deg` (switch point, transport, linear head
        azimuth: interchange errors × the interchange scale). Format data: `lin_tracks`,
        `lin_w`, `lin_lf`, `afm`, `afm_dev`, `afm_nr`, `afm_sum_diff`, `afm_cn`, `hifi_head_um`.
     6. Panel: the sound has two columns (output, ALC, record level, W&F, hiss, switch point;
        the linear track's azimuth, clog, drop-outs, print-through); the recorded spectrum
        shows the AFM carriers ± their deviation; the RF envelope draws the Hi-Fi carrier
        (amber) and the level the deck gives up at, with a line saying what plays.
     Tests (15): flat and clean, noise and compander, the compander's tracking (−40 dB in,
     −40 out), EP treble, azimuth, W&F, print-through, old sound, snags, Auto fallback and the
     Hi-Fi mute, the switch-point buzz, wrong-speed pitch, ALC, Video8, mute in still.
324. VCR audio jacks (v0.8.119, owner: "VHS has sound settings but no sound in and out
     outputs"). The VCR has Audio L / R / mono in (the sound it records instead of the
     programme audio riding with the video; mono: the sides L / R leave unpatched) and out (what
     it plays, at the video rate; mono (L + R) / 2), as CATV (`wrap::AUDIO_JACKS`,
     `MONO_JACKS`). Like CATV it makes its sound only when something takes it
     (`SOUND_ON_DEMAND`, the engine's downstream walk): the Hi-Fi channel costs real time.
325. CRTX: the screen and the virtual camera flashed with uneven frames (v0.8.119, owner: "CRTX
     Virtual camera still has the flashing issue I think it may stem from the tv screen flashing
     when there is lag/stutter somewhere. the same flashing happen if you zoom in on the
     screen"). The owner is right, and it is the screen. Three faults in the arithmetic of a
     frame's light, all invisible at a steady frame rate:
     1. A frame's light was the energy its phosphors emitted ÷ the display period
        (`exposure_time` at speed 1), whatever tube time it drew: a frame the drive left short
        (the patch late) held a fraction of a frame's light, one catching up 1.75–2: a flash
        each time, in the view and (less after 300m / 300o's normalisation) in the camera.
     2. The eye window was the plain average of the last frames: a short frame weighed as much
        as a long one.
     3. Slow motion was read per frame (tube time ÷ real time): a frame the drive left short was
        "slowed down" for itself — the eye's window shrank to that one frame (its band of fresh
        light and little else).
     Now: `exposure_time` = the drawn tube time × speed^−0.45 (light per second of what the frame
     drew; slowed down as before at a steady rate); the window weighs each frame by the tube time
     it drew within the eye's fields (`eye_weights` → `Globals::eye_w`: camera.comp `eyeSum`,
     resolve.comp's held light, the close-up slots); the slowing is the ratio over the last third
     of a second. The second view's picture is light per second too: `second_light_fields` is 1
     (the room's level in `virtual_camera_room_light_is_per_field` is now steady by itself:
     0.0506–0.0521 through quarter-field, 144 Hz and empty frames). Zoomed in the frames come late
     more often: the same flash. Evidence: llvmpipe leaves the screen dark, so the arithmetic is
     mirrored on the CPU (`uneven_frames_do_not_flash`: P22 dots lit once a field, frames of 1,
     0.25, 1.75, 0.5, 2 fields): before up to 62.5 % off a steady frame's level, now 0.00 %;
     `screen_holds_steady_through_uneven_frames` (ignored) checks the real renderer on a GPU that
     lights the screen. At a steady frame rate every quantity equals the old one. Not run on the
     RTX.
326. VCR sound speed (v0.8.119). `bench_audio`, Zen 4 code generation: the Hi-Fi FM channel
     first cost 25 ms per second of sound (Auto, both paths); the decimators' dot products in
     eight lanes (they did not vectorise), the hiss / modulation-noise tables read without a
     modulo per sample, the read positions kept: 12.7 ms per second (0.42 ms a frame at 30 fps),
     Hi-Fi only 12.3, the linear track alone ~3. Sound nobody takes is not made (324).
327. VCR after the sound, five critics (v0.8.120, owner: "spawn 5 critics agents to critic the
     VHS module (after you made the audio changes) and verify their criticism and tackle ALL OF
     THOSE you accept"). Picture, transport, sound, panel and code; each finding checked by a
     render or a measurement before it was taken. Accepted and done:
     (1) the playback EQ's +12 dB limit failed past the head-gap null (`loss` < 0): hiss became a
     9 kHz whistle at EP, ~21 kHz garbage at Beta III — limited on |loss|; (2) Hi-Fi snags used
     the drop-out seed — the snag seed; (3) a change of the path delay blanked the Hi-Fi output
     (12–27 ms holes while W&F or the deck changed) — the delay glides, read from a fractional
     ring; (4) the sound lagged the picture by every generation's delay (80 ms a generation at
     high W&F) — capped at 640 samples (13 ms); (5) the linear track's history was too short at
     high W&F (stuck samples, clicks) — the long history when 2·delay + 64 exceeds it; (6) a
     negative Hi-Fi switch-point error lost every other gap (a 30 Hz buzz) — the next field's
     gap is blanked at the block end; (7) stale state played when the sound resumed — a gap in
     the stream starts both channels clean; (8) no head-switch buzz — the bridging holds after
     the first decimation (96 kHz), where they are audible; (9) a weak carrier gave DC thumps —
     the detector's "low" holds the output; (10) print-through too bright — a band-pass at the
     layer-distance wavelength (v / 2π·19 µm) and its low-pass; (11) editing decks are silent in
     shuttle — the Pro deck and U-matic play cue audio (search, slow, shuttle, at the tape's
     speed); (12) a 4-head still changed heads mid-field (a colour band) — the pair matching the
     frozen track reads it all field, the path centred on it; (13) the 2-head still bar sat at
     *Still bar* − 0.5 — at *Still bar*; (14) search was one bar short (×3 none, ×5 one, reverse
     ×3 one: the nulls fell on the field's edges) — search starts one track back on its own
     azimuth, the moving transport stays on the track grid (field s on a track of its azimuth,
     loops jump whole frames): ×3 one bar, ×5 two, reverse ×3 two, reverse 1× one; (15) play start
     was invisible — the tape starts from rest (a track a field, as in still) and comes up to
     speed in 0.3 s before the control-track lock; then the read is put back near the recording
     (whole frames: picture and sound stay together); auto tracking sweeps at least 0.7 track;
     (16) a crease hit the wrong end and stayed above the FM threshold — the lower edge
     (control track: the heads enter there) damages the start of the field and kicks the servo,
     the upper edge (sound track) the bottom of the picture and the linear track; 34–54 dB at
     full; (17) the head-switch time-base step landed in vertical blanking — keyed to the tape
     half-line, it now shows in the last lines (rejected: moving the RF collapse into the
     active line; the switch falls mid-line in one field and at the line start in the other);
     (18) S-VHS no sharper than VHS on composite — S-VHS and the Pro deck comb the input at
     record (NTSC 1 H, PAL 2 H; `DeckType::rec_comb`): 3 MHz −0.8 dB (was −11.4), 4 MHz −5.6
     (−16.7) on the critic's card; S-Video jacks rejected (a feature, not a fix); (19) every pass
     lost ~3 % of level — the record AGC's sync-tip mean divided a slice of 3w/4 − w/4 samples
     by w/2; and its per-line peak read playback noise as amplitude (−1.3 % a dub): the detector
     averages, only a pulse 15 % over the average charges the peak (copy-protection pulses
     still darken: ×0.27); a pass and three dubs now return within 1 %
     (`levels_survive_a_pass`); (21) *Y/C delay* 100 ns read +14 ns (whole samples, 70 ns steps,
     from ~50 ns early: the FM discriminator's half sample) — fractional (cubic Lagrange after
     the whole-sample delay) with that half sample: 0 / 100 / 200 ns read −17 / +77 / +187 ns on
     VHS through a comb TV (S-VHS ~−34, Video8 ~−70 at 0: under the chroma's 1 µs edges);
     (22) the pre-echo delayed the output with no echo — only when an echo or ghost is on;
     (23) the face showed no live state — `Stage::readout` → a status strip (transport, heads,
     servos, what is heard, the old-recording input, the loop); (24) the linear track's settings
     looked live while Hi-Fi played — dimmed (W&F moved there), all sound settings when none is
     made; (25) speeds worked backwards ("Speed" was the playback speed) — *Rec speed* (the
     format's names) and *Play speed* (as recorded / forced), keys `rec_spd`, `play_spd`, old
     patches converted on load (`preset::migrate_vcr`); (26) the deck overrode *Heads* and the
     caption read the list — Deck's own / 4 / 2 under PLAYBACK, captioned from the heads that
     play; (27) the transport's knobs were all live — the other modes' dimmed, the loop
     explained (transport buttons rejected: they duplicate the list); (28) "Old left" without an
     input, "Colour", "Deck", a fixed "APC-locked" caption — dimmed / "Tape colour" / "Play
     deck" / from the decks (SECAM ÷4, built-in TBC); (29) the spectrum's names collided and its
     RF edge was a copy (without the deck's head wear) — a legend, `vcr::rf_fac` shared, the
     stage's live value (plotting the recorded RF itself rejected: 318, room).
     Not resolved: (20) Beta I and Video8 softer than VHS at 3 MHz. Their luma channels are
     sharper (`format_luma_response`, a synthetic burst: VHS −13.7, Beta −10.9, Video8 −10.2 dB);
     the RF high-pass is not the cause (Video8's 1.2–1.9 MHz: no change). Through the whole chain
     on the critic's card Video8 reads −16.6, Beta −13.9, VHS −9.4: the luma the record notch
     moves into the colour channel comes back through it and adds or cancels by format; the
     playback comb should remove a line-identical leak and does for the synthetic burst, not
     for the encoder's (TODO 26 (h)).
328. CRTX: the virtual camera flashed when it was switched on with CRTX already running
     (v0.8.121, owner, the fourth report: "It only happens if I load crtx first then add the
     module and turn it on. if flashing occurs and I restart crtx it goes away until I reload
     the virtual camera or change tubes"). A different fault from 325 (the light of uneven
     frames) and the earlier attempts: the tube camera's descriptor set was rewritten only when
     the image *view handles* changed (`TubeCam::bind_images` compared the lens and output
     views). Switching the camera on while CRTX runs, reloading it or changing tubes makes the
     renderer destroy and re-make the second view's picture (`set_second_view`) or its output
     (`resize`); Vulkan drivers hand a new view the handle of one just destroyed, the
     comparison saw "no change", and the camera kept reading and writing freed images — what
     the memory held: flashes. Started with the camera already on, the views are made before the
     first bind: correct until the next re-make, which is the owner's pattern exactly. Now the
     renderer counts every re-made image (`Renderer::views_epoch`, raised in `resize` and
     `set_second_view`), CRTX counts the picture in front of the lens (`plane_gen`), and the set
     is rewritten whenever either count or a handle changes. Rejected: rewriting the set every
     frame (an update of a set a frame in flight still uses is invalid without
     update-after-bind; the re-makes all wait for the GPU first). Evidence: the code path and the
     symptom's order dependence; llvmpipe cannot show the fault (its picture stays dark). Not run
     on the RTX. (v0.8.122, the code critic: the rejection was wrong — CRTX binds after waiting
     for the last frame's fence, so nothing in flight uses the set.) Now the set is written every
     frame (two descriptor writes): no way of re-making an image can be missed; the epochs are
     gone.
329. VCR S-Video, component and RGB jacks (v0.8.121, owner: "add s-video/component/analog rgb
     support for this module (input and output)"). In: *Record input* (group "Decks"):
     Auto (S-Video when its Y and C are patched, else component, else RGB, else composite),
     Composite, S-Video, Component (Y Pb Pr), RGB (sync on G). S-Video is recorded as it comes —
     Y to the FM channel, C to the colour-under converter, no Y/C separation (no record comb, no
     notch: what the jack was for); component and RGB go through the deck's transcoder first
     (`ycconv::comp_to_yc`: Pb/Pr low-passed to 1.3 MHz, modulated on the standard's subcarrier
     with its burst — NTSC, PAL with the V switch, SECAM's FM Db/Dr with its pre-emphasis and
     anti-bell — onto the line grid found from the input's own sync): no VHS deck records
     component, so the colour goes the way the deck can carry it. A dubbing chain keeps the
     S-Video link between generations when the input is not composite. Out: S-Video Y/C from the
     playback (the luma and the colour-under converter's output before they are summed), and,
     through the deck's decoder (`ycconv::yc_to_comp`: per-line burst phase, ACC 0.25–4 with a
     killer, PAL's delay-line average, SECAM's FM discriminator, de-emphasis and 1 H store),
     component and RGB. The interface outputs are made only when something takes them
     (`Stage::outputs` / `Stage::set_outputs_used`), padded to the video's whole-line grid.
     Levels: S-Video Y as the composite's luma with sync and setup, C the burst and chroma;
     component Y 0–0.7 V with −0.3 V sync, Pb/Pr ±0.35 V (0.7·(B−Y)/1.772, 0.7·(R−Y)/1.402); RGB
     0.7 V with sync on G. Measured (Linux): component / RGB saturation 1.00–1.02, hue within
     1.3° on NTSC, PAL, SECAM (`component_round_trip`); VHS through S-Video in and out reads
     2.5 MHz −2.6 dB, 3 MHz −21.9 dB against the S-Video reference, no cross-colour (the composite
     path reads 27–45 in the critic's `vt.py` on the same pattern).
330. VCR noise reduction as analog decks did it (v0.8.121, owner: "overhaul the noise reduction
     of the vhs module and do it like how analog actually does noise reduction"). The frame
     store is gone (a field/frame memory came with digital decks in the 1990s); two circuits
     replace it. (1) The *noise canceller*, in every VHS deck's playback luma: the high band
     (a two-pole RC split at 1 MHz) through a limiter (±0.02 V, ~2.8 IRE) and subtracted —
     noise below the limiter goes, detail above it loses only the limiter's few millivolts. On
     by default (*Noise canceller*, all decks): the default VHS noise's frame-to-frame
     difference falls to ~17 % (measured; `picture_controls` requires < 50 %). (2) HQ's *line NR* (the old *NR*
     setting), the recursive line-correlation kind: luma against the NR's own output 1 H
     earlier (a 1 H delay line in the feedback), the difference limited (*NR limiter*) and
     pulled by K = 0.6 × setting — noise power to (1 − K)/(1 + K), −6 dB at full; vertical
     detail keeps all but K × the limiter, the vertical smear of real HQ decks at high settings.
     The chroma gets the same after the playback comb against its own output the comb's
     distance before (antiphase there), half the limiter. Rejected: a frame recursive filter
     (digital, and the comet trails it made belong to 1990s decks); a coring / median NR (a
     digital look).
331. VCR after its jacks and NR, five critics (v0.8.122, owner: "present the module again to 5
     critics agents"). Accepted and done (critic numbers merged):
     (1) a SECAM ÷4 deck recorded no colour from S-Video / component / RGB (its divider read the
     luma) — it reads the C input; (2) with the print-through pre-echo the interface outputs ran
     a reel turn early without the ghost — the same delay rings, the ghost on Y, its source the
     S-Video luma when the deck records Y/C; (3) the deck's decoder read the burst and placed the
     picture gate at fixed raster positions (a dub comes back ~2.5 samples late a generation:
     component saturation 102–131 % over generations) and set the colour gain per line —
     `ycconv::raster` finds each line's H edge to the sub-sample, the gates follow it; the ACC
     runs over ~20 lines, the burst phase over ~4, the killer counts with hysteresis (as the
     deck's own), PAL's V switch is a flip-flop checked against the burst's swing, SECAM colour
     comes after identification (rest carrier matching the line flip-flop, ~2 fields of credit
     to come on, quick to go off; TDA8395 identifies over frames) — noise alone decodes no colour
     (`no_colour_from_noise`); (4) sync told from picture by its sign (a 7.5 IRE jump at 0 V, RGB
     half-wave rectified below black) — by the picture gate (`sync_by_position`); (5) Auto
     ignored a lone Y — the jack carrying the sync decides (S-Video by Y, component by Y, RGB by
     G); (6) the component / RGB path cost 113–264 ms a frame on one thread — per-line phasor
     tables, gates computed only at their edges, lines in parallel: the VCR stage reads 45.8 ms
     (component in / out) and 54.4 (RGB) against 36.0 composite and 32.5 S-Video (Linux, 2
     threads); (7) the noise canceller's serial biquad (+4.5 ms a frame a generation) — two exact
     first-order sections in parallel chunks; (8) any interface output made the VCR compute its
     sound (`wrap.rs` counted every output) — the audio jacks only; (9) the lines of the frame
     before (the lag) took this frame's number — their own frame and line table; (10) no warning
     when the chosen input is not patched (it records black) — the status strip's first item, in
     red: nothing patched, C / Pb-Pr / R-B missing, no sync on Y / G; (11) the recorded input was
     not shown — "Input: auto: S-Video"; (12) RGB from a picture module tore with no word — "no
     sync on G"; the Encoder's "R (sync on G)" is "R"; (13) the jacks in two orders — the same
     order both ways, the S-Video / component / RGB jacks in a second column each side (8 rows,
     was 13); (14) composite had two names — "Video (composite) in / out" (decks say VIDEO);
     (15) the chroma NR only worked with the comb — its own 1 H / 2 H line; the comb dimmed when
     the tape's colour has none, MESECAM's caption says FM colour, no comb; (16) labels —
     "Noise canceller (luma)", *Line NR* (deck's own (HQ) / (none), off (Edit switch), manual),
     *NR amount* (dimmed unless manual), *NR limiter* in mV; (17) in search the sound captions
     disagreed — from the live state (muted: the sound settings dimmed, the Hi-Fi line unlit,
     the RF caption "muted"); (18) overlaps — Betamax's Hi-Fi line breaks at a comma, crowded
     carriers share one label, the crease choice shortened, the strip's separator only with an
     item that fits; (19) the line NR took the whole band (the first picture rows pulled toward
     the black line above: −46 codes at a 0.2 V limiter; a full-width line −8 dB with a trail) —
     only the line difference's high band (a 0.5 MHz two-pole split; JVC US4641206, AN3501's
     gains against 150 kHz); gating it off in vertical blanking rejected: with the low band out
     a blank line's difference is the picture's own detail, above the limiter; (20) HQ was off
     on every deck — `DeckType::hq` (every VHS deck: HQ, 1986, was on nearly all after), *Line
     NR* "deck's own" by default (VHS / S-VHS at full, the other formats none); HQ's higher
     white clip not linked: no figure found (Wikipedia: whites recorded higher, no amount);
     (21) the limiter went to 0.2 V — capped at 70 mV (the circuits' tens of mV); (22) one
     canceller for every format — per format: its split in proportion to the luma bandwidth
     (VHS 1 MHz, S-VHS 1.67, the others 1.07) and its limiter at the format's own high-band
     noise (Beeching: "to the same level as the noise"; measured with the NR off: VHS 20 mV,
     S-VHS 24, Betamax 14, U-matic 12, Video8 24); (23) the canceller came on top of noise
     calibrated as the finished output (DECISIONS 322) — every format's RF noise +7 dB
     (`RF_NR_DB`): VHS SP flat grey through a default TV 43.0 dB with HQ and the canceller (σ
     1.55; was 49.7 in v0.8.121), 39.4 canceller only, 31.4 with neither, EP 36.1; FM
     sparkles: 6 pixels in 221 k at SP, 48 at EP; (24) colour noise worse than the specs allow —
     the colour-under's noise −9 dB against the FM's (`CU_NOISE`): 75 % red AM 36.2 dB, PM 36.8
     (Funai WV806: 41 / 36 nominal, 35 / 33 minimum); (25) U-matic's 1.4 MHz line-alternating
     colour pattern (AM 24.9 dB) — the up-converter's other product, fsc + 2 fcu, came through
     the Gaussian chroma band-pass (uncombed formats show it): the band-pass is cut beyond ±1.6×
     its width (≥ 0.8 MHz, 6 µs taps), the ACC's burst reference run through the same filter:
     U-matic AM 35.7 dB, saturation within 0.3 % (VHS) / 0.9 % (U-matic); (26) a dub chain's
     record AGCs pumped the picture ±20 % for most of a second — each starts settled on its
     first block's median sync (a recording began long before what is seen).
     Rejected / left: the canceller after the deck's sharpening (the textbook chain puts it
     after filtering and crispening, the NR critic's source); SECAM composite noisier than
     S-Video through the ÷4 deck (the deck's carrier through the TV's trap; no reference);
     colour high for the first frames with lock-up on (the lock-up transient; the critic
     unsure); the composite recording's 2.99 MHz checkerboard from a 3.13 MHz packet: the notch
     split records luma near fsc as colour-under (as VHS does) and its leak below the playback
     high-pass beats in the FM channel — kept with TODO 26 (h).
332. Feedback loops of stateless modules on every core (v0.8.123, owner: "Plugging a cosine
     pallette module into itself for example takes 70% of our processing power. probably
     happens with a bunch of other modules too. Investigate and fix."). Cause: a 1-sample loop
     runs one sample at a time on one thread (each sample needs the one before through the
     loop), while the same module outside a loop runs its block path split across threads.
     Measured with every module patched into itself (Linux, 2 threads, ms a frame of the
     loop): Graphical EQ 817 (it had no `tick`: 1-sample `process` calls), colour bands 54,
     mirror 38, wipe 33, transform 26, cosine palettes 11.7, most others 5–20. Fixes, all
     exact (the same samples, bit for bit: the simtest chain hash over 32 loop patches —
     damped, chaotic, neutral, unstable, modulation inside the loop at every rate, sync
     protection, a bypassed member, multi-module loops — with the parallel run on and off, at
     2 and 16 rayon threads; 3 EQ and 6 spatial loop patches and the 68 self-loops against
     v0.8.122; the 212-patch regression and the SDR set unchanged): (1) a loop made only of modules whose `tick` keeps nothing from one sample to
     the next (`Kernel::pure`: the colour modules, cosine palettes, mixer, blend, VCA, keyers,
     shaper, maths, shape, the waveform and polarizer generators, sync generator, the `pxk!`
     motion-graphics kernels) runs in pieces: ~4 per thread, whole lines, each on copies of the
     modules (`Module::tick_fork`) from a guessed state (the feedback reads the frame before at
     its first sample), recording the loop's state every 64 samples; the true run then goes on
     from the previous piece's end and compares at the same points — equal bits: the rest of
     the piece is the sequential run's (the same arithmetic from the same state). A damped loop
     catches up within a few dozen samples (cosine palettes into itself: 140 of 140 pieces over
     20 frames); a chaotic or undamped one does not (0 of 35: run through, exact, then 1, 2, 4
     … 32 frames' wait before the next try). Cosine palettes into itself: 11.2 → 6.8 ms a frame
     on 2 threads (the whole patch 15 → 10.6 ms); the pieces scale with the threads, the
     catch-up does not (63 × 64 samples at 15 threads, ~1 % of a frame) — not measured beyond 2
     threads. Rejected: a fixed guess without the catch-up (inexact), per-line restarts
     (the loop carries across lines). (2) `pxk!(…, cached)`: colour bands, matte, wipe, moiré
     and tunnel kept `prep` (a palette `Vec`, sines) per sample in a loop — kept while the
     knobs' bits stay (bands into itself 51.6 → 12.5 ms in sequence, 8.1 in pieces). (3) The graphic EQ ticks (`process` on a
     1-sample block step for step; `Tick::modded` = `PV::is_const`; `TICK_P` 32 → 48 for its 42
     knobs; the knob work skipped while their bits stay): 817 → 25–39 ms (a band modulated at
     every sample 1016 → 98). Its block-path equivalence is a test (`tick_is_process_on_one_
     sample_blocks`). (4) The spatial modules' tick mapped and located the position once per
     channel — once for all (as their block path), and the rotation's sine / cosine kept while
     its angle stays: a mirror / transform / scroll / displace loop with mixers 15–35 % less.
     (5) The tick path's modulation now leaves the knob's value on a NaN modulator, as `PV::at`
     does. Modules with a memory (oscillators, filters, delays, the spatial modules…) keep a
     loop in sequence (TODO 29). The performance view names a parallel loop "1-sample, in
     parallel"; simtest `SPEC=0` turns it off and prints the pieces caught up.
333. Switching the standard with a VCR in the patch crashed the app (v0.8.123, owner:
     "Switching analog standards (NTSC PAL etc..) while the VCR module is connected crashes the
     whole software (Happens when module is on default settings but if I change a lot of
     settings it doesn't happen anymore)"). Reproduced under Xvfb (the app, audio on, the Start
     standard switched in the menu): a panic at the switch to SECAM. Cause: on a new standard the
     receiver made a new decoder but kept its pacer and capture card, which repeat / blend the
     last picture while the new decoder has none yet — the VCR locking up its servos at play
     start (its default) gives no picture for a while — so a picture of the old standard's size
     reached the window, which made a texture of the new size from it: epaint's size assertion
     took the whole app down (with the lock-up off, as after "a lot of settings", the new
     receiver had pictures at once). Fix: a new standard resets the pacer, the capture card and
     the field pairing; a picture of another size goes black; the screen never uploads a
     picture whose size does not match. Checked: 7 switches through every system with audio, no
     crash (the app under Xvfb, Linux). Also: `crash_log_<seconds>.txt` next to the program on
     any panic (version, thread, message, backtrace), so a crash on the owner's machine can be
     placed.
334. The VCR's heads reach its Hi-Fi sound (v0.8.123, owner: "VCR Heads and Tracking settings
     doesn't seem to affect audio"). Measured first (the audio test clip through a default VCR,
     against the same at defaults): tracking 0.2 changed nothing, 0.3 dropped Auto to the linear
     track (the Hi-Fi heads, 26 µm on a 58 µm SP pitch, give up first — repair FAQs: Hi-Fi
     tracking "can be even more critical than video tracking"; forum: tracking makes Hi-Fi
     "crackle or dropout" and the deck "momentarily drops to linear audio"); linearity, path
     error and the rental deck's interchange did the same; head wear changed it by −42 dB (a
     little hiss) and the clog settings not at all. Kept: the Hi-Fi FM rides out small tracking
     errors and the deck gives up before its threshold clicks (DECISIONS 323). Added: (a) the
     heads' output — the carrier × `rf_fac` of head wear and the tape's age, as the picture's
     RF (worn Hi-Fi heads: "noise, lost Hi-Fi audio, or erratic switching between linear and
     Hi-Fi", repair FAQ); (b) clogs — Betamax and Video8 write the AFM with the video heads, so
     the video heads' clog takes it off their fields (Betamax Auto: the linear track; Hi-Fi
     only and Video8, which has no linear track: chopped); VHS / S-VHS have Hi-Fi heads of
     their own: a clogged video head leaves them, the random clogs strike them as they strike
     the video heads (`deck::clog_rate`: the setting, shedding, mould, worn heads), Auto playing
     the linear track while one lasts. The linear track's head is fixed: drum heads, tracking
     and clogs do not reach it (its own azimuth, clog and drop-outs stay in the Audio block).
     Defaults unchanged bit for bit (no wear, no clogs). Guard `clogged_and_worn_heads_reach_
     the_hifi`; a sweep of the three systems × five formats × four sound outputs with clogs
     and wear: no panic, no NaN.
335. CRTX virtual camera stutter, again (v0.8.123, owner: "CRTX Virtual camera lags/stutters/
     freeze every second or so"). Not found in the code: the source sends each camera frame
     once and in order with one in reserve, repeating one only when the camera is a whole
     frame behind; the camera's clock follows what the tube drew, and the tube, the receiver and
     the patch all run on the wall clock, so in steady running the camera makes a frame per
     frame of the patch — a repeat needs the tube to skip stream (more than 2 fields owed) or
     run out of drive, or the patch to come in bursts. Nothing found that does that once a
     second (the 0.5 s display-format check of CRTX's own window is a candidate only if that
     driver call is slow; not measurable here). Rather than guess a fifth time (DECISIONS 300m–o,
     325, 328): the hiccup log now records the source's every pick (`vcam`: sent, newest
     waiting, next / repeated / dropped, its age), the tube camera's frames (`tubecam`) and the
     GPU governor (`crtxgov`: its split and whether it sees another process on the GPU — a state
     that flips back and forth would cut the frame's submissions differently every few seconds),
     and the summary lists each repeat with the tube's 300 ms before it (longest frame, stream
     skipped, the drive running out, the governor). Needs a hiccup log dumped while it stutters
     (TODO 28).
336. CRTX virtual camera stutter: the cause, from the owner's hiccup logs (v0.8.124, owner:
     "Hiccup log generator. fix the issue."). Every row of the logs: the tube steady (60 frames a
     second, no stream skipped, the drive never out), each frame drawing exactly one field of the
     stream (16 683 µs), the camera at the stream's field rate — and the tube camera finishing
     1, 1, 1, 2, 1 … then 0 for up to 9 frames running (05-51-59: 503 fields read in 600 frames,
     97 never read) while its frame numbers went on at 29.97 a second: the source found frames
     with a field missing and repeated / dropped (56 / 42 in 10 s). Cause: every CRT frame ended
     on a camera field boundary, and two roundings decided which frame ended a field — the
     range of fields from ⌊t × rate⌋, the end from n × tf + tf ≤ t1: with the clock a hair under
     a boundary by one and over it by the other, the field was in no frame's range. The clock's
     error drifts slowly, so whole runs went unread (others read twice). Fix (`tubecam/gpu.rs`):
     (a) one boundary expression: field n spans [n·tf, (n + 1)·tf); a frame's fields touched,
     starting and ending all come from it (`frame_fields`), and a frame's end is the next one's
     start (the clock keeps it), so each field starts in exactly one frame and ends in exactly
     one, whatever the rounding; a frame that would touch a fourth field (two fields and a
     rounding) ends where that one starts (the slots of the target's uniforms are three);
     (b) the camera's fields begin 0.41 of a field off the CRT's frames (`CLOCK_PHASE`; the clock
     starts that far into its field 0, a part field not read; `CamClock`): with whole-field
     frames each frame now ends exactly one field, not a coin toss at the edge, and the
     camera's beam reads a line 0.59 field after the TV's drew it. Not 0 (the knife edge), not ½
     or another simple fraction (slower speeds cut the fields into halves, quarters, tenths).
     Tests: `the_camera_reads_each_field_once_one_a_frame` (100 000 frames at the drive's exact
     NTSC numbers from four stream positions: one field a frame, none lost, none twice — the
     old code on the same numbers lost 366 to 44 564 fields, in runs of up to 134 frames),
     `…_whatever_the_frames` (phases 0 / 0.41 / ½ / 0.99, NTSC and PAL, 60 and 165 frames a
     second, slow motion, late and empty frames), `frame_fields_at_the_edges`; the GPU target
     test (phase 0, as its timing assumes) and the end-to-end tube camera test pass on the
     software driver (Linux). The other two logs of that session were audio under-runs with
     the patch waiting 248–342 ms for a Source's pictures (ffmpeg's input), not the camera.
337. Crash with many modules (v0.8.124, owner: "if I spawn several of the same module, like for
     example 6+ cosine palette the software eventually crashes after a minute of clicking around
     and doing things"; crash log: engine.rs:2325 "range end index 477750 out of range for slice
     of length 0", thread sim-worker-0). Found with a fuzz test of edits while the patch runs
     (random cables — loops of every length, modulation —, modules added, duplicated, removed,
     raised (a click reorders the instances), bypass, sync protection, knobs, the modulation
     rate, converters into other standards; a frame after each) on 16 threads: seed 101 failed
     at edit 12 (a module run while taken: "called Option::unwrap() on a None value" in
     `exec`), other runs segfaulted. Cause: a frame started its dependency graph by looping over
     the groups and starting every one with 0 predecessors pending — but a group started early
     in that loop can finish (or the starting thread be preempted meanwhile) and start its
     successors itself; a successor later in the list then also read 0 pending and was started a
     second time: two threads ran the same modules at once, gave their outputs buffers twice
     (freeing the first while it was written: the segfaults) and freed their inputs twice (the
     readers' count went down twice: a buffer freed while another group still had to read it —
     the crash). More groups (6+ modules) and more threads (16) make it likelier. Fix: the ready
     groups are listed before any starts (those with no predecessors; a group with predecessors
     is started only by the last of them to finish). Guard: a group is started at most once a
     frame (`FrameRun::started`: a second start panics, naming the group, instead of undefined
     behaviour). Tests: `dependent_groups_start_once` (12 cosine palettes in chains on 16
     threads, each start held up 20 ms: the old loop starts successors twice — the guard caught
     it —, the fix passes); `edits_while_running_never_panic` (60 edits; seed 101 40 times on 16
     threads, 22 seeds × 300–400 edits). Outputs unchanged (the regression's 212 patches bit for
     bit).
338. The decks' TV systems (v0.8.124, owner: "when I used to have a capture card and a VHS when I
     would feed a pal or some other unsupported signal into my VHS it would mess with the image
     and also the sound. can we have this in a way that's realistic? just add a setting in there
     for expected standard of the recording and playing VCR."). Two settings (Decks): *Record
     deck's TV system* (Same as the signal, NTSC, PAL, SECAM, PAL-M, PAL-N) and *Playback deck's
     TV system* (Same as the record deck, …). A VCR is built for one system: its servos for that
     field rate, its chroma circuits (their crystal) for that colour system and line rate, its
     FM and Hi-Fi carriers for that line count. Research: in record the drum's phasing reference
     is the incoming field sync ÷ 2 ("so each field is recorded in one complete head sweep"),
     the capstan holds the tape speed to a crystal, the control-track marks come from the field
     sync ÷ 2; a phase loop locks only with the motor "at a speed very near correct"; in
     playback the drum runs to a crystal and the capstan's phase loop to the control track
     (Beeching, *Domestic Videocassette Recorders*, servo chapter, Table 4.1; the blog
     television-and-video-engineering, "servo systems: reference sources"); NTSC tapes on PAL
     decks play "rendered entirely in grainy black-and-white", rolling, with sound (eachmoment);
     PAL tapes on NTSC decks look "sped up" with "a lot of static" (ask.metafilter). The model:
     (a) a record deck of the other field rate (525/60 against 625/50) cannot lock its drum to
     the input's sync (17 % off) and writes tracks at its own rate, each its field's worth of
     the input (an NTSC signal on a PAL deck 629 half-lines, PAL on NTSC 521; `Deck::set_tracks`):
     the head switch and all that is keyed to it (heads A / B, skew, flagging, the switch's
     disturbance, clogs, the colour-under rotation, the Hi-Fi heads' switching) runs through the
     picture — every 314.5 lines of an NTSC signal on a PAL deck; its control-track marks follow
     the input's frames, not its tracks, so on playback the capstan's phase loop cannot lock:
     the capstan runs on its speed loop and the tracking wanders as on a tape without control
     track (`ServoCfg::ctl_lock`: the noise bars drift, auto-tracking hunts, the servo light stays
     off, the Hi-Fi crackles and drops to the linear track in the bars — the sound the owner
     remembers); its chroma circuits cannot lock: no colour on the tape. (b) A record deck of
     another colour system at the same field rate (NTSC on a PAL-M deck): no colour (its killer).
     (c) A playback deck of the other field rate turns its drum at its own rate and its capstan
     follows the control track (a mark a frame): the heads stay on the tracks and everything
     comes off r = its field rate / the record deck's as fast (1.199 / 0.834): lines at 18 731 /
     13 126 Hz, fields of 312.5 / 262.5 lines at 59.94 / 50 Hz (no TV holds that horizontally);
     its FM read r× (`format::time_scaled`: the deck model runs in the tape's time base with the
     deck's FM calibration, RF band edges, luma band and noise canceller at 1/r of its own,
     emphasis r× longer, C/N + 20 log r; the tape's own carriers for the head losses): the
     contrast × r (the deviation), the DC far off (+1.16 / −0.96 of the sync-to-white span) —
     taken off by the deck's sync-tip clamp before its 1 H delay line (assumed: the demodulator's
     range would otherwise crush the sync or clip the white) —, the de-emphasis mismatched (its
     overshoots); no colour (its colour-under processing cannot decode the tape's: its killer);
     the linear track at the tape's speed: pitch × r; the Hi-Fi read r×: each of the deck's
     channels hears the tape's carrier that comes off inside its band (±200 kHz) — a 625-line
     tape's left (1.4 MHz × 1.2 = 1.68) in a 525-line deck's right (1.7), a 525-line tape's right
     (1.7 × 0.83 = 1.42) in a 625-line deck's left (1.4), the other channel muted —, its level the
     deviation × r, squared by the 2:1 expander. Live input cannot be played faster than it is
     recorded, nor fall behind for ever: the play jumps back (r > 1) or forward (r < 1) 0.5 s of
     whole frames of the recording at the start of a field (line and field timing carry on, the
     picture jumps in time), the sound with it, cross-faded 5 ms (`speed.rs`: a cubic read per
     signal — the composite, the S-Video pair —, exact-length rings ~36–49 MB a signal; the
     wrong-speed linear track already loops the same way). (d) A playback deck of another colour
     system at the same field rate: black and white (its killer). Not modelled (TODO 30): the
     unlocked drum's phase loop sweeping at the frame-rate beat (a bounce, a Hi-Fi warble: no
     figures found), the capstan's speed under a phase loop that cannot lock, a deck's luma notch
     at its own subcarrier, the playback deck's 1 H delays timed for its own lines, a TV of the
     playback deck's system after the VCR (the patch's standards give the signal's). The face's
     status strip names the mismatch. Defaults unchanged bit for bit (both "Same as"; NTSC decks
     on an NTSC signal give the defaults' output: a test; the regression's 212 patches). Tests:
     `deck_systems_default_and_colour`, `a_tape_on_a_deck_of_the_other_field_rate` (lines 947.6 /
     1090.9 samples, 1 kHz → 1198 / 834 Hz, the Hi-Fi's channels, no colour),
     `a_signal_on_a_record_deck_of_the_other_field_rate` (the switch every 314.5 lines, the servo
     unlocked, no colour), `speed::plays_fast_and_jumps_back_whole_frames`.
339. CRTX at 22 frames a second (v0.8.125, owner: "CRTX is stuck at like 25 fps, it's supposed to
     run at 60 fps. This is the 3rd time you make that mistake, stop limiting the framerate of
     CRTX below 60 fps"). Nothing set a limit; the owner's hiccup log (2026-11-12 08:18, v0.8.124,
     PAL, the tube camera on) shows the tube's frames 45 ms apart, each drawing two fields (40 ms)
     and skipping stream: `advance` 24.8 ms (two fields), the renderer's GPU work 7.3 ms, the tube
     camera's 29.3 ms (optics at their floor, 8 rays a cell), the governor cutting the frame into
     0.5 ms submissions with 0.4 ms between them — about 45 ms of GPU a frame. v0.8.123's NTSC logs:
     60 a second, the camera 7.6 ms a field, the renderer 5.8. Cause: in PAL the camera's target
     pass costs about 1.7 × NTSC's a field (576 rows: 1.4 × the elements; 312.5 lines a field:
     1.19 × the crossings of each) — some 13 ms of the 20 ms slot; with the renderer and the
     governor's gaps the frame went past its slot; a late frame draws two slots (the clock's
     catch-up, 297a), whose camera work is twice as long, and the tube settled at two fields a
     frame. Measured here (llvmpipe, `bench_camera_cost`): a field's target work is the same
     whatever share of a field the frames draw (no v0.8.124 regression; the 0.41 phase adds
     6–13 %). Fixes:
     a. The target pass (`tube_target.comp`): one invocation an element for the three tubes —
        one scan reads the three layers, so the beam's crossings, its spot and its density there
        (the landing tables' reads, the pass's cost) are found once and used for each; per tube
        its light, surface, acceptance, charge and noise as before; the acceptance's table step
        is kept across a sub-step's four calls; e^γ found once a frame and tube; the log of the
        potential shared by the photo and dark currents. The output is bit-identical
        (`dump_camera_fields`: 36.7 MB of currents, NTSC and PAL, frames of 1, ¼, 1.75, ½ and 2
        fields, before and after); table reads a tube and crossing 524 → about 153; llvmpipe
        1.75 × faster (the RTX's speed-up is not measured here).
     b. The governor (`crt_gpu/src/governor.rs`, the CRT project's): a finer cut only while the
        frame's whole GPU work — the tube camera's too — plus the gaps the cut adds stays within
        70 % of the frame period (`FIT`); after a late frame the coarsest cut for 20 s
        (`LATE_HOLD_S`). Its "another process shares the GPU" read the gaps of its own fine cuts
        (0.4 ms each) as another process's work. It still never changes picture or sound, and
        now never the frame rate (`the_cut_never_costs_the_frame_its_slot`).
     c. Tube frames per field: Auto, the default (`frames_per_field`, `AUTO_MIN_FPS`): the fewest
        whole frames a field that make 59.94 or more a second — NTSC 1 (59.94), PAL 2 (100); the
        whole frames a field of 297a stay (they hold still against the scan); 1–4 as before
        (`auto_frames_per_field_never_fall_below_59_94`). In PAL one a field had been 50 a second.
     d. Hiccup log: a `tubegpu` row a frame (the camera's optics, target and reads, the frame's
        whole GPU work, frames per field, the governor holding its coarsest cut) and its line in
        the summary; the summary's rates over what was recorded (08:18's said 5.2 tube frames a
        second for 26 frames 45 ms apart: a 5 s window, 1.5 s of records) and the tube's frames a
        second over their own time.
     Not run on the RTX: the owner's run is the check (the CRTX tab's frames a second; a hiccup
     log with `tubegpu` rows).
340. Sound under-runs: "lag and stuttering" (v0.8.125, owner: "This configuration has audio
     lagging. and not like analog drop out actual lag and stuttering. Please fix."). The session's
     three hiccup logs (08:09, 08:13, 08:18; one is written for each under-run, at most one per
     30 s) show no under-run while running (about 9 minutes) and one at each change: (1) 08:09,
     NTSC → PAL: the patch's first PAL frame took 320 ms (3 ms on its own thread, the rest on the
     workers) and the sound ran out; (2) 08:13, CRTX opening: the main window took no fields for
     308 ms while CRTX started, and the receiver waits for a window up to `DISPLAY_STALL`,
     250 ms — longer than the 140 ms of sound buffered; (3) 08:18, CRTX stopping while the main
     window took no fields (it did not draw again: the program closing, it seems), 270 ms. Each
     under-run also deepened the sound's buffer by 60 ms for the next 10 s: the sound behind the
     picture (the "lag"). The session before (05:56, 05:59, v0.8.123): the file Source waited
     248 / 342 ms for ffmpeg's pictures, 3 decoded ahead (50 ms at the field rate). The VCR with the
     owner's settings is not the load: a setting moved costs at most the next frames' work
     (`bench_vcr_changes`; the dearest, Generations, its work a frame), its first frame after a
     reset 59 ms on the 2-core machine, the sound callback 6–240 µs every 10 ms. Fixes:
     a. The receiver stops waiting for a window (or the CRTX tube) while the speakers still hold
        60 ms of sound (`sound_deadline`, `SOUND_SPARE_MS`: the next frame and the fade): the
        window loses its oldest field, the speakers nothing (`waits_end_before_the_sound_does`).
     b. A standard switch announces its break to the speakers (`audio::expect_break`): its
        drop-out fades out and in as any, but does not deepen the buffer
        (`announced_break_does_not_deepen_the_buffer`).
     c. A streaming Source decodes half a second ahead (`source::read_ahead`: 30 pictures at the
        field rate, 2.8 MB each), absorbing ffmpeg's own pauses (its `-stream_loop` back to the
        start, a heavy stretch).
     d. Hiccup log: a patch run over 100 ms keeps its modules' times, and the dump names them
        ("Long patch run …"): the 320 ms first PAL frame was not traced to a module here (the
        bench's patch — bars, encoder, the owner's VCR — took 86 ms on 2 cores).
     The sound with the owner's settings (tracking error a whole track, linearity 1, interchange
     3 ×, tension 0.78, Hi-Fi only): the Hi-Fi carrier is lost for about half of every field and
     the deck's drop-out hold chops the sound at the field rate — the model (Hi-Fi only plays
     a marginal carrier; Auto falls back to the linear track): not changed.
341. VCR: dubs to 8, the noise reduction off (v0.8.126, owner: "VCR: Make generation knob go up
     to 8, optimize multiple generations too. All noise suppression off by default, let the user
     choose.").
     a. *Generations (dubs)* 1–8 (`MAX_GENERATIONS`; was 1–4); each copy a whole record and
        playback (`eight_generations_play`: 24 frames through 8 decks, NTSC and — 625 lines,
        head skew 0 — PAL, the sync tip and the median level within 10 % of the input's;
        deterministic).
     b. A chain of more than 4 decks runs in as many strips as decks (`strips`: lines / decks,
        at least `STRIP_MIN_LINES` 48 — NTSC 8 strips of 66 lines, PAL 79): the wavefront (deck
        k on strip t − k) then keeps every deck at work at once on a machine with the threads;
        160-line strips are 4 a frame (NTSC 160 + 160 + 160 + 45 lines), at most 4 of 8 decks
        at once. Up to 4 decks the strips stay 160 lines: their output is unchanged (the noise
        draws are per strip call: another strip size gives another, equally random, noise).
     c. Off by default: the *Noise canceller* and the *Line NR* (*Off (Edit switch)*); the
        user turns on what they want. Luma S/N of a default VHS SP picture (a flat 50 % field
        through a default TV, 8-bit codes, 219 black to white): 30.7 dB both off, 38.3 with the
        canceller, 43.5 with the canceller and the deck's own line NR — the tape's noise stays
        as 331 (23) set it (`RF_NR_DB`: a deck with both reads as the decks' specifications;
        off, the tape's own noise shows). Kept on: the *Chroma comb (crosstalk cancel)* — the
        colour-under system's crosstalk canceller (the record deck's phase rotation is made for
        it; every VHS deck has one, none a switch for it), not a noise reduction; off, the
        neighbouring track's colour shows as line stripes (75 % red, NTSC: SP 5.8 % of the
        saturation from line to line, EP 25 %; combed 2.5 / 3.7 %), and 43 (VIR) and 191 (a
        tape of the wrong colour system plays black and white) rest on it. Also kept: the
        deck's own sharpness, the dropout compensator, the TBC — not noise reduction. A
        critic's point (v0.8.126) — first the comb was off too; the owner to say whether it
        should be. (`noise_suppression_starts_off`; `picture_controls` turns the canceller on
        for its on-run.)
     d. Speed: measured on the 2-core test machine (`bench_vcr`, NTSC, 36 frames, the same
        code): 1 generation 16.0 ms a frame (19.4 with the canceller and the deck's line NR on),
        8 generations 92.9 ms (119.3). Of the 8 decks' work (CPU time a frame, summed over the
        threads, ~190 ms) the FM record and tape write take 38 ms, the tape read and its noise
        40, the RF band-pass and discriminator 20, the chroma band-pass 16, the record Y/C split
        12, the playback picture controls (each deck's own sharpness) 11; the sound (8 decks,
        Hi-Fi and linear, beside the picture on its own thread) ~4 ms. The 16-thread target's
        gain from the strips (b) is not measured here.
     e. Regression: only the six VCR patches and the SDR suite's VHS patch change; with the
        canceller and the deck's line NR set as before (where the patch did not save them)
        the six give v0.8.125's output bit for bit. Patches saved before v0.8.126 keep what
        they saved: they hold the canceller and the line NR as they were (on, the defaults
        then) — a new VCR starts with them off.
     f. The owner's last critic pass on the module (one Opus agent; the UI not reviewed, as the
        owner asked); each finding checked here before a change:
        (1) the noise floor with the NR off (above, c): measured, 30.7 dB — kept, said to the
            owner;
        (2) the comb: above (c) — on by default;
        (3) a forced playback speed played every earlier copy at that speed too (an EP chain
            played at SP read each copy with a head three tracks wide): the copies before the
            last play at the speed they were recorded at, picture (`specs`) and sound (their
            figures, tape speed and Hi-Fi head widths);
        (4) the watched tape's age and wear and the deck's head wear cost every copy its C/N
            and RF edge (8 dubs of an aged tape aged it 8 times), the sound only the last: the
            copies before the last are on tapes and heads without them (`play`'s `tape`,
            `head_wear`);
        (5) an auto-tracking deck's servo is not stepped on a copy before the last (`events`
            off), so the tracking setting and the head-height difference stayed in every copy:
            a copy's auto-tracking deck plays with its servo settled — the static error off, in
            the picture (`Mode::Play`'s track offset) and the Hi-Fi (`x0`);
        (6) the record AGC measured each line's sync in fixed line-long chunks of the buffer;
            every deck delays the picture by its latency (625 lines: 263 samples), and the fifth
            deck of a 625-line chain had every line sync across a chunk's end, in neither chunk
            (its gain 0.948 against ~1.0, head skew 0): the scan runs on past a chunk by a pulse
            and its porch, a pulse measured whole in the chunk it starts in (deck 5: 1.012);
            single-generation output bit-identical (the regression above);
        (7) every copy's Hi-Fi drop-outs had the same seed and stream time — the same instants
            in every copy: each copy its own seed (the last deck's as before);
        (8) each copy's sound runs the linear track's read delay behind its picture (256–640
            samples at 48 kHz: 5–13 ms; 43 ms over 8 copies at the defaults, up to 107 ms at the
            most wow): not changed — compensating it means holding the picture as long; in the
            README and TODO 33;
        (9) `eight_generations_play` ran NTSC only without the strip count: PAL with skew 0 and
            the strips (`strips`) added;
        (10) `picture_controls`' doc said "off, nothing" (sharpness 0 is the deck's own): the
            doc corrected.
        Checked by the critic and found right: the format figures (FM carriers, colour-under,
        writing speeds, pitches, azimuths, Hi-Fi carriers: Sencore TT189), the colour rotation
        patterns, per-generation video seeds, the state carried between strips of any size,
        the TV-system logic, no panics or divisions by zero, determinism.
342. Frame-perfect output (v0.8.126, owner: "I noticed dropped video frames or skipped frames
     somtimes on the output while testing with a 60fps clock hand. I want a debug value that shows
     the number of such skipped frames and I want it recorded to a log. This software needs to be
     frame perfect, not a single frame can be lost. it is of the upmost importance.").
     The cause found: a 60 fps file on NTSC (59.94 fields a second) went through ffmpeg's `fps`
     filter at 60000/1001, which drops and repeats to fit — measured with a 60 fps clip whose
     every frame carries its index: 55 frames dropped and 51 repeated a minute, in bursts (the
     filter's rounding against the file's timestamps); with `setpts=PTS*1001/1000` first, none.
     a. The Source retimes a file at the delivery rate's 1000/1001 neighbour (60 → 59.94, 30 →
        29.97, 24 → 23.976, their doubles and halves) or across the film pair (24 ↔ 25): every
        frame shown once, slowed or sped up by K = file rate / (whole multiple or fraction of
        the delivery rate), accepted when 0.01 % ≤ |K − 1| ≤ 4.5 % (`retime`); as a telecine
        does it (NTSC's 1000/1001, PAL's 4 % film speed-up), the sound with it, its pitch too
        (`audio::retime_filter`: `aresample=48000/speed,asetrate=48000`; a clip in RAM read at
        a fractional step, `AudioClip::take_at`, Catmull-Rom). A file at another rate is
        converted as before, its drops and repeats counted (`source::delivered`, the same
        choices as `fps` within its rounding). ffmpeg's banner rates ("59.94", "23.98") are
        snapped to the standard rates they stand for (`snap_rate`).
     b. Presenter, whole fields: when the window missed refreshes, the fields due beyond the one
        shown wait (`debt`) and go one a refresh on the refreshes after — before, all were taken
        at once and only the last shown: a field lost at every stall of 2.5 refreshes or more.
        A field lasts k ≥ 2 refreshes (2.75 at 165 Hz), so the cadence is back within a field
        or two. Only locked at one refresh a field (60 Hz) is there none to spare: the fields
        beyond the first are dropped (counted), or the picture would trail the sound for good.
        Beam scan: one picture loaded a refresh while refreshes are to spare (it loaded every
        picture whose time had passed). `a_stalled_window_loses_no_field` (165 Hz whole and
        beam: every picture reaches the screen through stalls of 4–7 refreshes; 59.94 Hz: the
        drops counted).
     b2. Capture card at a whole ratio (29.97 pictures from 59.94 fields): a picture time on a
        field boundary went to one field or the other as the two clocks' sums rounded — a field
        early now and then, the next a field late (a judder: a field lost and one repeated);
        within 1 µs of a boundary a picture now belongs to the field that starts there.
     c. The count (`src/lost.rs`), by place in the chain: source rate conversion, source decoder
        late, receiver pacing (its safety net: a field period with no picture, or more pictures
        than periods), capture card (*Capture rate* by drop / repeat beyond its steady step: 60
        from 59.94 repeats one every 16.7 s; `capture_counts_its_drops_and_repeats`), the
        receiver's window and CRTX drive stalls (the oldest field dropped), the screen (above),
        the CRTX tube (fields passed less than half drawn — a jump of n field lengths loses n
        wherever it falls; frame time owed without drive after the stream's first second:
        repeated; `stream_counts_lost_and_repeated_fields`; the fields the receiver dropped
        before the tube took them are the receiver's: never one field twice), the recorder (a
        picture the encoder did not take). Lost and repeated are counted apart.
     d. Not counted where nobody looks: a window minimized (`App::logic`, which eframe runs
        minimized too, sets the queue's `watched`; the presenter starts its cadence afresh when
        the window is seen again), a TV window closed or its picture off, CRTX open (the 2D
        screen rests; it restarts when CRTX closes), slow motion, a tube rebuild or a change of
        system, the start (the screen's prebuffer, the tube's first second of drive).
     e. Shown: the top bar's *Lost N · repeated M* (green none, amber repeats, red a loss; the
        places on hover), the Status tab's table and Reset; `frame_log.txt` next to the program:
        each event with its UTC time and what happened, an episode's first at once and the rest
        (events within a second of each other) in one line when it ends or every 10 s.
     f. The owner's two hiccup logs of the session (17:07 and 17:10 UTC, v0.8.125): each an
        audio under-run at a file opened — the window stopped 5.5 s and 7.6 s (the Source's open
        dialog held the UI thread: no field shown while it was open, the receiver dropping the
        programme's fields), then the new file's first pictures 219 / 228 ms in coming (ffmpeg
        starting: the patch waited, the sound ran dry). The file dialogs (a Source's file or
        folder, an audio file, a preset's load and save) now run on a thread of their own, as
        the recorder's has since v0.8.82: the window goes on while one is open (`PatchUi::
        pick_for` / `apply_picks`, `App::take_dialogs`; a preset is saved as it was when *Save
        preset* was pressed). Not tested with a dialog here (none opens under Xvfb): the
        recorder's dialog has run this way on the owner's machine. The wait for a new file's
        first pictures stays (DECISIONS 340: it was 248 / 342 ms then).
     Tested on Linux only: the unit tests above; a 60 fps clip whose every frame carries its
     number, through the Source at 59.94 (`sixty_fps_file_plays_every_frame`, ignored, `IDX60`):
     3600 pictures, 0 skipped, 0 repeated; its sound slowed to 10.010 s for 10 s, 1 kHz → 999 Hz;
     the app under Xvfb (an overloaded 2-core machine, its window at ~10 frames a second): the
     readout and the Status table count the screen's losses there, the log writes them. Not run
     on the owner's machine: the owner's check is the readout and the log with the clock hand.
     (The pipeline test `hiccup_records_back_pressure_and_free_run` stalled its window 200 ms,
     with its 50 ms between takes 250 ms without a field — `DISPLAY_STALL` itself; under the full
     test run it failed twice here, passing alone: 150 ms now, the ~200 ms its doc meant; its
     assertions unchanged.)


343. LaserDisc overhaul (v0.8.127, owner: "Now overhaul/work on the laser disc module. As before,
     make the ui show all its knobs..Optimise the ui layout. Make sure the moshle features are
     realistic. Make sure they behave has intended. Additions if needed. Then, 5 critics agent
     pass. Then, big optimisation pass").
     a. The face (`src/ld_face.rs`, as the VCR's and the cable plant's): all 24 settings on it
        (`places_cover_every_setting`) along the chain DISC → CONDITION → PICKUP & SERVOS →
        PLAYER, SOUND, the disc from above and the RF spectrum under them (1012 × 510); a status
        strip (mode, the disc's code — CAV picture number, CLV time as the code counts it —,
        the sound heard, RF losses a second, the servo); the settings the state does not use
        dimmed. The disc map: drag the ring in or out — the position —, the scratches at their
        disc angles and laser rot's patches on the ring as the stage has them (its live values).
        The RF spectrum is measured on the readout (`rfscope.rs`), not drawn from figures: Hann,
        2048 points (RBW 31 kHz NTSC / 26 kHz PAL), 4 stretches of every strip, a peak detector
        in 300 points of 50 kHz, dBc (the unmodulated carrier at blanking at the play position),
        the model's noise at each frequency; the pickup's MTF and the player's RF channel dashed.
     b. Additions. The disc's codes (`vbi.rs`; IEC 60857 / 60856 as decode-orc and ld-decode read
        them): the programme status code on line 16 (CX flag, sound mode, parity), CAV picture
        numbers 1–79999 on 17 / 18, the chapter (stop bit set) on the second field's; CLV: the
        picture number (seconds, frame) on the first field's 16, the time on 17 / 18, the CLV
        code and the chapter on the second field; the NTSC white flag on line 11 (CAV); biphase
        2 µs cells from 0.188 H (the status code 0.172 H), 225 ns edges. CX (`cx.rs`; Pioneer,
        "The Audio Side of the Laser Videodisc", AES 1982): 14 dB, the knee 28 dB under the 0 dB
        reference (40 %), a 500 Hz control high-pass, fast 1 / 10 ms and slow 30 / 200 ms
        detectors, 16 dB headroom, calibrated on 1 kHz tones: 0 / +5 / +10 / +14 / −8 dB at
        0 / −10 / −20 / −28 / +16 dB; the player's expander Auto (the disc's status code — none
        with the codes off) / On / Off. The digital frame memory (CLD-3080: a 4fsc 8-bit store):
        a CLV still shows the last frame played, the disc playing on, its sound heard; without
        it the player pauses: the picture black, its syncs and burst kept (CLD-1200), the sound
        muted. *Sound out* Auto (digital when the disc has it; the default). The digital sound as
        the CD master holds it: 20 kHz, 16 bits, triangular dither (its 1 ms filter delay).
     c. Five critics (Opus, read-only) reported 52 points; each verified (the code read, the CX
        curve and the S/N recomputed, the sources checked) before a fix. Fixed:
        - The RF noise: the disc's, white on the disc and read through the optics (MTF² · v_clv
          / v), over the electronics' floor 30 dB under it (20 dB, the critic's guess, put CLV's
          S/N at 35 dB); `vcnr` the C/N at blanking in 30 kHz as disc figures are (default 62;
          presets' `cnr`, in 15 MHz, load + 27 dB). Its old white noise before the equaliser
          made CAV 7–14 dB cleaner than real players. Measured (spec-sheet style: a flat 50 IRE
          field, the composite out, unweighted, against 100 IRE; `measure_sn`): NTSC CLV 39.9
          dB, CAV 43.0 (r 82 mm) / 45.2 (141 mm); PAL CLV 38.1, CAV 40.9 / 43.3 — Pioneer: 38–43
          dB for discs of VCNR 58–63; spec sheets 45–51 on CAV test discs. The sound without CX,
          re the 0 dB reference: NTSC 59.0 dB (published ~55–58), PAL 67.2 (`SND_PAL`, a
          calibration to Immink's "approximately 10 dB superior"; the model at PAL's −26 dB
          carriers alone gave 55); CX 14 dB more.
        - Optics: the cut-off 2NA/λ = 1.27/µm (was an "effective" 1.6; ld-decode sees black /
          white carrier ratios to 1.46–1.55, which 1.6 cannot give); tilt an aberration
          (Shannon), the cut-off fixed; the video pre-emphasis ld-decode's (NTSC 320 / 120 ns,
          PAL 400 / 100 ns; PAL's deviation clip widened to 1.8 / 2.5 MHz for its overshoot).
          On a PAL CLV disc the upper chroma sideband (11.5 MHz) is beyond the cut-off near the
          hub: the TV's ACC keeps the saturation.
        - Levels (Immink et al., JAES 1984): PAL's sound carriers −26 dB, the EFM −22 dB with
          its 23 dB low-frequency pre-emphasis (was −27 dB, flat).
        - Defects as things on the disc: a layer defect lies across s / 1.67 µm tracks (≤ 64;
          on CAV the same place in as many frames), lasts s / v, comes v / v_clv as often (the
          knobs' at the nominal velocity); scratches on the surface, out of focus (the beam's
          0.86 mm footprint: (1 − 0.9 A)²; a 150 µm scratch −3 dB, no dropout; the DOC needs
          ~0.35 mm); laser rot's patches fixed on the disc (blobs 0.5–5 mm, the edges' creep),
          40 % of its C/N loss the carrier (the DOC sees it), its noise in the sound too.
        - Player: a CAV still freezes the frame before the one played (was two back); NTSC
          colour framing — a frame repeated an odd number of frames on (CAV still, CAV scan,
          the frame memory, the pause) has its chroma inverted in its burst-and-picture window
          (Pioneer EP0206199; the still's top third was in complementary colours); the CAV outer
          neighbour three revolutions back (an odd number of frames, its colour sequence); scan
          crosses `scan_n` tracks (was 15 ×); the PAL DOC takes the line 2H above with its
          chroma inverted (3M US3586762; was 1H, a hue error); `jitter` 10 ns by default (an
          H-sync and burst servo's residue, Olympus US4468709: 5–10 ns; 40 ns made a 10° rms
          hue wander), the time base "Analog (mirror / CCD servo)"; look-ahead delays a whole
          number of lines (one CLV revolution put the line sync off the module's line grid);
          the neighbour tracks' sound carriers reach the sound receiver (off track they
          interfere).
        - Sound: the 75 µs pre-emphasis pre-warped (the bilinear map put its 21 kHz corner at
          14.4 kHz); the receiver's low-pass 22 kHz (−1.7 dB at 20 kHz).
        - Codes: the CLV picture number on the first field, the status code, the chapter's stop
          bit, the cell timing and edges (b).
        - Face: the picture number / time and laser rot's turn from what the pickup reads (a
          still's), the CLV time in the code's 30 (25) frames a second; the spectrum over every
          strip, in dBc; look-ahead dimmed out of play.
        - Tried and dropped: the pit's second harmonic (n = 2, its lower sidebands at the RF
          band's edge at −28 dBc): its upper sidebands fold in the base-rate analytic filter —
          a 44 dB floor on CAV's S/N, the simulation's. Documented in `disc.rs`.
        - Not done (TODO 34): EFM errors (CIRC: interpolation, mutes at a poor EFM C/N), the
          sound's deviation interpolated between samples, PAL stills' colour sequence, a
          field-mode memory, film (3:2) white flags, the NTSC FM code.
     d. Optimisation (the 2-core test machine; `examples/ld_bench`, 60 frames of colour bars
        and a 1 kHz tone; run to run ±1 ms): NTSC 21.4–23.0 → 16.4–17.3 ms a frame, PAL
        25.5–28.2 → 20.5–23.3, the output bit-identical (the regression set unchanged by it).
        The mastering's clamps and float-to-integer conversions vectorise (the saturating `as`
        and the NaN-aware max / min kept them scalar: `finish` from 15 % of the stage to 5.6 %,
        `fm_incs_k` from 5.6 % to none in the top); the phase, δ and the readout cut straight
        into the disc's ring (the temporary buffers and their copies were 5 %); the read zeroes
        only the segments its fused read does not set; the sound receiver's CIC sums
        vectorise; the EFM table is made when a disc first has it (~40 ms a rebuild); the CD
        master runs only while the digital sound plays. And the sound on demand (as the cable
        plant's and the VCR's, `SOUND_ON_DEMAND`): when nothing takes the module's sound its
        receiver rests (~15 % of the stage). 256-line strips were tried: slower (cache).
     e. Tests: `codes_read_back`, `vbi_codes_come_off_the_disc`, `cx_compresses_and_expands_back`
        (±0.3 dB), `tone_and_noise_floor`, `rf_spectrum_of_a_flat_field` (the carriers where the
        model cuts them, the floor −C/N), `still_frames` (the memory, its colour framing and
        sound, the pause's syncs, CAV), `sound_noise_cx_and_digital` (NTSC, PAL + 10 dB, CX,
        the two mismatches the face warns of, the CD master), `video_sn_published`,
        `doc_hides_dropouts_not_specks`, `ld_cnr_migrates`, `places_cover_every_setting`.
     f. Regression: the three `laserdisc_d` patches change; the three `laserdisc_r` (a CLV still
        from the first frame, no memory: 0 V before, a synced black screen now, g). Tested on
        Linux only: the tests, the regression set, the app under Xvfb (the face on NTSC / PAL
        patches, seven standard switches with a LaserDisc patch). Not run on the owner's
        machine.
     g. The knobs' extremes (the check before release: every setting at its ends, NTSC and PAL,
        `examples/ld_bench` reporting non-finite samples and the picture's range; the pictures
        through the TV). Found and fixed:
        - The PAL DOC blew the picture up (to 10²⁴) when a loss lasted longer than 2H — a
          tracking offset of 0.4 track or more, a CAV scan of 6 tracks, the look-ahead's first
          CLV turn: it substitutes lines it substituted (the last good line repeated, as a
          recirculating DOC does), each through `y − 2 · bp(y)` again, and the band-pass's
          window ripple (~0.7 %) gained ~1.5 % a pass. Its band-pass now `doc_bp`: |H|² (H on the
          band's square root), scaled to a peak just under 1 — its response within [0, 1], the
          loop never gains (`long_dropouts_stay_bounded`: 9 × 10¹⁴ with the old filter).
        - The DOC substitutes in runs (up to 2H less the band-pass's reach: the reads final) with
          the shared FIR kernel: PAL, the look-ahead's first turn 1.0 s over a normal start →
          0.08 s; a tracking offset of 0.45: 61 → 26 ms a frame; the extreme's 107 → 30 ms.
        - The colour framing's windows and the pause screen were on the line grid, the stage's
          output is its latency late (NTSC 41 samples, PAL 49: 2.8 µs): the inversion took the
          sync's trailing edge and left the picture's last 2.8 µs (complementary colours at the
          right edge of a CAV still's odd frames); the pause left the picture's last 2.8 µs (a
          sliver at the right) and blackened the burst's end. Both `lat` late now
          (`colour_framing_lines_up`: a CAV still's frames alternate their chroma to the
          picture's right edge, bursts too; a pause black over the whole picture).
        - The pause screen is the programme's frame each frame, its picture black, made as late
          as the output: its syncs and burst clean and in sequence (no inversion needed). From
          the last frame played it kept that frame's damage (with a tracking error: broken syncs,
          picture on the vertical interval's lines — the TV rolled), and a still from the first
          frame (nothing played) put out 0 V. The black covers Rec.601's 720 samples (the
          standard's active window left fringes of colour at the edges); SECAM keeps the line's
          rest carrier, continued from its back porch (flat black made the TV's discriminator
          ring: a magenta band at the left).
        - Not changed: with the pickup 0.45 track off the RF is under the DOC's threshold most of
          the time and the DOC repeats what it holds (a patch started there: its first lines) —
          a real tracking servo slips to a track; TODO 34.

344. (v0.8.128) Lost fields and the sound stuttering in the owner's LaserDisc patch (Source →
     Encoder → LaserDisc → TV, the LaserDisc's Audio L / R into the TV's; the time base
     "mirror / CCD servo", CLV at 145 mm). `frame_log.txt`: one stall when the patch was rebuilt,
     then "lost at the receiver: window stalled … the window still behind" 2–4 times a second for
     minutes; the speakers' buffer 254 ms against its 140 ms target; the load 46 % (peak 49 %).
     a. Cause: the receiver's free-running (v0.8.82: the window stalled, the simulation paced by
        the clock, the window's oldest field dropped) ended only with two places free in the
        display queue. A window taking at the field rate from a queue the receiver refills at
        once never leaves two: after one stall — here the speakers short of sound as the patch
        was rebuilt (`sound_deadline`, v0.8.125) — it stayed free-running for good. Its clock
        dropped a field whenever the window's take came after it, and a field going at once into
        the place the window had freed ran the patch faster than real time: more sound than the
        speakers play, the buffer over its target, the ring skipping to come down (the stutter).
        Now free-running ends at the first field that finds its place without one dropped (the
        window took one), as the CRTX tube's drive (v0.8.126). Test
        `free_run_ends_when_the_window_takes_again` (a window on a 165 Hz monitor, the queue
        refilled at once): before, 150 fields lost in the 3 s after the stall's second and 53.5
        frames a second; now none, 29.9 a second.
     b. The engine told the cable plant and the VCR whether their sound is taken, not the
        LaserDisc (v0.8.127 put it in the wrapper's `SOUND_ON_DEMAND` only): its sound was made
        always. The engine uses the wrapper's list. Test `laserdisc_sound_only_when_taken`
        (failing before: its face's "nothing takes it" never came).
     c. The LaserDisc with the analog time base: `read_frac` (a track read between samples, the
        FM phase interpolated) ran scalar — bounds checks and the envelope's test inside the loop
        — half the stage's time: NTSC CLV at 145 mm 31 → 21–23 ms a frame (the digital TBC 16) on
        the 2-core test machine. The output bit-identical (the picture's hash and the sound,
        NTSC CLV and a PAL CAV scan).
     d. Tested on Linux only (the tests; the pipeline test simulates the window); not run on the
        owner's machine.

345. (v0.8.129) The LaserDisc's face (owner: "Remove picture 1" — the disc seen from above;
     "any debug like this has no place on a UI it makes it bloated and big for no reason. Leave
     that to the settings or module TAB" — the blocks' lines of figures and notes; "put those 2
     choice on the 'player' section" — *Sound out*, *CX decoder*): the face holds the controls,
     the status strip (mode, the disc's code, the sound heard; the RF losses and the servo note
     went with the rest) and the RF spectrum, now the face's width; 510 → 436 px high. The
     figures (speed, carriers, C/N, RF losses, optics, RF channel, the dropout compensator, the
     sound) are in the inspector's Module tab (`ld_face::figures_text`), above the module's
     description. The VCR and the LaserDisc marked mastered (`modules::MASTERED`, DECISIONS
     319).

346. (v0.8.130) The LaserDisc's RF spectrum off its face (owner: "Remove this from the Laser disc
     module"): `rfscope.rs`, its live values and the stage's measurement went; the face is the
     controls and the status strip (436 → 234 px high). The satellite FM link remastered (owner:
     "remastering the Satellite FM link module like we did with VCR and Laserdisc. Please, this
     time, be cautious of UI space. I want all the knobs there but don't add stuff that really
     don't need to be there like debug values or visuals"; then, during the work: "stop making
     these mastering of the UI so wide, prioritize making them square/rectangle shaped"); five
     critics (uplink & transponder, downlink & receiver, code, face, behaviour & docs) and the
     fixes; an optimisation pass.
     a. C/N in 27 MHz (`cnr27_db`, was `cnr_db`). The setting was the C/N in the receiver's IF
        filter: a narrower filter had the same noise power in less bandwidth — a higher noise
        density, 3 dB more video noise at 18 than at 36 MHz above threshold, and no gain at
        threshold: narrowing only truncated. Link budgets and receiver specs give C/N in 27 MHz
        (EBU / WARC-77; Comtech's "C/N = 14 dB (noise BW 27 MHz)"); the IF takes its share,
        √(B / 27 MHz) (the filters are one shape scaled; exactly 1 at 27 MHz). Above threshold
        the picture's noise is the same for every IF (test `cnr_is_given_in_27_mhz`); near it
        the 18 MHz IF clicks far less on grey (threshold extension) but truncates saturated
        colours. The key renamed so saved patches migrate (`preset::migrate_sat`: the same C/N
        in their IF, 10 log(27 MHz / B) less; cables and modulation depths on `cnr_db` land on
        `cnr27_db`; test `satellite_cnr_migrates`).
     b. The discriminator at 2× the RF rate (critic 2): at R ≈ 1.2 × the IF a phasor turning
        near ½ cycle a sample (the carrier near the IF's edge, plus noise) wrapped into false
        clicks — sparkles at 12–13 dB on saturated bars — and a click turning the phasor round
        the origin inside one sample was lost. Against a 12× reference (27 MHz IF, offline):
        ±12 MHz of deviation at 8 dB gave 8.7× the clicks, 29× at 10 dB, false ones at 12 dB;
        an unmodulated carrier 12 % at 8 dB. Now the channel's IFFT is zero-padded to 2·NR
        (exact band-limited interpolation), the noise table, the terrestrial carrier and the
        impulses are made at 2R, the two sub-steps summed per RF sample: 1.3–1.9× (7–10 dB)
        and none above threshold, the unmodulated 41–66 %; 3× / 4× (manual oversampling) closer.
        F = 3 or 4 inside would cost +70 / +80 %; F = 2 costs +17 % (NTSC 13 → 15 ms a frame
        on 2 cores). Test `no_false_clicks_above_threshold` (25 MHz/V, saturated chroma: ≤ 3
        clicks at 14 dB; at 8 dB within 1.6× of 4× oversampling).
     c. LNB band (Ku / C) and the receiver's polarity (`vid_pol`, its band switch: "set for" Ku /
        C, as real receivers coupled the polarity to a C / Ku switch — critic 2): a C-band LNB's
        LO (5.15 GHz) sits above the signal, so everything it converts comes out mirrored —
        modelled as the received signal conjugated (the carrier, the interferer, the terrestrial
        carrier); the receiver negates its video for C. A mismatch: the negative picture, its
        whites at sync level (no lock); matched, what sits on the receiver's side mirrors
        against the carrier (an LNB offset tears the opposite polarity: test
        `polarity_must_match_the_lnb`). The sound unaffected (a negated subcarrier is the same
        FM).
     d. The transponder (critics 1, 5: the TWTA knob did nothing — the IMUX was a zero-phase
        raised cosine, the carrier inside its flat part made no envelope ripple for the AM/PM):
        the IMUX now has a self-equalised filter's group delay, flat over ±70 % of the
        half-band, rising as (2f/B)^8 to 20 ns × 36 MHz/B at the band edges (an unequalised
        6-pole Chebyshev: 39 ns at the edge, 9 ns at ±70 %; no published IMUX figure found —
        an assumption, TODO 35). The TWTA's effect stays small inside a 36 MHz transponder (PSNR
        vs off 64 dB; 56–58 dB in 27 MHz), as one FM-TV carrier in a real transponder. The
        interferer is another FM-TV carrier through its own transponder (the IMUX's shape) and
        our IF, built in the receiver's spectrum and shifted by whole bins: any offset to ±20
        MHz (it was clamped to ±0.45·R — 14.5 MHz at 525 lines, the US 20 MHz spacing simulated
        at 14.5 — and unfiltered, its spectrum folding into the IF); no longer forcing the
        transponder's own pass. 26 MHz transponders (Astra 1A) appended.
     e. Rain's sky noise (critic 2): an absorber at ≈ 275 K adds 275 K·(1 − 10^(−A/10)) to the
        system's noise temperature (C band ≈ 75 K: LNB ≈ 50 K + antenna; Ku ≈ 150 K): a 3 dB Ku
        fade costs 5.8 dB of C/N, not 3 (the thermal noise only; the default, no rain,
        unchanged). The noise and the impulses follow an LNB offset (rotated with the IF filter;
        they stayed centred on the carrier, so the one-polarity clicks Rice's theory gives an
        off-centre filter were missing); the shifted filter no longer wraps round ±R/2 (its far
        skirt reappeared on the other side). LNB drift's time scale 30 s → 2 min (thermal).
        Impulses' level in 27 MHz (they ignored the IF's width). The terrestrial carrier at any
        offset in the IF (it was clamped as the interferer).
     f. Auto oversampling also covers the IF filter whole (R ≥ 1.08 × its width; a 36 MHz IF
        behind a 27 MHz transponder was cut at ±R/2 and its noise short by 0.4–0.9 dB); the
        default (27 MHz IF, 36 MHz transponder) keeps 32.2 / 35.5 MHz.
     g. Sound: mono 6.20 (US), 6.50 (Astra), 6.60 (Eutelsat I / II, Intelsat VA) and 6.65 MHz
        (the commonest European carrier: 53 channels in a 1991 list, Intelsat V / VI, Eutelsat
        II, Kopernikus — critic 1) beside 6.80 and the Wegener pair (appended); 50 µs beside 75
        µs and J.17 (receivers' de-emphasis switches offer 50 / 75 µs / J.17: Kathrein UFD 520).
        The modulator holds the audio linear between its 48 kHz samples — a sinc² droop, −0.45
        dB at 6 kHz, −1.8 at 12, −3.1 at 15 (found by the tests' 6 kHz tone) — now corrected by
        a 5-tap inverse ahead of it (−0.09 … +0.005 dB to 15 kHz), its 2 samples labelled at
        their place (the latency unchanged: test `sound_latency_is_fixed`, 50 samples by
        cross-correlation, 48 + the receiver's filters). Tests
        `every_sound_mode_carries_the_programme` (1 and 6 kHz within 0.25 dB, the Wegener
        pair's crosstalk under −60 dB), `emphasis_networks` (75 / 50 µs, J.17 at 6 kHz against
        the analog networks).
     h. Switching (critic 3): a change of sound mode or emphasis rebuilt the chains mid-stream —
        0.9 ms of silence then a click up to 1.2 × full scale; a change of RF rate (the IF or
        transponder filter, the oversampling) built a new engine: four lines of 0 V without
        sync, the mute reset (a frame of full hiss when muted). Now a new receive chain is held
        silent two frames and faded in, and a new engine carries the stream on (the input not
        yet modulated, the output not yet out, the clamp, the carrier's phase, the fades, the
        mute, the modulators). Test `switching_neither_clicks_nor_drops`.
     i. The face (`sat_face.rs`): controls only, all 31 settings, near-square at the owner's word
        — 502 × 450 px (first 1012 × 212 in one row): UPLINK → SATELLITE on top, DOWNLINK →
        DISH & LNB right to left under them, RECEIVER across the bottom, the flow drawn through
        them. The settings list grouped and ordered as the face (saved by key). Dimmed: the
        rain's time with no rain, the sway's rate with no sway, an interferer's offset with it
        off, the impulses' level with none — not while a cable modulates the partner (critic
        4). The figures in the inspector's Module tab (`sat_face::figures_text`): the Carson
        bandwidth (deviation + dispersal + 2 × video) against the narrower filter — truncation
        warned past 1.1× (PAL's defaults, 28.1 MHz in a 27 MHz IF, show none: critics 1, 5) —,
        the C/N in the IF and its margin over the threshold, clear sky and at the deepest fade
        (rain with its sky noise, the sway, 2σ of scintillation), the receiver's live estimate
        and mute (`satellite::live`), the sound with the drive's deviation against the ±70 kHz
        channel, the polarity, the RF rate. Captions: *TWTA* (it overflowed its cell), *PN @10
        kHz*; the interferer's offset to 0.01 MHz. Marked mastered.
     j. Knob extremes (test `knob_extremes_stay_finite`, both ends of every knob, the
        oversampling's ends): the picture and the sound stay finite; an interferer near the
        carrier's level captures the discriminator (at 4 MHz/V without pre-emphasis the picture
        swings to the IF's edge, ±4 V; the sound, at a 10 kHz deviation's gain, to 6 × full
        scale before the mute closes) — as a real receiver's would, its baseband stages not
        clipped here (TODO 35).
     k. Optimisation (`examples/sat_bench.rs`; picture and sound hashes unchanged, NTSC / PAL /
        SECAM): the sound's decimating FIR as two dot products (LLVM had interleaved them
        through shuffles: 0.73 → 0.27 ms a channel), the clamp's sync search correcting each
        sample once (0.77 → 0.3 ms), the output copied once (not through the FIFO), the input's
        clamp fused into its copy: the sequential part a frame from ≈ 1.8 to ≈ 1.1 ms (what the
        16-thread target waits on). The parallel part is FFT-bound (two NR-point FFTs a hop in
        the channel); with b. the stage is +17 % overall.
     l. Not taken: a separate receiver de-emphasis switch, audio bandwidth (130–400 kHz) and
        tuning (critic 2; TODO 35) — the face would grow by three settings for a mismatch
        effect; the OMUX (flat over the carrier).
     m. The default output changes (b, d, g, h: the regression's six satellite patches, NTSC / PAL
        / SECAM, direct and through a receiver — every other patch identical). Tested on Linux
        only; not run on the owner's machine.
347. (v0.8.131) The time-base corrector remastered (owner: "Lets do all of these [the ten additions
     listed]. And then you will remaster the module. keep the UI small, tight, square/rectangle,
     do not section this ui. Then you will do 5 critics agent and fix it. then you will optimize
     it and then mark it as mastered with the green blip"); five critics (realism, code, face,
     behaviour, VCR integration) and the fixes; an optimisation pass.
     a. The store holds 5 frames (was 4): a reference frame now starts anywhere in a block (the
        genlock) and reads its last lines in the next block while the writer goes on. The
        synchroniser goes by where each input frame began (`fstart`), not by complete frames:
        reference frame k (its line 1 at raster sample tr) shows the newest input frame that began
        at least `PICK_MARGIN` = 2 lines before tr (the write side places a line once the next
        line, the correction window and the interpolator's taps are in: ≈ 1.5 lines), kept while
        it stays valid and no more than a frame behind (constant delay), else re-chosen (a frame
        repeated or dropped, counted); a newer frame is taken only once it began `PICK_HYST` = 8
        lines past the margin (critic: a deck that came early to stay — locked to the advanced
        sync — kept the frame of delay it had before it locked; one hovering at the margin now
        keeps its frame instead of skipping and repeating by turns). An input in phase with the
        raster: one frame of delay, as before; one 32 lines early (the advanced sync's VCR): 32
        lines. A frame with over 30 % of its picture lines without a usable sync (a deck locking
        up, the input lost) is not shown (lines spoilt by dropouts are the compensator's).
     b. Genlock: the Ref input's vertical (first broad pulse, its half-line with the H offset
        taken off), H (median of the lines' 50 % sync edges, sliced at half the reference's own
        tip: a 4 V advanced sync was sliced at the standard's threshold and its H read wrong) and
        subcarrier (the bursts of the reference's lines 30–230 of each field against the
        canonical carrier; PAL: their mean, and the V-switch from the lines' ±45° swing; none on
        a sync-only or black-and-white reference: the subcarrier runs on as it was) measured
        every frame; a steady reference's H and SC smoothed over a few frames, a jump taken at
        once; three frames without one: running on from its timing (as a sync generator's
        counters). The output's delay D = the reference's lines and H + *H timing* is split into
        whole lines (the read side shows reference line idx − Dl at raster line idx) and a
        sub-line part ≥ `POST_MIN` = 4 samples (a post-delay: whole samples from a history, the
        fraction by the Lanczos-4 interpolator, never shorter, so the interpolator has its taps);
        the regenerated burst and the chroma's carrier turned by the reference's SC − w·H timing
        (a pure delay keeps SC-H) + *SC phase* + w·ds (the post-delay's own turn made up). PAL's
        V-switch follows the reference's.
     c. Inputs and outputs: composite, S-Video (Y, C) and component (Y, Pb, Pr) in and out, *Ref
        (genlock) in*, *RF dropout in*, *Advanced sync out* (`wrap::sync_in_port`,
        `sync_out_port`). *Input* Auto takes the jack carrying the sync — S-Video's Y, then
        component's Y, else composite — as a deck's S jack takes over from VIDEO; the face's
        line names what it took. S-Video and component are stored as luma and chroma apart
        (`cstore`; component encoded to Y / C at the input by `vcr::ycconv`): no Y/C separation,
        no comb; the outputs are made only when taken.
     d. The converter (`Adc`), on the write side after the clamp: a 31-tap anti-alias filter
        (−6 dB at 0.40 of the clock, flat to 0.35; 13.5 MHz: 0.44, Rec. 601's luma filter),
        then the clock — 4·fsc, the store's own grid (a clock within 1 % of it is taken as it:
        PAL's 4·fsc is 0.09 % off); 3·fsc burst-locked (samples at fixed phases of each line's
        burst, PAL's ±45° swing taken off; SECAM, with no subcarrier to lock to, runs line-locked
        at PAL's clock); 13.5 MHz line-locked, Rec. 601 4:2:2 (the composite split at the
        converter by the decoder's chroma band-pass; the colour differences coded where they are
        decoded) — sampled from the store's grid and put back on it by the Lanczos-4
        interpolator. Codes: composite as SMPTE 244M (525: blanking 60, white 200 of 255) and
        the EBU's (625: 64, 211), 4:2:2 as Rec. 601 (black 16, white 235; Cb / Cr on 225 codes
        about 128); 10 bits four times as fine; the end codes reserved, what lies beyond clips.
        The output's encoder codes the same way (`AdcFigures` for the Module tab).
     e. Colour: three paths — decoded against the burst (velocity compensation as before), the
        chroma level by the ACC (the burst's gain followed over `ACC_LINES` = 12 lines: it
        settles within the vertical interval after a head switch, and a line's burst noise does
        not flicker the next line's colour; off: the chroma as it came), combed, put on the
        output's subcarrier with a regenerated burst; passed as it came with its own burst
        (*Colour correction* off, and SECAM: no burst to lock to); no burst found: the luma at
        full band (`live::COLOUR`).
     f. The comb (as the DPS-290's 3-line adaptive): in the colour differences the lines `comb_d`
        apart in the field (NTSC 1, PAL 2: the subcarrier turned half a cycle) carry the same
        chroma and the luma's detail at the subcarrier turned over: three lines' weighted mean
        where the outer two agree (|Δu| + |Δv| < 5 % of the white–black span), else the two-line
        mean with the nearer one if within 10 %, else the band-pass alone; what the comb takes
        off the chroma goes back into the luma, remodulated on the stored line's carrier. Stored
        composite lines only, neighbours of the same frame and field.
     g. Y/C delays (the DPS-290's): vertical, the colour of the line 1 after to 2 before in the
        field; horizontal −420 … +620 ns (whole samples). Proc amp on the picture only (blanking
        and sync stay the reference's): *Video* ±3 dB about black, *Black* ±20 IRE, *Chroma* ±3
        dB, *Hue* ±30°, *R−Y* / *B−Y* ±10 %.
     h. Noise reduction: recursive against the last frame's output of the same raster line, k =
        15/16 · amount · clamp(2 − 2m / *NR motion*, 0, 1), m the frame difference low-passed
        over 5 samples (≈ 0.3 µs: the noise itself does not read as motion; the chroma: |Δu| +
        |Δv|) — the units' recursion curve, a flat floor for the noise then falling with motion;
        random noise −15 dB at 100 %; the history restarts when it is turned on.
     i. Dropouts: the level detector (the 4-sample mean below blanking by *DO level* × sync, or
        above white by 0.6 × *DO level*: FM demodulator spikes) and / or the VCR's RF dropout
        pulse (*DO from*; read at the line's input positions, a line later with *DO pulse delay*
        1 H), each run widened by 1.5 µs; patched from the line 1–2 above (*line*) or the frame
        1–2 before (*frame*; a held picture: the line above), a line mostly flagged replaced
        whole; counted (`live::DOC_LINES`). *VBI lines*: the data lines pass as they came.
     j. Freeze: frame, field 1 / 2 (the other field the mean of the lines around it; a passed
        chroma's lines would cancel: the line above), strobe (a new capture every *Strobe*
        frames), film (the DPS-290's film mode: 3:2 for 525 lines, 2:2 for 625, each output
        field from its picture's first field). A hold copies the newest frame written whole
        from line 1 (`complete`; a frame whose first field was never written froze half
        black), not newer than the one shown.
     k. The advanced sync: the line table's composite sync × 4 / |sync|, 32 lines ahead of the
        output on the reference's numbering, or on house timing (*Adv. sync* 0 lines).
     l. The VCR's *Ext sync in*: the playback drum locks so that the deck's vertical sync comes
        where the external one's does — the lock point in whole lines from the recording's own
        vertical sync (on the input recorded) to the external's, the deck's latency padded to
        whole lines, taken once three frames agree and dropped after eight that do not (a
        reference at another field rate is no reference). The servo's reference
        (`ServoCfg::ref_off`): a small move (< 1/16 frame) is followed by the phase loop, a new
        one locked to afresh — the drum alone, the read point put a lock-up's error from it
        (the picture rolls a little, then holds). On the TBC's advanced sync its delay falls
        from about a frame to 32 lines (test `tbc_advanced_sync_locks_a_vcr`, both creation
        orders). The VCR's *RF dropout out*: where the watched deck's RF dropouts spoil the
        luma, delayed as the luma is (test `dropout_pulse_marks_the_dropouts`).
     m. The engine: in a feedback loop the cables into a Ref / Ext sync port are the ones that
        close it — the loop's modules in Kahn's order without them (lowest index first) when
        that covers the loop, else by index as before: the deck runs before the TBC whatever
        order they were made in, its reference a frame late (a timing reference: whole frames
        of lag change nothing).
     n. The face (`tbc_face.rs`): controls only, all 30 settings, 362 × 362 px — thirteen
        choice / switch lines in pairs and three rows of knobs, no blocks or titles (owner);
        dimmed where they have nothing to act on (not while a cable modulates the setting that
        decides); the figures in the inspector's Module tab (`tbc_face::figures_text`). The
        settings list follows the face. Marked mastered.
     o. Critics' fixes besides those above: the slicer's pre-filter 4 → 8 samples (0.5 µs: a
        noisy tape's syncs were lost at a VCR's noise 20) and its AGC re-seeded from the levels'
        2 % / 20 % points (from the minimum — a noise or dropout spike — no sync crossed again:
        a deck's search or a noisy tape never locked); V lock kept through an H re-acquisition,
        a frame's start extrapolated when the tracker locks mid-frame (trick play showed no
        picture); re-checked after the fixes: SECAM through S-Video 26.0 dB against the source
        with colour, component 20.6 dB with colour, a black-and-white reference 26.5 (NTSC) /
        28.0 dB (PAL), PAL teletext through the store whole.
     p. Optimisation (`examples/tbc_bench.rs`, the output's hash unchanged at the defaults,
        NTSC / PAL / SECAM): the slicer's boxcar summed whole (a running sum is a chain of
        dependent adds through every sample) and its threshold search 16 samples a test; the
        interpolator, the anti-alias filter and the chroma band-pass with their outputs in
        registers over the taps (`dsp::fir`, new `dsp::fir_sym`: a symmetric filter's pairs,
        the zero taps of a quarter-rate band-pass left out — the same sums in the same order);
        the decoder's and the comb's carrier from a block table (`rotor`: no chain of dependent
        multiplies through every sample); the comb writing only the lines it changes, choosing
        by selects; the output pass reading the planes where they are and the settings as
        locals (`Coder`: through the closure's captures every coding loop ran scalar); the
        dropout detector's line test first; the converter's resampling four samples in flight;
        the output written into the input's buffer; the boxcar and the post-delay over the
        threads. 7.6 → 4.5 ms a frame NTSC, 13.3 → 5.8 PAL, 10.1 → 5.5 SECAM (2-core Linux
        machine, baseline x86-64 build; v0.8.130's simpler TBC: 3.7 / 5.5).
     q. The default output changes: the regression's six TBC patches (NTSC / PAL / SECAM, direct
        and through a receiver); the three proc amp patches' chain hash (its band-pass shares
        `analytic_chroma`: the taps of 1e-17 left out), their pictures identical; every other
        patch identical. Tested on Linux only; not run on the owner's machine.
348. (v0.8.132) The proc amp kept beside the TBC's (owner: "we'll keep the proc amp module but we
     won't do much with it just make sure all parameters of it are pinned by default to the ui
     and then mark this module as mastered"): what the TBC's proc amp lacks — gain 0–2×, chroma
     0–3×, hue ±180°, sync and burst amplitude, white / black clips, the timing passed through
     uncorrected, no digitising or re-encoding — stays in the module. A new proc amp shows all
     nine settings on its face (`default_pins`: a device shows its first four) — two rows of
     four knobs and the *Regenerate* line, 236 px wide —, with captions that fit their cells
     (*Video*, *Black*, *Chroma*, *Hue*, *Sync*, *Burst*, *White clip*, *Black clip*: the long
     names were cut off) and the clips at their ends reading "off"; saved patches keep their
     own pins. Marked mastered. The signal unchanged.
349. (v0.8.133) The vision mixer remastered (owner: "Let's add 7, 12 and then do the
     overhaul/mastering of the module" — 7 the key mask, 12 more wipes: position, aspect,
     rotation, wavy edges, repeated patterns, more shapes —; "As usual, overhaul UI and what it
     does and should do then 5 critics agents and fix it and then optimize it"). The period's
     pattern generators and keyers as the model (GV 1200: "position, aspect, rotation, and
     modulation", "H and V multiples", the box and force masks; WJ-MX50's one-way wipes; GVG's
     system-timing practice; SMPTE RP 168's switching point).
     a. The additions: the key mask — a box (left, right, upper, lower edges −10…110 % of the
        picture, its softness the same on the screen both ways) that inhibits the key inside or
        outside it or forces the foreground on inside or outside it, on the luma and the chroma
        key; the wipe generator — eleven patterns (the five before, diamond, the two barn doors,
        cross, corner, clock) on one tile of `mult_h` × `mult_v` tiles, moved (the positioner),
        turned, stretched (aspect), with wavy edges (modulation and its waves).
     b. The face (`mixer_face.rs`): all 41 settings, controls only, 362 × 468 px, no sections —
        eleven lines in pairs and five rows of six knobs, each row one thing (the T-bar and B's
        timing; the wipe's edge, border and rotation; position, aspect, repeats, modulation;
        the waves and the mask's box; the keys); the settings list in the face's order, no
        groups (it put eleven headings). The T-bar's words are the position in effect (the
        hardware's lamps beside a lever a take left behind), "key on" / "key off" for a key;
        levels in %, the V offset in whole lines. Dimmed where nothing acts (all but *Effect*
        with nothing on B's jack or in bypass; the auto time in Cut; the position of a straight
        edge, the aspect of a straight or barn-door edge, the rotation of a round circle, the
        repeats along an unturned edge's own direction; the chroma key's whole effect under
        SECAM; B's drift unless it runs free). The Module tab: on air (the effect in use, a
        cable's modulation taken), the take running or held, the lever detached, the key's
        coverage and what it is aimed by (B's luma range against the clip, its strongest hue
        against the key's), the reference, each input's burst against it, its PAL V-switch and
        the turn given, B's timing signed (early / late), the wipe's edge. Marked mastered.
     c. The critics (five: realism, behaviour, code, face, integration; 59 findings, verified
        and consolidated): the mixer's own reference — its sync, blanking and burst at the
        standard's nominal timing and subcarrier, both inputs' pictures gated into it (before, A
        was the reference: a mistimed, VCR or black-and-white A took B's programme with it;
        GVG: every source timed to the switcher's reference); SECAM's rest carrier with the
        picture of the source on air at the line's start (the receiver's line ident); the keys
        and the border on the reference's subcarrier; *A (bypass)* untouched.
     d. Colour framing a choice: *Colour frame (genlock)* the default — NTSC's 180° steps, PAL's
        quarter turns and V-switch put right, a residual SC error left (trimmed at the source);
        *Auto SC match* the old default (it cancelled a TBC's SC phase trim and let a raw VCR
        mix with true colours — no real mixer does); *Off*. On A and B. A turn under 0.1° is none
        (a TBC's 0.004° ran the chroma pass every frame: 6–8 ms). B's burst figure against the
        reference in both PAL branches (its sign was wrong with the V-switch opposite), the
        V-switch reported apart. The burst measured through a Hann window (a window of no whole
        number of cycles leaked ~2° at 30°).
     e. The wipe's geometry: the centred shapes on a fixed scale (their size at a T no longer
        changed with rotation or position: a box at T = 0.3 covered 9 % to 25 %), the straight
        edges and the corner across the tile's extremes (the cross's and the corner's range,
        found on a grid, left A at T = 1); the circle on the parabola law (W ∝ r²: the analog
        generator's sum of parabolas, its radius as √T); the modulation fixed on the screen (the
        H ramp moved by a sine down the picture, the V ramp across: before, along the polar
        angle, so the aspect and the position moved the waves of a straight edge); the key
        signal band-limited (a hard edge was stair-stepped); the waveform limited to 0…1.
     f. The bus flip: a mix, wipe or the like at T = 0 is A, at T = 1 B whole (a moved or turned
        pattern may leave A to the end, as on the hardware); a key at T = 0 is off. The luma
        key's clip its threshold (the key starts there; inverted, on 1 − Y — before the clip was
        the half-way point, the key inverted after it; the default 0.40 → 0.35, the same key);
        SECAM's luma key fades the luma alone, the chroma switched at half. *Force outside the
        box*.
     g. The take: in Cut it cuts at once (it waited half the auto time); from part way it goes
        on the way T was going; a press while it runs holds it, the next goes on; after it the
        lever is detached until it meets T (its first move jumped T back). The wipe's direction:
        normal / reverse one way (the default: back from B, A comes in the way B did), flip-flop
        plain or reversed (the only way before). Vertical-interval switching at RP 168's point
        (525: line 10, 625: line 6, 30 µs in), a moving T per field (field 1 half way).
     h. Source B: a genlocked B early by up to half a line read from the same frame (a frame
        late before, its first frame black); re-timing starts with B's frame in every slot of
        the ring; a fixed delay one interpolation phase for the whole line; line-locked holds its
        V offset (it slipped at the drift).
     i. The figures: the key's coverage over the picture (pass-through: 130 %); on air A with
        nothing on B's jack and under a SECAM chroma key; the bursts measured in bypass; B's
        timing signed (an early B read "524.98 lines behind").
     j. Patches saved before: flip-flop as they did (*Direction* flip-flop, plain or reversed),
        the luma key keying where it did (the clip moved to the threshold, a cable's depth turned
        over for an inverted key), the cables' depths on *Pattern* (5 → 11 options), *Direction*
        (2 → 4) and *Colour framing* (2 → 3) scaled to the same steps (a choice's modulation
        spans its options); a cable into a setting this version does not know is said (it was
        left out silently).
     k. Tests: the wipes (ends, half way, ends unmoved; the old patterns; the range over a sweep
        of the modifiers; the size turned or moved; the parabola; repeats, rotation, modulation;
        the direction), the mask's five modes, the luma key's threshold and pass-through
        coverage, the reference (sync and burst whatever A is; a timed A out as it went in),
        colour framing, the take and the lever, an early B, the readout, the face's places and
        dims, the old patches' migration; nine two-source regression patches (a modified wipe, a
        forced-mask luma key, a masked chroma key; three systems).
     l. Optimisation (`examples/switcher_bench.rs`, the hashes unchanged but SECAM's mixes —
        two 6·10⁻²⁰ taps of the luma filter left out): `dsp::fir_sym` in the chroma pass and the
        frame filter, the frame filter on the lines and samples that matter and without a padded
        copy, the generator from per-frame tables (no tile arithmetic per sample) in a loop per
        pattern with and without modulation, a wipe line all A or all B copied, the border made
        only where it is, a bus on air blended straight in. NTSC / PAL / SECAM, ms a frame:
        luma key 1.8 → 1.2 / 2.4 → 1.7 / 4.0 → 2.4, chroma key 2.7 → 2.1 / 4.2 → 2.9, SECAM mix
        3.3 → 2.2, the clock 2.0 → 1.3 / 3.0 → 2.1 (2-core Linux machine, baseline x86-64 build).
     m. The default output changes: the regression's three random-settings mixer patches (an
        additive mix at T = 0: A now exactly, by the bus flip — `vb + (A − vb)` rounded); nine
        new mixer patches; every other patch identical. Deferred: TODO 37. Tested on Linux only;
        not run on the owner's machine.
350. (v0.8.134) v0.8.133 crashed at startup (owner: "Software crashes on startup. fix"; crash log:
     "unknown param mode", the main thread): the canvas read the vision mixer's `mode` setting
     for every module it drew (`patch_ui.rs`, for the mixer's knob words) and `ParamSet::idx`
     panics on a key a module does not have — every patch with any other module crashed on its
     first frame. The tests never drew a module and the screenshots showed the mixer alone (the
     canvas draws only the modules in view). Read for the mixer alone; a new test draws every
     module on the canvas and in the inspector in the three systems (`every_module_draws`: it
     fails on v0.8.133's line). Tested on Linux only.
351. (v0.8.135) The coax cable remastered (owner: "Next we do mastering on the Coax Cable module.
     Go over it, see what is unrealistic, what needs added, keep all the options available on
     the UI but keep it small and tight. Then do a few critics agent"; three critics: realism,
     code and behaviour, the face).
     a. The cable types from their manufacturers' sheets (Belden: attenuation table, DC
        resistance, impedance, velocity), six: 1505A, 1189A (copper-clad steel RG-6: its sheet's
        nominal loss from 1 MHz — the critics found 9116's a maximum and only from 5 MHz), 8240,
        83264, 8241, 1694A. Before, four types of round figures (the thin one a third of
        RG-179's loss, every velocity 0.66).
     b. The transmission-line equations (critic: the quadrature of the DC divider and the
        sheet's loss was 2–3 dB wrong at 50–100 kHz on thin runs, 1 dB at 1 MHz on 1 km): the
        series resistance at each frequency the one that gives the sheet's loss through
        γ = √((R + jωL)·jωC) (exactly invertible), L and C from Z0 and the velocity, the run
        V_load / E = Zc/(Zs + Zc)·(1 + Γl)·e^(−γℓ) / (1 − Γs·Γl·e^(−2γℓ)) with the line's own
        Zc (an RC line at low frequencies). The response minimum-phase from its magnitude (the
        folded cepstrum on 16384 points, its magnitude on a log grid of 577 points), split
        into a head at full rate (≤ 80 taps), a fine tail on 10-sample block means (as long
        as the 50-sample blocks could not follow), a coarse tail on 50-sample block means (to
        ≥ 0.57 ms), its DC exact by a correction on the last tap kept (a scale could turn the
        tail over: critic), the taps that do nothing (< 10⁻⁵ together) dropped.
     c. The travel time a fraction of a sample (all three critics: whole samples were 90° steps
        of the NTSC subcarrier; 13–20 m rang at fs/4): whole samples and a first-order
        all-pass whose phase delay at the subcarrier is the rest (½ to 1½ samples: its pole
        within ±0.41); the subcarrier's phase through the run is the line's exactly (the
        response's own phase, the echoes', the equaliser's analog one — Bode's integral —
        taken off). An all-pass, not a windowed sinc: no pre-ringing, no latency for a short
        lead.
     d. The ends: the source a studio (return loss 35 dB, the VEA-1002's > 35 dB) or a consumer
        (20 dB) back-matched output — its EMF calibrated for 1 V into 75 Ω — or a 10 Ω driver;
        the load 75 Ω, open (10 kΩ) or two 75 Ω (critic: a perfectly matched source never
        ghosted on an open loop-through). The echoes run apart when their round trip is
        3 samples or more: y = d + ρ·(G ∗ u), u = the output a round trip before through the
        fraction's all-pass, G the line's own round trip e^(−2γℓ) (minimum phase, split as the
        response: before, 16 taps rescaled ×3.6 to ×13 500 — critic); the response the run's
        times (1 − ρ·Ĝ), Ĝ the echoes as they run, so that the two together are the run's.
        Under 3 samples (a short cable's ringing over 2.4 MHz) they are folded into the
        response: an all-pass's dispersion put a 13 m run's peak 4 dB off.
     e. The equaliser in metres of the same cable (a cable-equalising DA's dial), log as the
        length; it makes up that length's loss between 75 Ω ends to 40 dB and rolls off by a
        2nd-order low-pass from 30 MHz (a studio DA: ±0.1 dB to 10 MHz, −3 dB at 30 MHz) to
        5 MHz at its limit (a long-run equaliser) — critic: an ideal inverse to Nyquist; its
        amplifier clips softly from 1.5 V to its ±2 V rails (critic: ±50 V out of an over-set
        equaliser). Noise of an equalised run: none (critic: ≥ 56 dB SNR at the 40 dB limit).
     f. The ground loop: the current (RMS, log knob, 1 mA "off") through the shield's
        resistance, divided as the signal and through the equaliser's gain (critic: added after
        it, up to 16 dB low); its waveform the mains' odd harmonics through the filters'
        capacitances, n times their 2 %, 4 %, 1.5 % (Jensen AN-004: mains THD ≈ 5 %; critic:
        the 2nd belonged to supply hum). Not added: a differential-input switch (critic) — a
        floating-shield input breaks the loop (the current at its bottom), its residue
        (VEA-1002: < 1 mV) not visible.
     g. A long cable's travel moves the H syncs microseconds late (critic: the AC coupling's
        servo clamp read the wrong window from ≈ 700 m, the black crush lifted NTSC's back
        porch from ≈ 100 m): both now key their windows from the signal's own syncs
        (`sync_shift`: the median of every 4th normal line's half-amplitude edge), as a clamp
        keyed from a sync separator — the crush's window also its own NL_LAT later (12 samples
        early before: NTSC's back porch lifted there whenever it crushed). The coax reports no
        latency: its travel is a real delay, not processing to pad to a line.
     h. In a feedback loop (critic: a physical cable made a 1-sample loop frame steps — its
        feedback a frame late): the coax runs sample by sample (`Stage::tick_begin` / `tick` /
        `tick_end`, bit for bit as `process`); the engine ticks a physical cable inside a
        1-sample loop before the node it feeds (`CabTick`), the module's device wrapper ticks
        the stage (`can_tick`; a run of 1-sample blocks too), a cable on the feedback path takes
        the loop's sample off its travel (`set_link`: the loop's delay the longer of the two).
        Such a loop runs in sequence (not in pieces).
     i. Physical cables on one output share it as through a T-piece (critic): each gets the
        source in parallel with the others' 75 Ω (two: two thirds of the level); the cable
        window says so. Their buffer reused each frame.
     j. The face (critic): Source left, Load right; "steel core" for CCS; "10 Ω", "2 × 75",
        "auto: 60 Hz"; "shield" (not "screen", a TV's); the knobs' numbers their own (Shift);
        the short names beside the long ones in `cable.rs`. The Module tab: the ends' level
        from the ends (a 10 Ω source into an open end: 100 %, not twice — and it rings), the
        equaliser judged at 5 MHz (matched within 0.5 dB, over / under by metres and dB, at its
        limit, its amplifier clipping), the echoes' size before the cable's loss and at 1 MHz,
        a comb's spacing, the buzz in mV and IRE, "not running".
     k. Older patches: the equaliser's share of the loss becomes that share of the length (0 %:
        off), and the length's and the equaliser's modulation depths (linear knobs before) the
        ones that swing as far up at full depth.
     l. Speed (`examples/coax_bench.rs`; NTSC on the 2-core Linux machine, baseline x86-64):
        a matched 30 m 2.6–3.0 ms a frame, 300 m 3.5 ms, 1 km of RG-179 4.4 ms, a mismatched
        run (echoes) 15 ms; a redesign (a modulated knob, once a frame) ≈ 1 ms more. Same
        arithmetic in every path (no per-sample division, 8-lane sums in a fixed order, the
        tails' values four at a time, block means in parallel, the histories from the frame's
        last samples only — critic: three copies of the whole frame for a pass-through).
     m. Tests: the sheets, the line's level and subcarrier, the ends' levels, the subcarrier's
        phase through 5–150 m, the step's travel, the 50 Ω comb and ghost, the quarter-wave
        ringing on both sides of the fold, long thin runs and long mismatched runs against the
        line equations from 15 kHz to 5 MHz, the equaliser (matched, over, studio flat, the
        long-run roll-off, the clip), the hum (its level, the equaliser's gain, its harmonics),
        tick = process bit for bit through a setting's change, the T-piece and the loop's
        sample, Bode's phase, the clamp and the crush on a late signal, a loop through a
        physical cable and through the module settling in its first frame, the face, the
        Module tab's ends, the migration. Tested on Linux only; not run on the owner's
        machine.
352. (v0.8.136) Every log the program writes goes into a `logs` folder beside it (owner: "The log
     files should all go into a log folder and not the main hierarchy where the binaries are"):
     the crash logs, the frame log, the hiccup dumps, the performance logs and the RF log
     (`hiccup::log_dir`: `<program folder>/logs`, made when first needed; the program's own folder
     if it cannot be made; `RF_LOG` still names another file). The texts that said "next to the
     program" say where now. The install moved the old logs into it.
353. (v0.8.136) Archived (owner: "Archive/remove AC Coupling/tilt module / ... Mains hum /ground
     loop module / ... Group delay module / ... Amplifier nonlinearity module"): `ac_coupling`,
     `hum`, `group_delay`, `nonlinear` join `ARCHIVED` — gone from the browser and the add menu;
     their stages stay, so patches that use them load and run as before (the camera's way,
     v0.8.116).
354. (v0.8.136) The SDR's face holds the band's degradation (owner: "add a row of knobs and add
     knobs there and in the space to the right of the existing 3 knobs ... only knobs related to
     the signal field degradation ... basically all the knobs under the "Band" section ... and
     then mark that module as mastered for now"): the sixteen Band settings join
     `SDR_FACE_KEYS` (always on the face, whatever a saved patch pinned) after *Band start* and
     the two offsets, in the inspector's order; the SDR's knobs follow that list (pinned ones
     after it) and fill its width (10 a row at the Medium display: the first row the three and
     seven Band knobs, the second the other nine; 7 Small, 14 Large). Captions that fit a cell
     (the full names on hover); "off" / "none" where the band has none of it (the DC spike at
     −140 dBFS, the I/Q image at its −139 dB switch, no impulses / echo / flutter / fading, no
     spurs), the ADC in bits. Marked mastered.
355. (v0.8.136) The RF field (owner: "these lines connecting RX to TX, make these a debug option,
     I don't wanna see it on by default" — "BAND IN doesn't seem to work unless I boost it 50DB
     with the amplified settings. is this normal? if so, leave it be. If not, correct it. And
     then mark that module mastered"):
     a. The paths to the selected probe (lines, delays, levels) are `dbg_paths`, *Debug: paths to
        the selected probe*, in a Debug group, off. A new key: patches saved with the old
        default-on `show_paths` open without them. Their level labels say dB (re the cable) for
        a band feed, dBm for a modulator (they said dBm for both).
     b. Band in: normal, left as it is. A band cable carries its sender's real power: an SDR's
        Band out puts a 0 dBFS transmitter out at −10 dBm, its default −20 dBFS transmitter at
        −30 dBm; a TX on a band feed radiates that × its Amplifier (0 dB by default: the
        exciter straight into the antenna). The built-in modulators are a 100 mW (+20 dBm) TX at
        full level: 50 dB more — the owner's +50 dB. Measured (tests
        `rf_band_feed_radiates_its_cable_power_times_the_amplifier`,
        `rf_field_band_feed_from_an_sdr`): a +20 dBm modulator and a −30 dBm cable 50.00 dB apart
        at the probe, level with a +50 dB amplifier; an SDR's Band out through a band-fed TX and a
        probe into another SDR within 0.01 dB of Friis. At 0 dB the carrier reaches the probe
        100 m away at about −80 dBm: under the receiving SDR's own −55 dBFS noise floor (−65 dBm
        at its −10 dBm full scale), so it did look dead.
     c. What made it look broken besides: the probe's chip summed the modulators' carriers only —
        a probe reached by band-fed TXs alone read "no TX signal". It now adds *band*: the mean
        power the band-fed TXs bring, each cable's spectrum (the module measures it: 32
        Hann-windowed 512-point FFTs a frame on the overlay's grid, scaled to the frame's mean
        power, smoothed over ~3 frames) through each pair's |H(f)|² (`vals::BAND_DBM`,
        `vals::BAND_SPEC`); a band-fed TX's inspector shows its cable's power and what it
        radiates ("Band in 1: −30.0 dBm; radiated −30.0 dBm"; silent; unpatched). A cable in the
        module's own band is read even with no probe patched (it is not brought into the band
        then).
     d. Marked mastered.
356. (v0.8.136) The RF link remastered (owner: "master the RF Link module (not RF field. RF LINK)
     like we have done previously, so UI, tight condensed but with all the options and then see
     what features need worked on/improvement and then critics agents and then correct and then
     mark it mastered"). Four critics (code, channel, transmitter, receiver) found 57 things
     (numbered as in the report); every one is done:
     a. Code. (1) The PLL: driven by the current block's error, a lock indicator (0.35 / 0.7),
        a frequency aid while it hunts (the carrier's frequency from each block's half-sums:
        ±fs/8), the VCO clamped to ±2 MHz, its block sums turned back by the frame's start
        frequency (no sinc loss far off tune): it locks from −0.3 to +1 MHz from rest (±0.28
        MHz before) and again after an outage (`pll_run`; tests `pll_pulls_in`,
        `pll_relocks_after_an_outage`). (2) The tuner's oscillators phase-continuous
        (`chan::PhaseAcc`; the frequency cache keyed on the frequency alone is gone). (3) A turned
        IF coil filters the kept white spectrum again (no new planners, draws, allocations).
        (4) The supply ripple a value every 64 samples (the LO, the IF gain, the video stage).
        (5) The partial last block advances the NCO by its length (`pll_reference_continues_
        across_frames`). (6) The noise table's seams in the sync tip (`snow_is_even_across_the_
        picture`). (7) The programme's audio stretched to the video clock's count (no panic on
        odd blocks: `odd_audio_blocks`). (8) The clean path's comb is the two filters convolved
        (`clean_path_is_the_channel_path`). (9) Detuned coils take the channel path. (10) The
        audio latency 50 µs (1 ms). (11) The video amplifier runs per line in parallel. (12) The
        receiver's sound skipped when nothing takes it (`Stage::set_sound_wanted`, the wrapper's
        `SOUND_HINT`). (13) The allocations: the decimator's straddle buffers only where needed,
        `StreamFir`'s reversed taps made once, the NICAM samples' scratch, one FFT planner for
        the convolutions. (14) Tests: `rf/tests_rx.rs` (17: the loop, the delay on every detector and path, bit-identical on 1 and 4 threads, every setting at both ends on every standard, the sound systems through the link, …), `rf/chan.rs`'s two, the face's two.
     b. Channel. (15) The co-channel station's picture from the "Other station in" jack (else
        ours, its timing drifting `co_sync_ppm`), its carrier precision- or non-precision-offset
        (±500 Hz, wandering). (16) Impulse noise in clusters, or one engine's firing
        (`impulse_src`). (17) The noise inverter (`noise_inv`, on: the detected carrier past 143 %
        of the sync tip → blanking, L's white spots past 110 % → mid grey; a comparator with a
        70 ns hold; `noise_inverter_takes_the_impulses`). (18) Echoes at fractional delays by a
        windowed sinc (`chan::frac_taps`), their levels in dB (above 0: a leading ghost). (19)
        The aircraft (`chan::Flyover`: delay, Doppler and level from the geometry, one every
        `flutter_every`). (20) The tuner's overload: cross-modulation and the wanted's
        compression above `xmod_dbuv` (antenna level, at the RF AGC's take-over). (21) The
        co-channel offset per standard. (22) The 7 MHz systems' UHF raster. (23) as 15. (24) The
        front end: the antenna level (dBµV) over the thermal noise (1.0 dBµV in 4.2 MHz) and the
        noise figure (TDA5736: 8 dB), held from the delayed RF AGC's take-over
        (`front_end_cnr`); slow log-normal fading. (25) An interfering carrier (CW, AM or FM with
        the programme's sound). (26) as 18. (27) The lower adjacent sound carries the programme
        (and A2's carrier 2). (28) The settings in dB with "off" at their bottoms, their labels.
     c. Transmitter. (29) NICAM at −27 dB on D/K and L, the vision cut to 5.1 MHz with it. (30)
        PAL-I's 76 % blanking, 20 % white. (31) SECAM-L's 5 % residual carrier. (32) The input
        clamp, the white clipper, the power amplifier's soft saturation. (33) FM limited to 100 %
        deviation, a 15 kHz low-pass after the limiter. (34) BTSC's band-limiting (OET-60:
        15 kHz before, the steep low-pass after the clip). (35) dbx-TV with its published
        networks; SAP dbx-companded, 10 kHz. (36) The group-delay pre-correction (FCC
        73.687(a)(3), BT.470). (37) The sound levels per standard (B/G −13 dB, the rest −10).
        (38) A2 / NICAM frequencies by system, Korea's (L − R)/2, SECAM-D/K's auto NICAM, none on
        PAL-N. (39) EIAJ (Japan). (40) ICPM ±, the amplifier's differential gain (`tx_dg`).
        (41) NICAM per EN 300 163 (phase steps, the range code's parity, the RX's majority vote).
        (42) One pre-emphasis for every channel. (43) PAL-I's sound at 5.9996 MHz. (44) The
        controls (dB, %, signs) and the system on air in the Module tab. (45) Dual sound (A2's
        274.1 Hz ident, NICAM's dual mono, EIAJ's mode): A on both sides, B on "SAP / 2nd".
     d. Receiver. (46) The IF's video-side roll-off per system from intercarrier SAW sheets
        (M1967M, G1975M, K6264K). (47) The AFT (`aft`, on: 95 % of the offset out, 0.3 s,
        ±1.2 MHz; `aft_pulls_the_tuning_in`). (48) Positive modulation's peak AGC at the normal
        release while black reads 1 dB low (`positive_agc_recovers_fast`). (49) The release slews
        the gain in dB (`agc_rel50_ms`: the time for 50 dB); the keyed AGC its own time constant.
        (50) The keyed gain from each line's key window end (`keyed_agc_steps_in_the_blanking`).
        (51) The quasi-synchronous detector (the limited IF through one tuned circuit, Q 65 at the
        vision IF, limited: `quasi_sync_detector`); the reference coil (`ref_coil_khz`) is its
        tank and the AFT's zero. (52) The PLL at ωn 18 kHz (B_L 60 kHz, the TDA9800's), the CATV
        set-top's too (its intercarrier model's −3 dB at 37.1 kHz; its whine test's envelope /
        PLL margin now "no less": the loop follows the line rate nearly whole). (53) Quasi-split
        sound for FM (`sound_if`): the IF mixed with the QSS mixer's own carrier from a narrow
        loop (ωn 2 kHz: the line-rate quadrature out, as a flat sound SAW leaves it; the tuner's
        ripple followed — `quasi_split_sound_leaves_the_whine_out`). (54) The coils as a
        stagger-tuned quadruple's widths. (55) The tuner's warm-up drift. (56) The detector's
        differential gain (`rx_dg`, before the trap: the 920 kHz beat forms) and the IF's
        differential phase (`rx_dp`, at the AGC's level). (57) The FM discriminator's whole ±π.
     e. Found while testing the sound through the whole link (`stereo_through_the_link`):
        BTSC's pilot loop ran on the bare composite through a ±0.25 clamp: a loud L − R against
        the picture's line-rate buzz rectified in it — a programme-dependent phase error that put
        the L − R into quadrature (−1.4 dB and 14 dB separation at 3 kHz) and the noise detector
        read that as noise (mono at perfect C/N with loud 1.5–6 kHz stereo). The pilot is
        band-passed first (two resonators at fH, Q 8), the noise detector takes the part of the
        quadrature that follows the in-phase L − R out: 29–31 dB from 400 Hz to 8 kHz (sets: 25–35),
        the blend still mono at C/N 20 dB, a third at 30, full at 40. EIAJ's main channel now
        passes the sub channel's 16 kHz low-pass too (it came 26 µs late: 11 dB at 3 kHz; now
        38–80 dB). A2: 64 dB; NICAM: no errors, its 0.5 s unmute hold.
     f. The face (`src/rflink_face.rs`): all 69 settings, 533 × 532 px, no sections — eighteen
        lines in threes (the sound system, its programme, SAP; the clamp, the pre-correction, the
        raster; the co-channel carriers, the carrier's modulation, the impulses' source; the AFT,
        the detector, the noise inverter; the AGC, the sound IF, the trap; the decoder, the
        mains, the rectifier) and six rows of nine knobs along the signal (transmitter and front
        end; echoes; the channel's frequency, aircraft, fading, impulses; the other stations,
        the carrier, the overload; the receiver; its tired parts). Settings with nothing to act
        on are dimmed. The Module tab: what goes on the air, the channel, the interference, the
        receiver (tuning, detector lock, the noise inverter's catch, AGC, the coils, the sound
        decoder), from the live values (`rf::live`).
     g. The patches before 0.8.136 (`preset::migrate_rf`, keyed on `snd_rel_db`'s absence): the
        levels re the standard's (the old defaults are it), the AM depth in %, the amplitudes in
        dB, the C/N as the antenna level (+ 9 dB), the release's 50 dB time (× 5.76), the mains
        after Auto; what the old link lacked stays off (AFT, noise inverter, clamp, clipper,
        overload, the carriers' wander). Their cables and depths keep (`RENAMED`); an old cable
        into an audio jack by index moves past the new "Other station in".
     h. `set_salt` re-seeds the random sources and goes on (it rebuilt the link: a TODO item).
     i. Marked mastered.
357. (v0.8.137) The Oscilloscope's trace is one continuous line at every size (owner: "Oscilloscope
     when on small or medium mode shows dots instead of lines. fix."). With more samples than 1.5
     per point of width — one 910-sample NTSC line on Small (300) or Medium (420), not on Large —
     the trace was drawn as a separate 0.8-wide stroke per column spanning only that column's
     min…max: on flat stretches a half-point stub, so the trace fell apart into dots. Now one
     polyline: every sample a point while there are at most two per screen pixel; more are
     decimated to one column per physical pixel, each giving its lowest and highest sample in
     their time order (peaks and steep edges stay, no gaps).
358. (v0.8.137) The Sync / ramp generator and the Sync splitter give sync a TV locks to (owner:
     "Please go over the sync/ramp generator and sync splitter modules it doesn't seem to be
     working as intended. Like if I combine their H and V sync in a blender and then blend that
     with a circle from the shapes module it's never well V or H synced at all").
     a. The cause: their H sync and V sync are gates rising from 0 to +1 V (as a video synth's
        sync generator gives them for triggering — LZX's Cadet I: "positive-going pulse, 0-1V
        DC" — and the patch's gate convention: the Oscillator's sync inputs, S&H, ADSR rise
        through +0.5 V). Blended into a picture they go up toward white; a TV slices its sync
        below black, so it found none (H lock 0, the picture slanted). Their timing was right:
        the same blend with the pulses inverted locked at once (H lock 1.00, V locked). A real
        set does the same with positive pulses; real sync generators' sync outputs fall below
        black (a studio generator's composite sync is negative-going: Horita CSG-50, −4 V; a
        sync chip's outputs are active low: LM1881, 74ACT715).
     b. The Sync / ramp generator's new output Comp. sync (appended, so old cables keep their
        outputs): the composite sync a sync generator gives for a picture, at video level — 0 V
        blanking, the tips at the standard's sync level (−40 IRE, −286 mV, for 525; −300 mV for
        625), H, equalising and broad pulses with serrations, the standard's raised-cosine edges
        (`syncsep::csync_table`: the Encoder's own pulse templates; test
        `composite_sync_is_the_encoders`: within 2 mV of the Encoder's blanking). Blended 50 / 50
        with a circle, a TV locks and shows the circle in the middle (test
        `syncgen_sync_makes_a_generated_picture_lockable`).
     c. "H / V sync" on both modules: Gates (0 / +1 V) (default: the trigger use and old patches
        unchanged) or Sync pulses (below black): 0 V down to the standard's sync level, as a
        studio generator's negative-going pulse outputs at the level of video sync. The owner's
        patch with them — H and V blended 50 / 50, that 50 / 50 with the circle — locks a TV
        (same test), the circle in the middle. They carry no equalising pulses or serrations:
        Comp. sync is the proper one (a combined H + V sync is the "simple composite sync" old
        monitors took).
     d. The generator's H sync, V sync and burst gate come from its composite sync sliced at
        half depth: H at 0H, as an ideal separator gives it. Before they came from the raster's
        sync gate — a window 2 × the rise time wider than the pulses — 0.28 µs early: as sync, the
        picture 4 pixels right.
     e. The Sync splitter slices as an LM1881 (TI SNLS384G): the input AC-coupled into a sync-tip
        clamp (0.1 µF; charged up to 0.8 mA below the clamp level, discharged by 11 µA), sliced
        70 mV above the tips (typ. 55–85; knob "Above tips") whatever the signal's DC level
        and size — 0.5–2 V p-p, so a composite halved by a 50 / 50 blend (tips at −143 mV) still
        splits. The old fixed −0.15 V level found nothing in it, and took all of a signal sitting
        below −0.15 V for sync; it stays as "Slicing: Fixed level" (`thr`). Old patches with the
        level moved off −0.15 V keep it, unfiltered (`preset::migrate_sync_split`: chosen on
        purpose, to slice picture content say); the rest take the clamp. Tests
        `tip_clamp_slices_any_size_and_level` (×0.5, ×2, +0.5 V, ×0.5 −0.3 V; the fixed level
        fails the halved and the shifted), `sync_splitter_works_after_a_blend`. Its face (the
        I/O shelf's first four): Slicing, Above tips, H / V sync, Input filter; the fixed level in
        the inspector.
     f. "Input filter (500 kHz)" (default on): the datasheet's 620 Ω / 510 pF low-pass before the
        separator (the subcarrier −18 dB), so saturated chroma dipping toward the tips is not
        taken for sync. It delays the separator's H sync by ~0.33 µs (the chip's, as on the
        bench). The split itself (Sync, No sync, Sync gate) is taken from the unfiltered input
        with the clamp's level: Sync + No sync is still the input, and the Sync output's leading
        edge is not delayed.
     g. Regression: only the six `sync_split_*` patches changed. NTSC: 66.8 dB (the slicing
        level's few ns). PAL and SECAM: 17 dB — the old fixed level took the red and blue bars'
        chroma dips for sync (green H-sync garbage over the bars, holes in No sync); the clamp
        and filter leave them as picture.
     h. Speed: the clamp's capacitor is kept as its voltage at the last charge and the samples
        since (`c0 − leak · since`), so no sample waits on the one before (a chain `c −= leak`
        plus the filter's cost ~5 ns a sample); the filter settles 10⁻¹⁸ V above its input
        instead of decaying into subnormal floats (which made it 25× slower). The splitter
        costs ~4 ms per NTSC frame here with its separator patched (1.8 before: its split ran in
        parallel; the clamp cannot), on 2 threads.
359. (v0.8.138) Display → Field presentation defaults to Whole fields (owner: "Field representation
     should be Whole Fields by default"; before, Auto). Presets that do not name it load Whole
     fields (entry 122's "presets without it load Auto" no longer holds); presets that saved Auto
     keep it.
360. (v0.8.138) The module browser has two tabs, Digital and Analog, instead of the RGB badges (owner:
     "remove the RGB logo beside all RGB modules and instead we will make two tabs … Digital TAB
     will have all modules that have a digital output. regardless of if the input is analog or
     digital. Same concept for the analog section … Current sections logic should be kept").
     `modules::domains`: by what comes out — the picture side's R, G, B and its keys and masks
     (`rgb_io` out) digital, everything else analog; both when both (Source: picture and sound;
     Standards converter: picture and composite); a module without outputs by its input. Each tab
     shows the sections it has modules in. `rgb_io` gained the pixel sort (a frame-store effect on
     R, G, B, missing from the list) and the CRTX camera's picture (R, G, B into an Encoder). Test
     `browser_tabs_by_output`. The right-click Add menu stays one list by section.
361. (v0.8.138) Color generator (subcarrier) (owner: "an analog Color generator. What it generates is
     basically the frequency/phase a specific color should have. (The module should have a HUE
     rectangle to chose Hue and tone of the output color). Maybe a phase knob in the module that is
     modulable? X, Y of the hue table should be modulable knobs too").
     a. The Encoder's arithmetic for one colour, per sample, locked to the house subcarrier: NTSC
        I / Q onto U / V, PAL with its V switch, SECAM's line-alternate FM with pre-emphasis,
        phase sequence and anti-bell; the burst; the colour's luminance. Within 0.1 mV of the
        Encoder's picture of a field of that colour in every system (found 0.2 µV; SECAM's
        saturated red 38 µV). Not the Encoder's colour low-pass: a field of one colour has
        nothing to pass, and a colour modulated at video rate changes as fast as its modulation
        (a colour generator's oscillator is not a band-limited encoder).
     b. The field: hue across, white → full colour → black down — the Colorizers' field, so both
        pick colours alike. X (hue) and Y (tone) are knobs (0…1, modulable); the mouse on the
        field sets them.
     c. Phase (±180°, modulable): the colour's subcarrier shifted against the burst — a phase
        shifter on a real generator's output. NTSC: the hue turns by it; PAL: both lines' shift
        is cancelled by the delay line into saturation × cos (as PAL is built to); SECAM: a steady
        shift is nothing to FM. Test `colour_generator_decodes_to_its_colour` (the picked colour
        decoded within 0.03; NTSC +60° → hue +60° ± 4°; PAL hue ± 3°, saturation 0.5 ± 0.06;
        SECAM unchanged).
     d. Three outputs: Chroma (blanked to the picture, as the Encoder's), Burst (separate: several
        generators share one burst; NTSC / PAL only on the burst lines; SECAM's carrier before
        the picture), Luma (black level included). Mixed with the Sync / ramp generator's
        Comp. sync they are an Encoder's colour field; a colour TV needs the burst to decode.
     e. Speed (2 threads here, a frame): NTSC ~6 ms, PAL ~9; SECAM ~22 stepped along every line,
        ~8 with the knobs held — each kind of line's carrier made once and indexed (`secam_held`;
        the same values: `secam_held_lines_are_the_stepped_ones`).
362. (v0.8.139) New modules, not yet placed (owner: "Let's do 1, 2, 3, 4, 5, 7 (but let us shift
     frequency by much more than a few hz only), 9, 11, 12 (For 2 wouldn't be better to just add
     hystersis to the math module? if not then go ahead with this module) For each of these modules
     you will spawn after they are done: 1 general critics agent and 1 optimisation critics agent
     and you will then make the corrections where they make sense. Then you will put all these
     modules under a section called "New, unclassified" and I will then decide which ones we keep
     later."). The list: 1 slew limiter, 2 comparator with hysteresis, 3 differentiator /
     integrator, 4 PLL, 5 divider / logic, 7 frequency shifter, 9 chroma demodulator, 11
     sequential switch, 12 CCD / BBD delay line.
     a. Item 2 is Math's hysteresis (Math already has the A > B gate output and the A > B / A < B
        operations): a module of its own would repeat them (363).
     b. `Category::New` ("New, unclassified", grey, after Motion); all eight are analog-output
        modules: the Analog tab (`domains`).
     c. Each module (and Math's hysteresis) had a general critic and an optimisation critic (Opus
        agents, static review with their own simulations); their findings were applied where they
        held (364–371 say which and why not, where not). Every module's block path gives its
        sample path's values bit for bit (tested per module).
     d. Speed here (this container's 2 vCPUs, the fastdev build; Source → Encoder → module, a
        frame, NTSC / PAL / SECAM): Slew 4–6 ms, Differentiator / integrator 2–3, Divider / logic
        2–3, Sequential switch 1–2, PLL 14–20, Frequency shifter 18–29, Chroma demodulator
        17–23, CCD 9–14 (noisy ±20 %; the Zen 4 release build is several times faster).
363. (v0.8.139) Math hysteresis (`hyst`, appended: index 6, default 0 — old patches unchanged, the
     regression patches identical). The A > B gate high when gain A·A rises above B + h/2, low
     below B − h/2, held between (a comparator with a hysteresis pin, as the MAX921: thresholds
     symmetric about B); the A > B operation is the gate, A < B its inverse. Off (h = 0) nothing
     is kept from sample to sample (the plain comparator); at the first sample with h > 0 after one
     without, the gate starts from that sample's A > B. Critics: `pure()` must not call a kernel
     stateless when the knob is 0 but modulated — the engine now tells each module of a 1-sample
     loop its modulated knobs before asking for copies (`Module::tick_modded` → `Kernel`; Math is
     stateful when the knob or its modulation can make h > 0, and a frame with neither resets its
     state, so a frame run in pieces leaves nothing stale; test
     `math_hysteresis_loop_matches_the_sequential_run`: in pieces when pure, in sequence when
     modulated, both bit-identical to the sequential run); `reset` clears it; the Schmitt update
     without data-dependent branches (a noisy input near B mispredicted them); the loops hoist the
     operation and B's patching. Test `math_hysteresis` (switch points exact, A < B the inverse,
     block = sample over blocks with h switched 0 / 0.1 / 0 / 0.2, h = 0 every operation `at`'s).
364. (v0.8.139) Slew limiter. Rise / Fall set apart (Befaco Rampage; the A-170's lower section),
     Linear: seconds per volt (a constant-current charge: the inverse of a slew rate); Exponential:
     RC time constant. Critics applied: the state in f64 (in f32 a slow setting's step fell under
     the output's last bit: τ 0.1 s stopped 6 % short, 1 s / V never passed 1 V on PAL); a step the
     rate allows lands on the input exactly (y + (x − y) ≠ x left an opposite gate for a sample);
     Rising / Falling from slope comparators (input more than 1 mV above / below the output), as
     the Rampage; ±4 V rails; NaN holds the output, ±∞ goes to a rail, a non-finite state restarts
     at `begin`; range 0.1 µs – 10 s (below, a sample moves a volt or more: dead travel), default
     0.3 µs (the burst passes); each coefficient remade only for its own knob; gates skipped when
     unpatched (`outputs_used`). Not done: splitting the frame's serial chain into speculative
     pieces (exact by catch-up, ~2×; the module is a few ns a sample already).
365. (v0.8.139) Differentiator / integrator, as op-amp circuits (critics: the first version
     clamped only the output). d/dt: the input capacitor's voltage is the state (dv/dt = (x − v)/τs
     with τs = 1 / 2π·bandwidth), the output τd × the charge moved per sample (a pulse's area is
     τd × the step at any setting); past a rail the virtual ground is lost: the output holds the
     rail while the capacitor charges through Rs + Rf toward x ± rail (1 V into 10 µs: 2.2 µs at
     the rail, area 9 µV·s, as the circuit). ∫: exact for a held input (leak e^(−dt/τL), input
     (τL/τi)(1 − e^(−dt/τL)): the DC gain τL / τi at any rate — the old rectangle was 18 % off at
     200 ns); at a rail the inverting input leaves 0 and the capacitor goes on charging (windup:
     +1 V into 10 µs then −1 V leaves the rail τ·ln 2 later); f64 states (f32 stalled: ∫ time 1 s
     stuck at 1 V); NaN restarts at `begin`; the bandwidth knob no longer clamped at 0.45 fs (the
     exponential form is stable at any value); keys per coefficient; leak range to 100 s
     (default: no visible leak); an unpatched output's chain is skipped (∫ only where the reset
     clears it before it is read). Not done: 8 lines at once in SIMD for ∫ alone (line-parallel
     needs the outputs known when the split is decided).
366. (v0.8.139) Divider / logic, rebuilt on the critics' findings: real ÷ N (Square: high for the
     last ⌈N/2⌉ of N clocks — N = 2, 4, 8 are a binary counter's outputs; Pulse: the decoded count
     0, one whole clock period in N, as a CD4017's Q0; N = 1 the clock); level resets (held at 0
     while high, clocks ignored, as a counter's master reset); Reset A / Reset B and Clock B
     normalled to A's (one shared reset could not hold bars per line and stripes per field);
     Schmitt inputs ±0.05 V (a noisy ramp counted 3 edges); unpatched inputs never edge, the first
     sample takes the states without an edge; named after what it models (74HC161-type: rising
     edge, fast). Block path: the state machine runs only where an input crosses its band, the
     outputs are filled between (the critic measured ~7×); the paths bit-identical (test).
367. (v0.8.139) Sequential switch (A-151). Reset over a clock edge in the same sample (a CMOS
     counter's clear wins); fewer steps than the position: back to step 1 (an end-of-count reset,
     not a clamp onto step n); Schmitt inputs; no edge at the first sample; a Common input feeds
     Out 1–4 (the A-151's O/I in 1 → 4 use; In 1 was used before); Step a fixed voltage per
     position (0, ⅓, ⅔, 1 V — it moved with Steps); Down, Pendulum and Step said to be beyond the
     A-151 (which steps up only). Block path: runs between clock / reset edges as copies and fills.
     Sync protection (engine, both paths): each output keeps the sync of the input with its own
     key, else the main input's — the bypass rule; it took the input at the same index (a Sequential
     switch's Out 1 got In 2, a Math's A > B got B). The regression patches are unchanged.
368. (v0.8.139) Phase-locked loop (CD4046-type), rebuilt on the critics' findings. The chip's loop
     network (R1, R2, C): the capacitor charged toward ±1 while the detector drives it, the control
     R2's share above it; PC1 drives always (type 1: locked at 90° only at the centre, the VCO at
     the centre without input), PC2 floats between pulses (type 2: locked at 0°, the VCO at its
     lowest without input) — the old PI loop with an integrator under PC1 locked nowhere above
     centre on H sync and clipped its proportional kick (damping 0.36 for 0.7). τ1 + τ2 = K / ωn²,
     τ2 = 2ζ/ωn (PC2) or 2ζ/ωn − 1/K (PC1), R1 ≥ 0. Edges between samples: the input's crossing
     interpolated, the VCO's from its phase; the detector's output weighted by the time in each
     state; the outputs the average of each sample interval (at H sync × 8: exactly 8 cycles a
     line, the divided edge on the input's within 0.05 sample — before, 1-sample crawl on a third
     of the lines at N = 64). Lock: the divided phase's steadiness at the input's edges, reset
     after two periods without an edge, the capacitor inside the range. Lowering N wraps the
     count. Test `pll`.
369. (v0.8.139) Frequency shifter (owner: "shift frequency by much more than a few hz only"):
     0.1 Hz – 8 MHz (clamped at 0.45 fs) plus Fine ±5 kHz (linear, through zero, as Bode's linear
     mode: a negative total swaps Up and Down). The 90° network: 2 × 10 first-order all-pass
     sections, poles optimised for 10⁵ : 1 (±0.77°, 43.5 dB) laid up to 0.45 fs in the bilinear
     transform's frequency (low edge ~290 / 360 Hz). Critics applied: f64 sections (an f32
     coefficient for the lowest poles is % off); the input AC-coupled at 5 Hz (DC became a carrier
     at the shift, √2 its level); each output's band limit (4th-order, at 0.45 fs less its upward
     shift, at least 0.02 fs — the f32 biquads went unstable below ~5 kHz and NaN stuck), always
     running (no bypass glitch), remade at 0.5 % steps; a non-finite output restarts it; the
     description says what it does to video (the network smears the waveform, sync included; a
     TV's colour loop follows a few hundred Hz). The block path pipelined: at step m section k
     takes sample m − k, the twenty sections of a step independent (the serial chain was ~half a
     core); the zeroing of tiny states every 4096 samples at each section's own sample (the same
     values as the serial path; test). Not done: an 11th section pair for the field rate (25 dB at
     60 Hz stays: said in the description); Up and Down are not a matched pair once a band limit
     acts (each output has its own).
370. (v0.8.139) Chroma demodulator. Critics applied: the luma trap a 4th-order band-stop ± Luma trap
     (the TV's design; it was the complement of the band-pass) and a luma delay line set by a
     12.5T pulse sent as colour and as luma (the chroma / luma delay test: peaks within half a
     sample; colour was 0.7 µs late); the band-pass Q corrected for the bilinear narrowing (it was
     0.63 of the knob); the hue turned as the TV's (+Hue); the loop's pull range limiting the
     phase kick too (it held +600 Hz with 500 Hz pull); the killer over ~8 ms (rainbow bands came
     through); a line without burst gives the loop no reading (PAL got a false ±45° kick); no gate
     for 1.5 lines counts as a line without burst (the killer froze); non-finite input → 0; SECAM:
     the rest carrier read from 1.5 µs into the gate (the bell builds up in 1.2 µs), lines without
     the carrier (the field blanking) do not count, ~2 ms of lines; Killer up to 0.5. Speed: the
     knobs' filters and hue once per block, ACC's gain once per line, the luma path and SECAM's
     limited carrier skipped when unpatched, SECAM's atan2 replaced by its series (within 3·10⁻⁷
     rad inside the band). Tests: NTSC / PAL decode within 0.1 %, PAL-D cancels a 20° error into
     cos 20°, SECAM, the luma alignment, killer / crystal / gate input / NaN. Through the Encoder
     (simtest, 75 % bars, lines 100–101, the bars' plateaus): NTSC within 1.4 mV, PAL 0.3 mV,
     SECAM 21 mV (its large colour steps settle slowly: the Encoder clamps the pre-emphasised
     deviation, as the standard does); colour on from the first picture line in all three (lines
     24, 25, 30, 337, 338, 343 checked).
371. (v0.8.139) CCD / BBD delay line, on the critics' findings: clock edges between samples (the
     input interpolated at the edge, the output's step averaged into its sample: grid spurs −17 →
     −42 dBc); fixed anti-alias / reconstruction filters from the clock knob (a real line's;
     tracking the modulated clock was neither real nor cheap, and ringed); f64 sections (f32 lost
     DC at a 1 kHz clock); tiny states zeroed at each clock (silence made subnormals: 10–200×
     slower); the clock feedthrough as its fundamental, only below half the rate (the square's
     harmonics folded into the picture); charge-transfer loss as M one-poles in series (a compact
     smear, as exp(−Nε(1 − z⁻¹))); one buffer whose read tap moves with the stages (no silence, no
     allocation); noise seeded per instance (`Kernel::set_salt`) and scaled √((2200 + N)/3200)
     (V3207 / V3205); the input stage's even-order term (0.5 % THD at 0.78 V rms, MN3007) and a
     ±3 V clip; clock range 1 kHz – 17.7 MHz (below the rate; a CCD 1H line at 4fsc fits),
     default 512 stages at 4 MHz (64 µs); the description's parts and numbers corrected.
372. (v0.8.139) Knob value text: times below 10 ms in ms / µs / ns, voltages below 10 mV in mV,
     plain numbers below 0.001 in powers of ten, whole-number knobs without decimals (they all read
     0.00 or 4.00 before). Labels shortened to fit the faces (Loop BW, Chroma BW, Output BW, Killer,
     Crystal, CTI, Feedthrough, d/dt BW, Threshold).
373. (v0.8.140) The v0.8.139 modules placed (owner: "You can classify all those modules under
     their respective section. They are okay."): Slew limiter, Differentiator / integrator,
     Divider / logic, Frequency shifter → Processors; Sequential switch → Mixers; Phase-locked
     loop → Generators (it makes a clock locked to its input); Chroma demodulator → I/O (beside
     the Decoder: a receiver's chroma section); CCD / BBD delay line → Time (beside Delay). Their
     ids, parameters and ports are unchanged (presets load as before). The add menu now leaves out
     a section with no modules, as the browser always did. This version's new modules go to "New,
     unclassified" for the owner to place, as the last ones did.
374. (v0.8.140) Audio effects for every signal (owner: "make these modules that will take all
     inputs (so composite-svideo-audio etc..): Reverb Flanger Chorus Phaser Echo So we can apply
     these cool sound effects but to video waveform .. but also audio"): five modules, each with
     In 1–3 / Out 1–3 (one copy of the effect per wire, the same knobs and LFO: S-Video's Y and C,
     a component triple, stay aligned) and the programme audio of In 1 through it too (stereo where
     the unit is: the plate's two outputs, the Juno's opposite sweeps). Frame-only (the sound is
     altered); every knob has a jack, read per sample. Time base of the wires: "As audio
     (databend)" (default: the samples taken as audio at 8–96 kHz, 44.1 kHz default, as an audio
     editor applies an effect to raw picture data — the effect lands within the picture) or "Real
     time" (the effect's seconds as seconds of picture: across lines and frames). The sound is
     always real time.
375. (v0.8.140) The units, researched first: the plate is Dattorro's ("Effect Design Part 1",
     JAES 1997: Table 1's defaults, Table 2's taps, the figure's lengths at 29 761 Hz as published
     implementations give them, decay diffusion 2 = decay + 0.15 within 0.25…0.5, all-pass
     interpolation of the modulated delays, quadrature LFO); the chorus the Roland Juno-60's
     (I 0.513 Hz and II 0.863 Hz triangle, I + II 9.75 Hz sine — an analysis page confirms ≈0.5 /
     ≈0.83 / ≈9 Hz and dry 1.0 + wet 0.83; the delay ranges 1.66–5.35 and 3.3–3.7 ms are the
     commonly cited figures, not checked against a service manual); the BBD band limit the Boss
     CE-2's (two poles each side at 6.6 / 6.9 kHz, Electrosmash); the phaser the MXR Phase 90's
     (four stages, 47 nF, 24 kΩ ‖ JFET: 141 Hz with the JFET off; notches at fc·tan 22.5° and
     fc·tan 67.5° — Electrosmash's 58 / 340 Hz example; 50 / 50 mix; the Block logo's R28 feedback);
     the flanger the MXR M-117R's controls (its delay range is not published: Manual 0.1–10 ms and
     a sweep up to 10 : 1 chosen); the echo the Roland RE-201's (head delays 69–177, 131–337,
     189–489 ms from Universal Audio's RE-201 manual: heads at 1, 1.90, 2.75 × head 1; the mode
     selector's head sets from the BOSS RE-20 / RE-202 documents; its spring reverb positions
     given as their head sets without the spring) and the Boss DD-3's range (12.5–800 ms).
     Unpublished parts chosen and said so: the tape echo's wow / flutter (0.3 % at 0.5 Hz, 0.1 %
     at 7.5 Hz, 0.2 % drift at full), bandwidth (8 kHz at the fastest speed, ∝ speed), tone
     shelves (150 Hz, 3 kHz), saturation curve (soft clip).
376. (v0.8.140) DC in the effects: the wet paths pass DC (a picture's levels are DC), except the
     recirculating ones that would pile it up — the flanger's regeneration (a BBD's coupling) and
     the echo's record path (tape records no DC; the digital delay likewise, as the DD-3's analog
     I/O) are AC coupled. The plate's tank passes DC as the paper's does (its decay bounds it).
377. (v0.8.140) The effects' per-sample control (delays, all-pass coefficients, the tape
     transport's wow) is computed once a frame for all wires, each wire's state then runs on its
     own thread. Delay lines at the video rate in real time are large (the plate ≈ 11 M samples =
     43 MB a wire at NTSC, Size 1; the tape echo 28 MB a wire): built only for patched wires,
     rebuilt when the time base or the standard changes.
378. (v0.8.140) Audio codec (owner: "make an analog module that takes in a composite input then
     applies lossy audio encodings such as MP3 and others and outputs back the results, still
     composite. You might have to write your own encoders if ffmpeg can't do this live."): the
     program has no ffmpeg in it, and a live coder has to keep up with 14.3–17.7 M samples a
     second: the coders are written here from the standards (ISO/IEC 11172-3 Layers II and III,
     14496-3 AAC-LC, ITU-T G.711, IMA ADPCM, NICAM-728 with CCITT J.17) with the encoder choices of
     the encoders people use (LAME: low-pass table, attack detector, reservoir targets, masking
     offsets; FFmpeg: the AAC bandwidth). LAME 3.100 was built here only to measure against; none
     of its code is in the program. The standards' tables (the filterbank window, Layer II
     allocation, Huffman code lengths, band edges) are data from the standards.
379. (v0.8.140) Codec semantics: the wire's samples are the audio samples (no resampling), taken
     as 44.1 / 48 / 32 kHz for the coder's tables and psychoacoustics (NICAM: 32 kHz); Level puts
     1 V in the 16-bit range (−6 dB default: a composite signal's −0.29…+1 V fits); the samples are
     rounded to 16-bit integers as a WAV file holds them. Bitrate snaps to the codec's list and is
     read per codec frame (a modulated bitrate changes across the picture in databend mode).
     Timing: frame-aligned (default: the decoded signal one frame late on the house raster — sync
     protection and mixing with other sources stay right; a frame synchroniser's audio delay keeps
     a passing sound with it) or the codec's own delay (constant; the TV relocks to the moved
     sync). The sound can go through the same codec (48 kHz stereo, mid / side where alike; NICAM
     resampled to 32 kHz and back with a 15 kHz low-pass).
380. (v0.8.140) Parallel coding, exact: groups of codec frames on rayon; every state that is a
     function of the input (filterbank memories, MDCT overlaps, the model's two spectra and the
     pre-echo threshold — three frames back, as its tonality reads two spectra before it) is
     rebuilt by warming the group on the frames before; the block types / window sequences are
     fixed first in order (a tiny state machine); the bit reservoir — the only state the bits carry
     — is guessed for every group (the call's starting level) and then made true group by group:
     frames are re-coded from the true level until it equals the guess's at a frame start.
     Tested: the same input in calls of 131 072 and of 7 777 samples (different groupings)
     decodes to the same samples bit for bit (MP2, MP3, AAC).
381. (v0.8.140) MP3 details: model 2's structure (FFT, unpredictability, ⅓-Bark partitions from
     the Bark formula rather than the standard's tables, its spreading function, pre-echo control
     against the granule before, the threshold in quiet with a full-scale sine at 96 dB) with
     LAME's offsets — tonal 17.3 dB, noise-like 8 dB, its low-frequency minval (11 dB low down,
     none past 13 Bark) and its masking_lower (−7.4 dB at the lowest partition to 0 at the top).
     Model 2's own 29 / 6 dB gave tones far more bits than LAME (measured). Quantisation: the inner
     loop's lowest gain that fits (a binary search from the lowest gain the tables allow); the
     outer loop amplifies every band over its allowance by one scalefactor step (scalefac_scale
     once on overflow), keeps the best by fewest bands over, then over-noise, then total noise, at
     most 16 rounds, stopping 4 rounds after the best has none over; the band without a
     scalefactor (21 long, 12 short) is not judged (as LAME); with none over, the coarsest gain
     that keeps them so (LAME's CBR keeps bits a granule does not need; a full reservoir throws
     them away). Huffman: the reference encoder's region division, LAME's table groups by the
     region's largest value, count1 table A or B; scfsi not used (as LAME in CBR); no mixed blocks,
     no intensity stereo.
382. (v0.8.140) Measured against LAME 3.100 (`lame -m m -b K --resample 44.1`, decoded with
     `lame --decode`), SNR over the whole signal: three NTSC frames of SMPTE bars as 44.1 kHz audio
     at −6 dB — 64 kbps LAME 15.4 dB, ours 17.9; 128 kbps LAME 24.3, ours 29.4. Two tones with an
     envelope over a noise floor — 64: 23.7 / 25.4; 128: 25.6 / 36.4. White noise — 64: 3.1 /
     4.5; 128: 8.9 / 9.8. Ours is a little cleaner at low bitrates and markedly cleaner on tonal
     content at 128 kbps (LAME leaves tonal bands at its threshold there); the band-by-band shape
     of the noise follows LAME's at 64 kbps.
383. (v0.8.140) AAC-LC details: sine window only (no KBD), no TNS, PNS or intensity, one window
     group per short window (no grouping), mid / side over all bands when the sides are alike, the
     standard's informative model offsets (18 / 6 dB); the outer loop amplifies 3 dB a round. MP2:
     model 2 (29 / 6 dB), no CRC, stereo as two channels (no joint stereo), the bits filled by the
     iterative allocation (as the standard's). IMA ADPCM in WAV blocks of 1024 bytes a channel
     (2041 samples, each block's first sample stored). NICAM: J.17 (zero 477 Hz, pole 4134 Hz,
     bilinear with prewarping) around the companding; the 10-bit codes rounded.
384. (v0.8.140) Cost (measured here, 2 threads): MP3 at 64 kbps ≈ 170 ms a NTSC frame (most of
     it the rate control), AAC ≈ 150 ms, MP2 ≈ 30 ms, the sample-wise codecs < 5 ms; the work
     divides over the threads (groups), so a 16-thread machine needs about an eighth.
385. (v0.8.141) Optimisation pass on the v0.8.140 modules (owner: "Do an optimisation agent and
     then optimisation pass on each of these new modules we just made. For the mp3/codec one do
     optimisation passes until it can be run live with no lag (less than 50% CPU)"). An
     optimisation review (agent, read-only) listed the costs; every change below was checked
     against the outputs it replaces — the codecs on a composite signal, two tones and white noise
     at two or three bitrates each, cut into calls two ways (`codec::tests::codec_ref`); the
     effects with ten settings on three wires and the sound (`fx::tests::fx_ref`) — and is
     bit-identical to them unless said otherwise.
386. (v0.8.141) The MP3 bit reservoir as LAME 3.100 runs it (two corrections; the output changes):
     in its CBR loop the first granule of a frame sees the reservoir's level and the second the
     level less the first's bits plus a granule's mean (`on_pe(…, gr, gr)` → `ResvMaxBits`'s
     "compensate the saved bits used in the 1st granule"); v0.8.140 added a mean for both, so a
     frame could spend more bits than it had (hidden by a clamp at 0). The buffer is LAME's
     default 8 × 1440 bits, not the strict ISO 7680 (the limit at 256 / 320 kbps 4088 / 3160 bits
     instead of 993 / 0). AAC (the same targets): a frame sees the level alone — it never spends
     more than its own bits and the reservoir's. Effect on a composite at 128 kbps: MP3 29.43 →
     29.39 dB SNR; AAC 40.52 → 34.31 dB (v0.8.140's AAC took free bits).
387. (v0.8.141) The reservoir in chunks (the output changes, a little). v0.8.140 guessed each
     group's starting level and re-coded frames in order until the true chain met the guess's;
     measured, the chains meet only after 12–40 frames — the level sits at LAME's 90 % mark, where
     the targets follow the exact level — so with the target machine's 15 workers (30 groups of
     ~14 frames) nearly every frame would be re-coded one after another (≈ 80 ms a frame: no live
     coding). Exactly parallel coding of one reservoir chain is not possible; now every 32 frames
     (by the stream's frame index, ~0.84 s at 44.1 kHz) the reservoir starts again from the level
     of a model of it in which every granule spends its whole allowance (computed in order:
     targets only, no coding). The model's level is one the true chain never falls below: each
     frame keeps its level after it at or above the model's (its granules' allowances capped when
     they would go under — they can always spend what the model did), and at a chunk start the
     excess is stuffed (bits left unused, as an encoder may). The stream stays valid (no frame
     uses bits it does not have; asserted in debug), the chunks code in parallel, and the output
     is the same whatever the calls and the threads. Cost against one unbroken chain (SNR): MP3
     composite 128 kbps −0.16 dB, other cases within ±0.14 dB; no pattern by position in the
     chunk (measured: per-phase SNR flat within the codec's own variation). Chunks of 16: −0.21
     dB, of 64: −0.07 dB but too few chunks a frame for 15 workers; 32 kept. AAC the same.
388. (v0.8.141) The outer loop's search for the gain after amplifying, as LAME's: up one step at
     a time from the last gain until the bits fit (v0.8.140: four steps, then a bisection to 255,
     ~9 trials when the answer was the fifth step — almost always). Wherever the bits fall as the
     gain rises the result is the same; on every test signal the output was identical, with ~35 %
     fewer trials at 32 kbps. AAC's likewise.
389. (v0.8.141) Bit-identical speed-ups. MP3: the Huffman code lengths packed as LAME's (a
     region's candidate tables counted in one pass, 16-bit fields of one word; the escape
     families together; count1 A and B), the count stopped once a trial passes its bits; the
     quantiser in one pass over the lines (each line's step looked up by its exponent from a
     table of the exact `exp2` values — a gather — and the largest value as an integer max), the
     values held in coding order for short granules; each band's noise kept by its step exponent
     (LAME's prev_noise); no zeroing or cloning per trial. Analysis: the polyphase filterbank,
     MDCT and IMDCT sums run across subbands (each sum in its own order); short-block models of
     non-short granules only keep their state (the two newest spectra); a group's warm-up only
     what the next granule reads (two spectra, one block's thresholds); the threshold in quiet,
     the partition-to-band shares and the low-pass made once; the attack detector without its
     zero taps, vectorised. AAC: two codebooks counted a pass (same index layout, packed), sign
     bits once; the section trellis by min(same book, cheapest + header) (only the total is
     used; the bands without a codebook are the all-zero ones whatever the path); stack arrays,
     exponent tables, the windows made once, no FFT scratch allocation. MP2: the scalefactors
     from a table. G.711: decode(encode(x)) by a 65 536-entry table. NICAM: the blocks in
     parallel between the two filters (each filter in order, its state in registers). The stream
     alignment on vectors with an offset (no per-sample deque). Unsafe code only where an index
     or a conversion is proved in range (stated at each).
390. (v0.8.141) Cost after (measured on the owner's machine: two virtual CPUs of the 7800X3D in
     its Linux VM, the Zen 4 build, NTSC 4fsc, ms a frame; v0.8.140 → v0.8.141, then one
     thread): MP3 32 kbps 83 → 24 (46), 128: 53 → 21 (40), 320: 38 → 18 (34); AAC 32: 74 → 29
     (54), 128: 33 → 16 (29); MP2 64: 17 → 5.7 (10), 192: 19 → 7.2 (14); NICAM 6.5 → 2.3; IMA
     ADPCM 4.2 → 3.8 (one chain per channel: sequential by nature); G.711 1.9 → 1.1. From one
     thread to two the codecs speed up 1.86–1.90 × (93–95 % parallel): on the 16 threads of the
     target ≈ 7 ms a frame for MP3 at 32 kbps (≈ 9 for AAC), about 1.4–1.6 cores busy — some 9–10
     % of the machine. (Estimated from the VM; no 16-thread run was possible here.)
391. (v0.8.141) Effects (bit-identical): the control signals' libm calls (sines, cosines, tan,
     exp) in parallel chunks after the phases are run in order; knobs read once when they do not
     move; the plate in blocks — every stage over a block no longer than the plate's shortest
     loop delay (input all-passes 107, tank delays, output taps within their rings: all of a
     block's reads come from before it or from a stage already run), the all-passes, delays and
     output taps as runs, the recursions (bandwidth, interpolation state, damping) as scans; the
     echo in blocks no longer than its shortest echo; delay lines without bounds checks (indexes
     proved in range) and the cubic read in one place; the phaser's stage count fixed per loop
     and no feedback chain at Feedback 0 (outputs identical). New tests hold the plate's and the
     echo's blocks to their per-sample versions bit for bit. Measured (as 390, three wires,
     v0.8.140 → v0.8.141, then one thread): reverb 51 → 31 (46), real-time reverb 50 → 31 (46),
     flanger 11 → 8.2 (11), chorus 7.4 → 6.3 (8.3), phaser 15 → 6.9 (9.5), echo 24 → 19 (28), real-
     time echo 24 → 20 (29). The heaviest wire (the plate) is ~14 ms a frame on one of these
     virtual CPUs; the wires run on their own threads.
392. (v0.8.142) The owner's report on the audio codec ("audio codec module does not do as
     advertised, does not even do anything on audio. despite the knob of bitrate it only seems to
     have two different effect. fis this thing up"). Found: (a) the sound through MP3, AAC or MP2,
     frame-aligned, was given out one frame (1601.6 samples at 48 kHz) after it came in, but
     those coders hold more than that before a sample comes out decoded (MP3 up to 2558, AAC
     2579, MP2 1632): the end of every frame was not decoded yet and went out as silence — a gap
     every frame (measured: ~6 dB SNR at every bitrate); (b) the sound passing uncoded,
     frame-aligned, was the frame before's samples cut or padded to this frame's length (1601 /
     1602): a sample dropped or a zero added three frames in five — clicks; (c) Code sound was
     off by default: the module did nothing to the sound unless asked; (d) a sound on a wire (an
     Audio source's) went through as databend — its samples taken as audio samples, a 1 kHz tone
     at the video rate a 3 Hz one that no coder touches; (e) on a picture the knob had two
     regimes: below 32 kbps everything snapped to 32 (36 % of the knob's travel) and up to 40
     kbps MP3's low-pass (LAME's, × 1.5 mono) is under the colour subcarrier (a quarter of the
     audio rate): black and white; from 48 kbps colour, its noise falling slowly; (f) the
     engines' `lag` bounds were loose (MP3 3761 against 2558, AAC 4696 against 2579).
393. (v0.8.142) Timing. Frame-aligned: the picture late by whole frames — one, unless its path
     needs more (a slow coder in real time, 394); the sound with it, or later when its coder's
     delay on 48 kHz sound needs it (MP3, MP2, AAC: two frames). The sound is then a frame behind
     the picture, as a coder's delay that nothing makes up for; the other way — the picture as
     late as the sound — would make the picture's delay hang on the sound's codec and bitrate
     (MP3 at 8 kbps: 8 frames) and jump when the knob crosses LAME's rate steps. The uncoded
     sound goes through a sample FIFO of the same frames (constant delay, no sample lost or
     added). The bounds made exact: a granule (MP3) or frame (AAC) is coded once its type is
     fixed, which waits for the next one's attack detector (350 / 532 samples into it), and with
     its frame's other granule: MP3 349 + 576 × granules a frame + 1057, AAC 531 + 1024 + 1024; a
     test runs every engine (MP3 MPEG-1 / 2 / 2.5, MP2, AAC, NICAM through its resampler, ADPCM)
     in random calls of 1–5000 samples and holds its decoded stream within the bound after each.
     Code sound on by default (the effects' On sound is). Measured (NTSC, 9 frames of stereo
     music at 48 kHz, frame lengths 1601 / 1602): MP3 128 kbps 37.8 / 37.1 dB (L / R; was ~6),
     MP2 192 30.0 / 28.6, AAC 128 37.0 / 36.0 — each 3203 samples (2 frames) late; μ-law 37.4,
     one frame; uncoded: the input exactly, 1602 samples late.
394. (v0.8.142) Time base "Real time" (appended, key `timebase`, the effects' choices; default
     databend): the wire heard as sound and coded as a sound: its samples averaged over each
     192 kHz sample's span (prefix positions rounded, so the spans follow the wire rate exactly),
     a Blackman FIR to 48 kHz (256 taps at 192 kHz, cut 0.92 × 24 kHz), the coder at the Audio
     rate (or its own: NICAM 32 kHz, MP3 where LAME codes the bitrate) through a `Stream`, a FIR
     back to 192 kHz and linear between those samples at the wire's — 192 kHz so that the
     linear step adds little (−0.3 dB at 20 kHz with the means). The output is read `dw` wire
     samples late: frame-aligned whole frames (≥ the path's delay), codec delay the path's own.
     A 1 / 3.1 kHz tone pair through it with nothing coding: 76.7 / 57.4 dB (37.1 dB at 10 kHz:
     the means' and the linear step's droop, ~0.1 dB); through MP3 128 kbps 59.5 dB, two frames
     late; MP3 8 kbps (8 kHz, 3 kHz low-pass) loses the 3.1 kHz tone, eight frames late; μ-law
     37.4 dB, one frame. Databend stays the default (the module's purpose; the effects' default):
     a sound on a wire wants Real time.
395. (v0.8.142) MP3 bitrates as LAME 3.100 codes them by default (`lame -b K`, no output rate
     asked; ffmpeg and editors keep the input rate where it is a valid one, but below 32 kbps no
     MPEG-1 rate exists and every tool has to go lower; LAME's own choice is the one taken for the
     whole knob): the low-pass from its table by the nearest of its bitrates (nearestBitrateFull
     Index: a tie the upper), × 1.5 mono, at most half the input rate, then optimum_samplefreq
     (ported from lame.c) — mono from 44.1 kHz: 8 kbps → 8 kHz (MPEG-2.5), 16 and 24 → 16 kHz,
     32 → 22.05, 40 → 24 kHz (MPEG-2), 48 and 56 → 32 kHz, from 64 the input's rate; checked
     against LAME 3.100 run here ("Resampling: input 44.1 kHz output 8 kHz…"); the stereo sound
     from 48 kHz: 32 → 16 kHz, 64 → 24, 96 → 32, 112 → 44.1, 128 → 48. The knob snaps to LAME's
     table (8–320); the rate follows the knob's set position (a stream restarts when it changes),
     a jack moves each frame's bitrate within that version's list (MPEG-1 32–320, MPEG-2 8–160,
     MPEG-2.5 8–64 as LAME). The signal is resampled to the coder's rate and back (as LAME's
     resampler, then an editor reading the file into its project), and MPEG-2 / 2.5 Layer III is
     coded (ISO/IEC 13818-3): one granule a frame, frames of 72 slots × bitrate / rate, side
     information 9 / 17 bytes, main_data_begin 8 bits (the reservoir at most 2040 bits, LAME's
     ResvFrameBegin), the scalefactor bands of 22.05 / 24 / 16 kHz and MPEG-2.5's 11.025 / 12 /
     8 kHz (the tables as LAME 3.100's sfBandIndex), the scalefactors in four partitions
     (scalefac_compress < 400: 6 / 5 / 5 / 5 long bands, 3 / 3 / 3 / 3 short bands × 3 windows,
     each partition's length the bits its largest value needs, at most 4 / 4 / 3 / 3 bits — LAME's
     mpeg2_scale_bitcount, table 0: no intensity, no preflag), a short granule's region 0 three
     short bands (72 values at 8 kHz). On the bars (databend 44.1 kHz, NTSC): 8 kbps a ~1 MHz
     picture, black and white, coarse noise; 16 / 24 sharper, quieter; 32 / 40 black and white
     at ~2.7 / 3.4 MHz; 48 (32 kHz, 11.25 kHz low-pass at the subcarrier's edge) colour with hard
     fringes; 56–96 colour with streaks; 128 faint; 320 clean.
396. (v0.8.142) Resampling. The resampler's filter is now 64 samples of the lower rate long
     (v0.8.140's spanned 64 input samples: going down 5.5 × its transition took half the
     output's band), Blackman, its outputs computed in parallel (each a dot product of eight
     lanes over its phase's taps, oldest first). The way back's outputs sit `phi` along the
     shared up-sampled grid so that the two filters' delay is whole samples: v0.8.140 took the
     peak of an impulse's response, up to half a sample off — at 48 ↔ 44.1 kHz 0.18 of a sample,
     an error of −23 dB on a 3 kHz tone (it limited NICAM's sound, and the real-time path to
     ~28 dB, until found). The coder's bitrate knob reaches it at the coder's own sample's place.
397. (v0.8.142) AAC bitrates from 8 kbps (mono; 16 stereo): FFmpeg's encoder takes any bitrate;
     the knob snaps to steps of about a sixth of an octave (8, 9, 10, 11, 12, 14, 16, 18 … 256 /
     320) — its bandwidth formula moves with each (8 kbps: 1.6 kHz). G.711 heard as sound (real
     time, the programme sound) runs at 8 kHz, the rate the standard defines it at (ITU-T G.711:
     PCM of voice frequencies; the telephone channel), resampled with a 3.6 kHz band; in databend
     each sample is coded alone and the rate means nothing to it (unchanged).
398. (v0.8.142) Cost (measured here, two threads, the Zen 4 build, NTSC bars, ms a frame for the
     module; v0.8.141 → v0.8.142 in the same run): MP3 32 kbps 41 → 32 (now MPEG-2 at 22.05 kHz:
     half the samples to code, the resampling in parallel), 128: 47 → 41, 320: 41 → 35 (the
     machine's spread between runs is ~±10 %); new: 8 kbps 14, 48 kbps 34 (32 kHz), 64 kbps 42;
     the sound coded too (now the default) adds ~4 ms at 128 kbps. No regression: the owner's
     machine's v0.8.141 figures (DECISIONS 390) hold.
399. (v0.8.143, owner: "There is a discrepency where the knob allows you to chose a bitrate but
     the bitrates are fixed values. either fix this or make it a knob that snaps to said bitrate
     values") The knob now stops at the bitrates. The other way — any bitrate — is not the
     formats': MPEG audio frames carry a 4-bit bitrate index into the standards' tables (the
     free format exists but LAME and most decoders do not take it), and the realistic option
     keeps the formats' rates. The steps are the codec's for one channel (the wire): MP3 LAME's
     table 8–320 (each coded at LAME's rate for it, 395), MP2 Layer II's 32–192, AAC its steps
     from 8 kbps (397); the stereo sound takes the nearest stereo bitrate where Layer II and AAC
     have other limits (MP2 64–384, AAC 16–320). The face's knob snaps as it turns (log
     distance, the coders' rule; the glide's target keeps moving smoothly), the inspector's
     slider is put on its step after each edit, a codec change moves the bitrate to the new
     codec's nearest, and a patch loads with the step the coder took anyway (the value it had
     between two steps changed nothing heard or seen). NICAM-728, IMA ADPCM and G.711 have no
     bitrate to choose: the knob stays where it is, does nothing, and shows the format's rate
     (728 kbit/s, 4 bit, 8 bit). A jack's modulation is snapped per frame by the coder, as before.
400. (v0.8.144, owner, with a mock-up: "This is partly the look I want for the patchbay, can
     you make this happen please. (Do not use dots or the dot matrix thematic here. But do use
     those metro cables, just don't make them dotted/dashed) Same for the knobs, not dots. No
     dots over the window title colors either. Then have a critics agent go over the theme you
     make for the patch and correct it so it looks tidy and nice.") The mock-up's look without
     its dot matrix: a near-black canvas and module bodies, headers in vivid category colours
     with dark monospaced titles, monospaced capitals for the ports, ring jacks with a white
     bead when patched, arc knobs with a white pointer and the modulation's pink arc, outlined
     fields with a chevron, solid metro cables (45° corners, a dark casing). The grid is lines,
     not dots; the load percentage keeps its thresholds' colours. A first mock-up (v1) went to
     the owner as screenshots before any correction, so that each later change can be refused
     on its own.
401. (v0.8.144, owner: "the patchwires you are doing do not work like in the picture I showed
     you, they should bunch up together like I showed you in the picture. They have the right
     look but not the right behavior") Bundling: middle runs of the cables' orthogonal routes
     that lie on one line and overlap are laid side by side 6 units apart (a 4-unit line and its
     3-unit casing: neighbours touch without covering each other). The lane order follows where
     each cable enters the run and which way it goes on, so that no two cross where they join or
     leave the bundle (the metro map rule). All routed cables now share one clearance (12; three
     alternated before, which kept parallel cables apart — the opposite of a bundle), and runs
     within two lanes of each other count as one line (corridors through one gap differed by a
     few units, and a bundle laid round one covered the other). A jack's stub keeps at least 4
     units in its own direction: a bundle never folds a cable back over its jack.
402. (v0.8.144) The critic's pass (a separate agent, from screenshots and the code; owner: "have
     a critics agent go over the theme"). Taken: cables of one output drawn casings-first (one's
     casing cut a sliver out of the other where they part); R, G, B and Y, Pb, Pr cables in their
     channels' colours (the hash gave a G output a red cable), the other cables kept off red,
     green and blue; knob values sized to their cell (8–10 px, then "…") and 8 px captions of at
     most ten characters (neighbours read as one phrase); "…" for long titles, fields and port
     labels instead of clipping (Proc amp's and Coax's VIDEO (COMPOSITE) IN / OUT overlapped);
     the selection drawn on the module's own outline (a ring round it was cut by every jack);
     a bypassed header darkened, not grey (it stays colour-coded); the New category's arcs light;
     a darker one-pixel grid that stops short of the modules; a shorter knob pointer (it
     overshot the track) and two-sided ranges filled from zero; fainter modulation-jack rings;
     toggles in line with the fields' text; no jack drawn over a module on top of its own; the
     cable being dragged drawn as a cable in its source's colour; the EQ's and the SDR's
     selectors as fields; the oscilloscope's 7.5 IRE label dropped where it sat on 0 IRE.
403. (v0.8.144) The custom faces (Cable TV, VCR, LaserDisc, Satellite, TBC, vision mixer, coax,
     RF link — modules the owner marked mastered: a visual change only, nothing they do moved)
     take the theme: the module's body behind them, darker panels (the old grey hid the knobs'
     tracks), no bullet before a panel's title (a dot on the title colour), the two dashed flow
     lines of the Cable TV face solid. Their text is monospaced at 0.9 of its size: the
     proportional Ubuntu-Light lost thin strokes zoomed out ("AT THE TAP" read "AI IHE IAP").
     Mono is about half as wide again as that font and the faces were measured for it, so a
     sentence wider than its panel shrinks (to 0.8 of the size) and, if it still does not fit,
     stays in the proportional font, whole, rather than being cut; the VCR's sound lines break at
     a space when no ", " fits. The Cable TV's "lines/s" reads "L/s".
404. (v0.8.144) Not done: a colour for every kind of port (composite yellow, sound white and
     red, as on consumer leads) — most cables in a patch carry composite video, and one colour
     for nearly all of them would lose what the colours are for; only the three-wire sets (R, G,
     B and Y, Pb, Pr) have their own.
405. (v0.8.145, owner: "I want this background grid to be gone, visually.") The canvas has no
     grid lines; *Snap modules to the grid* and the grid size are unchanged (they never drew).
406. (v0.8.145, owner: "I don't like the look of the toggles, very amateurish. Does not look good.
     Not centered properly on the y axis etc...") An on / off setting is a field like a choice: its
     name at the field's text position on the left, a switch where a choice's chevron is — a pill
     22 × 12 with a round thumb that slides (0.12 s), the pill taking the module's header colour
     (a light header — the yellow Text category, the grey New — a dark thumb). All the canvas's
     one-line text (titles, fields, switches, port names, B and S) is now placed by the middle of
     its capitals (`text_mid`): egui centres a row's whole height, line gap and descent included,
     which sat a monospaced font's letters off the middle. The close mark is two strokes, not a
     "×" glyph (it sat off its button's middle).
407. (v0.8.145, owner: "When clicking a drop down menu, clicking it again should close it instead
     of forcing us to go click elsewhere on the UI for it to close") `open_choice`: a click on the
     field of the open list closes it (the field's click came before the list's
     "clicked elsewhere" and opened it again).
408. (v0.8.145, owner: "the number changes size on the UI in the codec module depending on the
     number, this is bad, fix it and find out if it happens anywhere else on other modules")
     The size change was v0.8.144's (decision 402: values 8 to 10 px by their length). Found in
     three places, all from v0.8.144: knob values, port names (`fit_label`, smaller when long) and
     the faces' sentences (`prose`, smaller when long — with numbers in them, their size moved
     as the numbers did). Nothing older in any module sized text by its content. Now: one value
     size (`value_size`: ten characters in a cell's 54 units, 10 px at most), long values made
     shorter instead (a decimal fewer, then without the unit, which is in the hover text); stepped
     knobs as whole numbers ("96 kbps", not "96.0 kbps"); port names at one size, cut with "…"
     (whole on hover); the faces' long sentences at one size per place, chosen for the longest
     wording the place can show (`say_n`), and the Cable TV's legend on two lines.
409. (v0.8.145, owner: "The font is also pixelated when zoomed in, too low of a resolution.") The
     cause: egui rasterizes text at the screen's pixel density and the canvas's zoom stretches
     the tessellated glyphs (egui's own note on `ClippedShape::transform_after_tessellation`:
     "for a lasting transform, such as a pan/zoom canvas, transform the shape itself" — its
     Scene does not do so for text). `sharpen_text` lays the canvas's text out again at the zoom.
     Zoomed out it helps as well: small text is rasterized and hinted at its real size instead of
     a bigger picture shrunk.
410. (v0.8.145, owner: "Also see what other fount options and aliasing we have") What egui 0.37
     offers: any TrueType / OpenType font (variable ones with their axes); hinting on / off
     (snaps stems to pixels) with a mono or smooth target; sub-pixel binning (each glyph at a
     quarter pixel: even spacing, softer letters); the coverage-to-alpha transfer
     (2c − c², the dark-mode default, or a gamma); greyscale anti-aliasing only (no ClearType
     sub-pixel colour rendering). Four free fonts are built in beside Hack — JetBrains Mono,
     IBM Plex Mono, Ubuntu Mono, Inconsolata (SIL OFL; Ubuntu Font Licence) — each drawn at
     Hack's x-height so they compare at one size; Patch settings switches font, hinting and
     sub-pixel positions live. Ubuntu Mono is the default: at that x-height it is 13 % narrower
     than Hack (0.50 em advance against 0.60, its x-height 0.52 em), so a knob's ten characters
     fit at 10 px and the faces' sentences fit; the others take a value size of about 9 px. The
     settings last for the session (the program keeps no settings file); the owner's pick becomes
     the default.
411. (v0.8.146, owner: "Let's put the rest of the entire software UI up to par with this, propose
     to me a few choices", then "Let's do continuation for now.") Three looks were shown as
     mock-ups of the same window (branch `mock-ui`, not delivered): 1 "Continuation" (the patch
     bay's look carried over, neutral), 2 "Rack" (each settings group a card in its section's
     colour), 3 "Quiet frame" (grey panels, proportional text, one amber accent). Look 1 is
     built: near-black panels, hairline edges, the patch bay's font for all text (Proportional
     and Monospace families are the patch font), outlined fields, a light pill with dark text for
     what is selected, settings as rows (name, track, value field), switches for on / off, small
     capital group headings with a hairline, the patch bay's chevron on every drop-down
     (`ui_kit.rs`). The font setting now sets all text (*Patch settings → Text → Font*).
412. (v0.8.146) A setting's name stays whole: a name longer than its column goes on to a second
     line (the row grows), past two lines it ends in "…" and shows whole on hover. Cutting it
     to one line (as the mock-up did) lost the words that tell settings apart ("Subcarrier
     offset (unlocke"); 12 % of the 1 303 parameter names are longer than 30 characters.
413. (v0.8.146) A value keeps one text size (decision 408's rule, now in the panels): a value
     longer than its field shows fewer decimals; the list's fields widen together, once, when a
     value and its unit need more (up to a third of the row). Decimals follow the drag speed (the
     value per pixel of the track), as egui's slider: "0.140", "0.000420" — a cap of three
     decimals showed the CRT's spot size as "0.000". Whole numbers show none, stepped values
     their step's.
414. (v0.8.146, finding 62) A row as wide as egui's available width in a scroll area widened its
     panel: the right column took the whole window on the first try, and a value wider than its
     field (or the Audio tab's lines of radio buttons) widened the column a little more every
     frame (683 → 743 points in five frames, measured). Rows take what is left of the visible
     line (`row_width`, less 12 points for a scroll area's bar, which egui draws over the
     content), the value field sits in its own clipped `Ui`, and the Audio tab's radio buttons
     are drop-down rows.
415. (v0.8.146, finding 61) egui 0.37's menus close on any click inside them, and egui keeps one
     drop-down open at a time: in *Patch settings* every switch closed the menu, and its font
     drop-down (v0.8.145) closed the menu and itself before it showed. The menu now closes only on
     a click outside; a choice inside a menu is a sub-menu (egui nests those). The modulation
     rate, a sub-menu before, is the same kind of row.
416. (v0.8.146, finding 63) The inspector gave its third column (a modulated setting's depth, an
     R, G, B trio's colour button) no room: the "mod depth" slider ran into the next column. The
     column is now as wide as its rows need and the depth is a field, "depth 0.30" (drag or type,
     −1 … 1).
417. (v0.8.146) Radio buttons and check boxes are gone from the panels: on / off is a switch
     (inline: switch, then the words; in a list: a field with the name and the switch), one of
     several is a drop-down row, or pills where they were selectable buttons already (CRTX's
     tube frames and render size); the VCR channel list's "CH n" are pills.
418. (v0.8.146) The *Add module* menu reads as a menu: a small capital heading, its sections as
     rows without frames, each opening its modules beside it (a menu's sub-menu) rather than
     over the sections below it.
419. (v0.8.147, owner: "Not a fan of the window title text (just the text. Font, placement
     etc..), it just doesn't feel right but idk how to explain it, so show me 10 ideas as images",
     then of those "I really like 3 and 4, generate 10 more that are based on those two", then
     "Let's go with 14".) Twenty looks were drawn by the program itself on the branch
     `mock-titles` (not delivered; TITLE_STYLE=1…20): font, weight, case, spacing, colour and
     placement varied. 14 is built: the module's name in Inter SemiBold, then the words in its
     brackets, without them, in Inter Regular in a colour 55 % of the way from the header's
     colour to the name's; "->" is drawn as "→". Both at 12.5, in one laid-out line (the
     mock-up's 12-point description, laid out apart, sat a pixel above the name's baseline at the
     usual zoom: egui rounds each size's glyphs to pixels on its own). The title is Inter whatever the patch
     font (the font setting keeps changing all other text). Inter's two weights are built in
     (assets/fonts, SIL Open Font Licence, 1.2 MB).
420. (v0.8.148, owner: "I now want you to integrate our software logo and title in this upper bar
     and the favicon and shortcut icon. The logo in full quality and vectors are in this rar
     file".) The package's files used: the lockup (logo with lettering, `lockup_74`, the
     transparent SVG: the bar is dark), the app icon (`app_icon/NTSC_Synth.ico`, 16 … 256 px, and
     its 256 px PNG); its README and spec are kept beside them in `assets/logo`. Top bar: the
     lockup in place of the words "NTSC Synth", 20 points tall (124 wide: the package's smallest
     lockup is 120 px wide), drawn from the SVG by resvg (added, without its text and image
     features: the SVG is outlined paths) at the exact pixel size, placed on whole pixels and by
     its capitals' middle (the "y" of "Synth" hangs below: the bar is 4 points taller so it stays
     clear of the bar's edge). The package's rule "do not re-type the lettering in a live font"
     rules out drawing the words in Inter. Icons: the package's favicon pictures are the app
     icon's (the same files at 16 and 32 px), so one icon serves the title bars, the taskbar and
     the .exe. eframe takes one picture and scales it (from 256 px, Lanczos); on Windows each
     window then gets the .ico's own picture at its monitor scale's sizes — the package renders
     each size from the vector icon (16, 20, 24, 32, 40, 48 …). The .exe carries the icon as
     resource 1 (MinGW's windres in the build script).
421. (v0.8.149, owner: "Rework the look of that upper bar. give me 10 ideas I'll chose", then
     "Let's do 2, I like 2".) Ten looks were drawn by the program itself on the branch
     `mock-topbar` (not delivered; TOPBAR_STYLE=1…10): joined button groups, frameless buttons,
     a menu bar, status chips, small capital captions, a black bar with the logo's colour bars,
     icon buttons, three zones, two rows beside a larger logo, capsules. 2 is built as drawn:
     the bar's buttons are their words, the frame shown under the pointer (`ui_kit::bar_button`);
     *Modules* is a light 2-point line under its words while the browser shows
     (`ui_kit::bar_toggle` — egui's selected button without its frame would put its dark
     selected words on the dark bar); the standard's drop-down without its frame until hovered
     or open; hairlines (egui separators) between the groups; *Start* and *Speed* in the dim
     colour; the slider's value field keeps its frame (a field, not a button). Two additions the
     mock-up did not show: *Patch settings* keeps its frame while its menu is open (as the
     drop-down does; the menu's state is read the frame after, so the frame comes one frame
     late), and *Real time* (shown while slowed) is a bar button too. The readouts and the
     message moved to the bar's right end (in every mock-up but the two-row one); the message is
     cut to the room left ("…", whole under the pointer: egui's elided label). When the
     readouts do not fit there they follow the speed as before (measured from their words each
     frame) instead of being drawn over the speed controls.
422. (v0.8.150, owner: "it doesn't look professional enough", then four rounds of choices ending
     "Let's do 5. final choice. implement it".) The rounds, drawn by the program itself on the
     branches `mock-topbar2` … `mock-topbar5` (not delivered): ten variations of the v0.8.149 bar
     (the owner took 6: three zones, the standard and the speed centred in a recessed well, the
     view buttons as icons at the right end — with the CPU as a percentage, not a meter); ten
     variations of that (took 2, 4, 7 and 9: coloured numbers without lights, captions over the
     values, every group in its own well, roomier); eight of the mix (took 6: larger, bold
     values); eight with bold words (took 5: the buttons and what shows a state bold and 14
     points). Built as drawn: a 42-point row (50 with the panel's margins), wells 38 points
     tall with 11-point corners (10, 10, 12), buttons drawn here (Inter SemiBold 14, light grey
     at rest, white with a fill under the pointer, while pressed, open or on), labels Inter
     Regular 14 dim, the speed's value field SemiBold 12.5, the readouts' values SemiBold 15.5
     under 8.5-point spaced captions, each column as wide as its widest value ("100%", two
     digits) or its caption, the logo 24 points tall (20 before). The readouts' colours are the
     Status tab's thresholds (by the peak: under 70 %, under 90 %, past). What the mock-ups did
     not show, decided here: the message shows a file's name in place of its path (the whole
     message under the pointer), as the mock-ups did; a click on the standard's drop-down again
     closes its list (Popup::menu toggles: the standing rule); its chevron points up while open
     (the program's drop-downs); the Patch settings menu keeps the v0.8.146 behaviour (a click
     inside leaves it open) and its button keeps a fill while it is open; *Real time* (slowed)
     is a bar button; *Phosphor fade*'s words Inter Regular 13, its time field SemiBold 12.5,
     the beam's place the program's monospace (its digits in columns); the LOST and REPEATED
     readouts carry the lost-pictures table and the log's path on hover, CPU and PEAK what they
     measure. A narrow window: the view buttons stay at the right end (they open the module
     browser and Patch settings: they must stay reachable), the centre group leaves the middle
     when the groups beside it would cover it and, with no room even then, follows the presets,
     the readouts following it, each cut short before the view buttons; the message is then
     left out. `ui_kit::bar_button` / `bar_toggle` (v0.8.149) and `lost_readout` / `lost_words`
     went with the old bar.
423. (v0.8.151, owner: "not a fan of the 'Readouts has small captions over values' let's go back
     to regular for that one. Upper bar is also a bit too big and it should scaled to the window
     size".) Readouts: on one line again, as the third round's 2 that the owner picked for its
     coloured numbers — "CPU 38%  peak 61%  Lost 0  repeated 0", the words Inter Regular dim,
     the numbers coloured (the same thresholds) and SemiBold at the words' size (bold as the
     bar's other states: one line, one size); each number keeps the width of its widest ("100%",
     two digits). Smaller: at the default window size (1880 × 1040 points — the window opens at
     it) the bar is 42 points tall (50 in v0.8.150): row 36, wells 32 with 9-point corners,
     buttons 22, words 12.5 (14), the speed's field 11.5, the message 12, the logo 20 (24),
     icons in a 14-point box (16). Scaled with the window: every one of those times the
     window's size over the default window's — the smaller of the width's and the height's
     ratios (a short wide window keeps the bar's proportion to it), clamped to 0.6 … 1.6 and
     rounded to steps of 0.05 (a window being resized lays the bar's text out at a few sizes,
     not at every size it passes: each size's glyphs are rasterised once). The speed group's
     egui and ui_kit widgets follow: a scoped style (the fields' and switch's fonts, the
     interact height, the button padding, the slider's track length), `ui_kit::Slider::scale`
     (its height, field, track and thumb; the field's remembered width stored at scale 1, so it
     follows the scale both ways) and `ui_kit::toggle_k` (the switch). Not scaled: the
     drop-down's list and the Patch settings menu (popups in the program's style, as every
     other menu).
424. (v0.8.152, owner: "Let's do the same process for the module browser", then "Let's go with 4
     but without the module number counter next to each section", then "#2 is my final choice,
     implement it".) Round one (branch `mock-browser`, not delivered): ten looks — the owner took
     4, the name in bold with its parenthesis dim under it, without the counts by the headings.
     Round two (`mock-browser2`): ten variations of it — the owner took 2: the parenthesis on the
     same line, after the name, the strip 250 points wide to start (190 before). Built as drawn:
     the tabs as a switch in a well (10, 10, 12; 9-point corners), the tab shown raised (48, 50,
     56), Inter SemiBold 12.5; the hint Inter Regular 11, dim; headings 26 points tall — the
     program's chevron (down open, right folded), the section's name in its colour, Inter
     SemiBold 12.5, a fill under the pointer, a click folds it (each tab's own; not kept between
     runs, as egui's folding headers before); rows 28 points tall — the mastered dot in the 18
     points before the name, the name Inter SemiBold 12.5 (light grey, white under the pointer),
     6 points, then the parenthesis Inter Regular 11 dim, "->" as "→". Decided here (the
     mock-up's strip never cut a name): in a narrower strip the name and then the parenthesis are
     cut short with "…" (the parenthesis left out with less than 30 points for it) and the row's
     hover gives the whole name (and "Mastered: done for the release" on a mastered module, as
     before); the name following the pointer while dragged in Inter SemiBold 14, arrows typeset.
     The right-click *Add module* menu is as it was.
425. (v0.8.153, owner: "Next we'll go over the module settings and receiver settings UI. Same
     idea, iterate 10 times, crazy differences at first and we hone in on what i like", then "Can
     we try variations of #1 but with and without #10 (module colour)", then "Let's do #8 but
     with the recessed wells of #5 Show me variations of that", then "Redo #8 of this round but
     with the "on/off" switches of the previous round's #5", then "This is good, implement this.
     Make sure the accent color is that of the current module being clicked on EXCEPT for the
     receiver. receiver accent color should be pale grey".) Round one (branch `mock-settings`, not
     delivered): ten looks for the inspector and the Receiver tab — the owner took 1 (the top
     bar's family: Inter, wells) and 10 (the module's colour). Round two (`mock-settings2`): five
     variations of look 1, each without and then with the colour — the owner took 8 (compact:
     24-point rows, the values plain words; the colour on the chosen tab, the fills and the
     groups' titles, no band) with 5's recessed wells. Round three (`mock-settings3`): ten
     variations of that — the owner took 8 (each well's title on a strip tinted with the colour),
     redone with round two #5's Off | On in place of the switches. Built as drawn (`settings_ui`):
     wells (10, 10, 12; 10-point corners; rows inset 12), what sits in them a little raised (26,
     27, 31); the title strip 24 points, the colour at 16 %, Inter SemiBold 10.5 capitals; names
     Inter 12.5 (176, 178, 184; white under the pointer), values Inter 12 (198, 200, 206); the
     groove 4 points in the accent, the thumb white, 5 points (6 under the pointer); the pin a
     thumbtack, in the accent when in; the tabs and buttons in wells as the top bar's, the chosen
     tab in the accent with dark words. Decided here: the receiver's accent pale grey (200, 202,
     208) — its tabs, fills, switch and titles —, every TV window's and the grid's settings
     taking the same rows; a TV module selected in the inspector takes its category's colour (a
     module being clicked on); Off | On 22 points tall in the compact row (the drop-downs'
     height; 24 in round two's 28-point rows), a click on a side sets it, elsewhere on the row
     toggles; a switch's thumb dark on a light accent (pale grey, a grey category); in a narrow
     panel the header's items go on to the next line (the buttons on a line of their own, at the
     right) and a long title is cut short with "…", a module's own buttons' words go under them; the value's unit and the depth's prefix in Inter too; the drop-down lists in Inter;
     the Display, Audio / record, Status and CRTX tabs keep their rows (not asked);
     `ui_kit::Slider::width` gone (only the inspector used it).
426. (v0.8.154, owner: "On the top bar there is a bug when we select speed the top bar UI starts
     flashiing between two states".) Found (Linux, frames 30–50 ms apart): the centre group is
     centred by the width the frame before measured, and its width follows the speed — below real
     time *Real time*, *Phosphor fade* and the beam's place appear. With the button held on the
     slider near its right end, the speed dropped below real time, the group widened, the next
     frame centred it further left, the track moved away under the pointer, the speed went back
     to real time, the group narrowed, moved back right — two layouts, frame after frame, as long
     as the button was down. Also: slowed, the beam's place is a character longer in the
     vertical interval ("line 4 · vertical interval" against "line 400 · row 232 · px 0"), so
     the group moved 3 points and its well lagged a frame each time the beam crossed it; and the
     readouts' numbers past their reference width (a CPU load over 999 %, counts past 99) changed
     width with their digits (Inter's are not all as wide), moving the readouts. Fixed: while a
     press that began on the centre group is held, the group keeps the place and fit it had
     (cut short before the readouts as it widens) and is laid out again once released; the
     beam's place drawn in the width of its longer form; each digit of a readout the widest
     digit's room (it moves only when it gains a digit). Checked (Linux): the wells' edges the
     same in 15 frames at rest, held, dragged across real time and slowed.
427. (v0.8.155, owner: "still has issues as shown in picture 1. When you do use the timer slider
     the "well" isn't centered until you use it a second time.") Found (Linux, every frame shown
     captured): v0.8.154 kept the centre group's place while its slider was held, so the
     slow-motion controls that appear below real time grew it to the right of a place centred
     for the group without them — off centre, cut short before the readouts —; and the group is
     centred by the width the frame before measured, so whenever its controls changed (the
     slow-motion ones shown or hidden, the phosphor fade's time, the standard's name) it was one
     frame off centre by half of what was added or taken away. Also: the speed's field widened
     (and moved the group) the first time the value reached "1/1000000×", wider than
     "1× real time"; the readouts, placed by the width the frame before measured, were cut short
     for a frame when a count gained a digit. Fixed: while a press that began on the centre group
     is held, the group keeps the controls it had (not its place): its width stays, it stays
     centred and its track stays under the pointer; the controls follow the speed once released.
     A group whose width changed is laid out where its width before put it and moved — what it
     painted, before anything is drawn — to where its width now puts it (`shift_since`; places
     on whole pixels, so the moved frame and the next, laid out there, are the same pixels); its
     places to click follow from the next frame. The same for the readouts. The well painted as
     wide as its group is now; the speed's field as wide as its widest values from the start
     (`ui_kit::Slider::widest`); the phosphor fade's time as wide as "50.00 ms". Checked (Linux,
     windows 1000, 1500, 1880 and 1920 wide): the centre well's middle the same in every frame
     at rest, pressed, dragged to the slowest, held, released (first, second and third use),
     back to real time, with the phosphor fade off and on, *Real time* clicked and the standard
     changed; in the 1000-wide window it goes from centred to after the presets and back in one
     frame; the readouts' right end the same as a count went from 3 to 4 digits; the moved
     frame and the next the same pixels.
428. (v0.8.156, owner: "you can remove the green blips from the "mastered" modules.", "You can
     classify does unclassified modules.", and, with a picture, "Display bug where CRTX is being
     drawn over the settings menu".)
     a. The mastered dots: gone from the module browser (its rows' names keep their place, under
        their heading's words) and from the right-click *Add module* menu (with the room every
        name kept for one), and so the "Mastered: done for the release" line under the pointer.
        `modules::MASTERED` stays as the record of what is done (its rule — visual changes only —
        still holds), shown nowhere.
     b. The six modules left in *New, unclassified* placed by what they are: the Reverb (plate),
        the Flanger, the Chorus and the Echo (tape / digital) in Time — delay lines (the plate's
        tank, the BBD of the flanger and the chorus, the tape loop), beside the Delay and the
        CCD / BBD delay line; the Phaser in Processors — all-pass filter stages, beside the
        Filter; the Audio codec in Digital FX — lossy coding, beside the JPEG artefacts and the
        Datamosh. Their descriptors and the browser's list agree; their faces' knobs stay pinned
        as before (every category but I/O, devices, text, visualisers and motion pins all). Title
        bars in their sections' colours. *New, unclassified* is empty, so left out of the browser
        and the menu; kept for modules not yet placed.
     c. CRTX over the Patch settings menu. Found: with "Draw straight to the display (HDR)"
        (Windows, on by default) the tube presents to a child window kept over the video
        (DECISIONS 296), and a child window is always above its parent's own drawing — egui's
        menus, drop-down lists and tooltips that open over the picture are drawn by the parent,
        so they were hidden behind it (296 had noted it as the child window's known cost). Fixed:
        at the end of each frame of the window the view is in, every layer above the panels that
        painted something (menus, popups, drop-down lists, tooltips, windows) and meets the view
        is cut out of the child window — its region the child's rectangle less their rectangles,
        rounded as egui draws them (6 points for menus and tooltips, 8 for windows) — so the
        program's window, with the menu, shows there; the rest of the picture stays HDR. Set
        again only when the holes or the child's size change; with none, the region is removed.
        Not taken: switching the tube to the copied-back picture while a menu is open (the whole
        picture SDR then, the tube's swapchain made again at every tooltip); a tooltip's or
        menu's shadow (the style has none). Checked (Linux): the overlays found in the program
        (nothing at rest; the Patch settings menu's rectangle while open; a readout's tooltip),
        two tests (`popups_over_the_view_are_holes`, `holes_in_the_childs_pixels`); the region
        itself is Windows-only and not run here.
429. (v0.8.157, owner: "make as many agents as you need to make an entire optimisation analysis
     on the software and start fixing things and making sure the software isn't affected by any
     of those") Optimisation pass, part 1.
     a. Analysis: seven Opus 5.5 agents read the code (no builds) — the signal core, the
        pipeline and engine, the picture modules, the signal / audio modules and the module
        framework, the device stages and shared filters, the UI thread, CRTX — the CRTX one
        stopped by the owner ("we are not doing anything CRTX related for optimisations"):
        106 findings. The owner allowed the bit-identical ones inside mastered modules ("You
        can do items 1-11 but not 12-18") and refused those that change any output by even a
        last bit (fused multiply-add filters, the Afterglow's decay state, an exact-IIR RC,
        MP3's x^0.75 by square roots, CCD reciprocals, an approximate sin/cos, VCR filter
        folding).
     b. The check: every change must leave every output bit for bit the same. The engine's
        `golden_dump` (every menu module under NTSC-M and PAL-B/G, inputs from the Source /
        Encoder by port key, every output taken by a mixer so nothing is skipped as untaken
        and the devices make their sound: 6,766 outputs and programme audio hashed) and
        `tools/golden_sim.sh` (the whole chain over 41 scenarios: the ten systems, every comb
        and demodulator, sync, clamp, flesh, ABL / peaking, test patterns, streamed files
        through the framer). Both deterministic (two runs the same); the AVX-512 build
        (`-C target-cpu=x86-64-v4`, as close as this VM gets to the owner's znver4 build)
        gives the same bits as the SSE2 one. Timings here: that build on 2 cores, indicative.
        A file scenario's chain hash includes the file's sound, read on its own thread: under
        heavy load it once arrived a frame late (re-run: the same).
     c. Batch 1, the module framework and the pipeline (16 changes): the picture-effect
        wrapper (26 modules) by rows and lines — no `%` / `/` per sample, untaken outputs not
        made, no frame of zeros (tfilter 20.8 → 6.7 ms here, Degrader in the demo patch 26.9
        → 7.6); the device wrapper's wire buffers reused and its line delay merged with the
        copy out; a shared frame of zeros (`patch::zeros`) for unpatched inputs; held
        modulation carrying its line position (no divisions per group); sync protection with
        a kept mask and a parallel select; feedback back edges and the TV's input from slices,
        without copies; the display pacer's and TV windows' clones; the receiver's empty
        thread scopes skipped; the file framer's horizontal pass once per picture for both
        fields (720p file: Source 31.0 → 20.1 ms); the ffmpeg reader not zero-filling; raster
        scratch per thread; knob copies by index; the lost-picture log written on its own
        thread; the beam presenter's lock held only for the pop.
     d. Batch 2, the signal core (11 changes): the sync slicer's ordinary samples in a tight
        loop (the V integrator as vint -= va·vint, the same value); the FIR kernels in
        64-output blocks with AVX-512 and an overlapping last block (`fir_bit_exact`
        extended); the demodulator and luma loops vectorised (the luma notch only where
        read); the encoder reusing a line's filtered planes when its input repeats bit for
        bit and converting each line's window directly; rgb rows vectorised (CRTX's drive
        path untouched); the Decoder module converting its picture once, feeding its wires
        without copies, and skipping pictures nobody shows (`want_pictures`); the subcarrier
        offset's sin/cos only where read; shift_row in blocks; `range` zeroing only outside
        the copy; the profiler's names set once. Not done: the resampler (gathers measured
        slower), small items worth tens of µs. Default patch here: NTSC-M 26.9 → 19.1
        ms/frame wall (Encoder 5.9 → 1.7 on bars; video gains the FIR part only), PAL-B/G
        38.0 → 28.9.
     e. Checked (Linux): both golden checks the same after each batch and merged (6,766 the
        same; 41 scenarios the same), extra old-against-new runs for paths the defaults don't
        reach (held modulation, sync protection, feedback loops, φ2 shift, subcarrier offset,
        sync separators, S-Video / component / RGB inputs, SECAM), the test suites
        (two timing tests fail only under the other agents' load, pass alone).
430. (v0.8.158) Optimisation pass, part 2 (DECISIONS 429's method; every output the same bits).
     The owner's credits ran out mid-pass; the two batches then running were checked and kept as
     far as they had come.
     a. Batch 3, signal and audio modules: LFO and Oscillator in a phase pass and a vectorised
        waveform pass; the MP3 / AAC quantisers without the floor before their truncating
        conversion (values >= 0.4054 or NaN / inf), powf skipped for zero lines, the codec's
        wire path without its copies; the sync generator making only the outputs taken; ADSR's
        settings once per block, its idle / sustain stretches filled at once; stop motion's
        frame number once per stretch; modulated log knobs remembering their last value; the
        echo without its wow sines at Wow 0. Checked besides the goldens with 130 patches old
        against new (every LFO wave and restart, Osc locks with FM / PM, ADSR modes, MP3 8–320
        kbps, AAC, MP2, stop motion, modulated log knobs). Not done: the frequency shifter's
        wavefront (time), the PLL's and the codec's rounding (already single instructions with
        AVX-512). Reserved for the owner: the psychoacoustic model's `hypot` as sqrt(x² + y²) in
        f64 (the same bits on Linux; Windows' C runtime `hypotf` may differ in a last bit).
     b. Batch 4 (part), picture modules: Afterglow (decay loops on slices, its light added in
        the same pass, halation by column tables and per channel, fixed-size gamma tables also
        used by the scan processor), the shared blur (buffers swapped, four rows at once without
        clamps inside), JPEG (chroma loops parallel, planes kept, DCT vectorised in the same
        summation order), mosaic (averages once per cell, output parallel, distances kept),
        dither (power-of-two divisions as exact multiplies, three error rows kept, ordered
        matrices by mask), chem (its movement map once per pixel), conv3 (non-zero taps once per
        frame, planes into kept buffers), text (sampling only where its canvas lands). Checked
        besides the goldens with `golden_params` over 98 settings × 2 systems (every blur,
        mosaic, dither, conv3 preset, JPEG quality / chroma / corruption, Afterglow phosphor,
        tube and halation, text layout). Not reached: the colour kernels, sort's statistics,
        3D shape, shadow, feedback, the `pxk!` kernels, the scan processor's drawn lines.
     c. Batch 6 (part), the owner's approved items in mastered modules (1–9 of 11): the LaserDisc
        and VCR filter redesigns evaluating the response once per frequency point (the knob-drag
        stutter), the LaserDisc's noise table from a kept white noise written in place, its
        demodulator fused per chunk, dropout flags kept with clean chunks skipped, RF band-pass's
        two outputs in one pass, emphasis IIR in one tap pass and the de-emphasis into its output;
        the VCR's decimating luma filter reading its history only in the first chunk; the coax's
        hum / peak / rails in one parallel pass; the Cable TV plant's AGC means in parallel, its
        output written in place; the satellite's hop buffers kept per thread. A test keeps the
        previous filter code as the reference. Checked besides the goldens with 34 runs old
        against new changing knobs mid-run (LaserDisc position, tilt, EQ, C/N, CAV still, scan;
        VCR formats, 2× oversampling, age and head-wear steps; coax hum and equaliser; Cable TV
        plant AGC modes and detectors; satellite audio modes). Not reached: the coax all-pass
        overlap (7a), the SDR's parameter lookups (10), the faces (11).
     d. Merged: both goldens, the settings and the mastered runs the same; tests pass (the
        pipeline's screen tests run one at a time — run in parallel two of them share the global
        lost-field counters and the 2 cores; `rf_budget_levels_cut_the_cost` fails on and off on
        both the old and new builds here, a timing ratio of a 0.1 s measurement). This VM, the
        AVX-512 build, quiet, ms/frame before the pass → now: default patch NTSC-M wall 22.4 →
        12.1 (patch 5.0 → 1.4, decode 16.0 → 9.5), PAL-B/G 27.8 → 16.4; a 720p file 46.5 → 29.5
        (Source 21.4 → 12.4); the demo patch 125 → 94 (Degrader ~20 → 5.8, Encoder 4.1 → 1.7,
        LFO 6.1 → 3.7); every module of the golden 3,641 → 2,246 ms summed.
431. (v0.8.159) Optimisation pass, part 3; the goldens fixed and the whole pass checked again.
     a. The goldens were blind to the modules' outputs: `golden_dump` and `golden_params` read
        `Inst::outs` after `Engine::run`, when the engine had already handed each output back to
        its pool after its last reader (the mixers): empty rows, the bare FNV seed (4,338 of the
        6,766 rows). They compared only the Source's and the Encoder's signals, the sound and the
        times, so the "same 6,766" of DECISIONS 429 / 430 said nothing about the modules' own
        outputs (found by the batch 7 agent). Fixed: `KEEP_OUTPUTS` (engine.rs, tests only) keeps
        every output to the end of the frame in the goldens. The pass checked again against
        v0.8.156 (before it) with the same fix (branch `verify-base`): every module's default
        outputs, NTSC-M and PAL-B/G, the same (6,766 rows, 3,832 with data — the others outputs
        nothing takes); batch 4's 98 settings × 2 systems (`golden_params`, 1,896 per-frame
        hashes) the same; through the whole chain (simtest: chain hash, raw dumps) batch 3's 130
        patches, the 34 mastered runs and batch 7's 551 settings the same. v0.8.157–159 change no
        output.
     b. Batch 7, picture modules and the SDR (bit-identical): the colour kernels (the HSV sector
        by selects, loops per line with the mode fixed), sort's statistics (a generic fold, the
        rank filter's bin followed from pixel to pixel, rows sorted in place, columns through a
        kept buffer), 3D shape (`frac1` for fmod(x, 1) of finite values, ±inf and NaN still
        through `rem_euclid`; ray slopes per column and row), shadow and feedback (borrows,
        coordinate tables, the mix pass per mode), the `pxk!` kernels by line segments, the scan
        processor decoding only the drawn points (the whole picture for Rutt/Etra or when the
        points are as many as the pixels), kept buffers (converter, ascii, mosaic's sample
        mode); the SDR (owner's item 10): parameter indices from a map made per frame, the keys
        from a table made once. This VM, ms/frame NTSC, indicative: sort median 38.8 → 21.3, 3D
        shape supersampled 47.7 → 37.9, cospal 3.6 → 0.8, rgb_colorizer tint 3.1 → 0.5, solarize
        4.7 → 2.1, wipe 8.2 → 5.1. Not done: the coax all-pass overlap (owner's 7a: the stripes
        not yet provably the same), a review of telecine, mograph and pip.
     c. Batch 5, the UI thread (pixel-identical: screenshots old against new with the live
        areas masked, 0 differing pixels; unit tests for the caches): the video picture written
        into its texture (`set_partial`: egui-wgpu keeps the texture and its bind group; a new
        size still `set`), its buffer reused and copied as premultiplied when opaque; the module
        browser's list kept per tab; the knob track from a 41-point table, the captions kept;
        `sharpen_text` and `fit` cached by the text's galley (held: its address is not reused)
        and the zoom / room; tooltips' words made only when shown; the faces (owner's item 11):
        the Cable TV plant's curves kept per module by its settings' bits and the system, the
        VCR's figures once per frame with the settings borrowed (the tracking drag written at the
        end), the RF field's data compared as text, its polygons' triangles kept by their screen
        points; the receiver's scope copied out of the output lock before it is drawn; the RF
        heatmap written in place. Main-thread CPU over 30 s, this VM, indicative: −11 to −18 %.
        Off (`settings_ui::SKIP_OUT_OF_VIEW`), the owner's call: leaving the settings lists' and
        the browser's rows out of view unbuilt — a row not built does not lay its words out, so
        letters enter egui's font atlas in another order and 33 edge pixels of other letters came
        out one level apart. Not done: titles and port labels, cable paths and bundling, maps
        rebuilt per frame, the `jacks` inserts (each 0.1 ms or less), the Controls publish (item
        8: what the pipeline sees, and when) and the Windows icon check (item 18: not testable
        here).
     d. Tests: lib 333 and its 8 screen tests one at a time, the app's 39, ntsc_base 10,
        ntsc_signal 117, ntsc_stages 130; the 41 whole-chain scenarios the same as before the
        pass.
432. (v0.8.160) The reverb rebuilt (owner, testing v0.8.159 with audio: "You need to do a
     complete overhaul of the reverb module, I tested it with audio and turns out what you did
     isn't even reverb ... redo that module and MAKE SURE it's reverb. plate, spring,
     convolution etc ... and REVERB. what we have now sounds like a speaker put inside a can of
     pepsi and then thru a flanger").
     a. The fault: the module (v0.8.140) defaulted its wires to "As audio (databend)" — their
        samples taken as 44.1 kHz audio. An audio wire runs at the video rate (14.3 / 17.7 MHz),
        so every delay came out ~325 / ~400 times too short: the plate's tank a ~1 ms loop (a
        can's ringing, combs ~1 kHz apart) whose 1 Hz modulation ran at ~325 Hz (a flanger). The
        plate itself was Dattorro's and ran right on the programme sound; it was never listened
        to on an audio wire before release.
     b. Now: every wire in real time by default (down to 48 kHz by the mean over each audio
        sample's span, reverberated, back up by linear interpolation); databend kept for
        picture wires (heavy: a frame of picture is ~11 s of such audio). Types: Hall, Room,
        Chamber, Cathedral (image-source early reflections at two listening points + a 16-line
        FDN after Jot & Chaigne 1991: Hadamard feedback, per-line high shelf from the decay time
        at low and high frequencies, input diffusers, four slowly drifting lines); Plate
        (Dattorro, decay coefficient from RT60 over its 0.725 s figure-eight × Size); Spring
        3 / 2 (two-way waveguides with stretched-all-pass dispersion after Välimäki, Parker &
        Abel 2010, transit times of Accutronics type 9 / 4 tanks, 33 / 37 / 41 ms, jittered;
        transducers ~100 Hz – 4.4 kHz); Convolution (Gardner's zero-latency partitioning: 256
        direct taps, 256-sample blocks to 8192, 4096-sample blocks after; five rooms built from
        a room model — image sources, then a diffuse tail at the level the statistical theory
        gives, 4πc/V, decaying per frequency at Eyring's RT — or a WAV of the owner's own).
        Researched first: Dattorro 1997, Jot & Chaigne 1991, Välimäki et al. 2010 (the
        stretched all-pass, M ≈ 100 sections, its group delay), Accutronics tank data (transit
        times per spring 33 / 37 / 41 ms, decay ranges 1.2–4 s), Gardner 1995.
     c. Knobs (keys kept, rule 3): the first fourteen as before — Decay now the decay time in
        seconds (0.2–20 s), Damping how much shorter the highs decay, Bandwidth the input's top
        end (200 Hz · 100^b), Time base defaulting to Real time; new at the end: Type, Impulse
        response, Width, Early refl., Low cut. A reverb saved before v0.8.160 (no "type") loads
        as the plate it was in real time, its decay coefficient as the same decay time
        (Dattorro's 0.5: 1.81 s), damping and bandwidth turned likewise (`migrate_old`).
     d. Checked (Linux, this VM; tests in `reverb/tests.rs`): each algorithmic type's decay
        time measured (T20, octave at 1 kHz) within 25 % of the knob at 1 s and 3 s; Damping 0.7
        shortens the 4 kHz decay below 0.8 × the 500 Hz one; late tails as dense as noise
        (normalised echo density > 0.75) with no short comb (autocorrelation at 0.3–25 ms <
        0.35; the fault's ~1 ms loop would be near 1); the spring's first arrival chirps (3 kHz
        before 200 Hz); a steady 1 kHz tone keeps > 95 % of its energy within ±15 Hz (no
        warble); the left-only sound gives two decorrelated sides; every type bounded at the
        knobs' ends (20 s, Size 2, diffusion 0.95, Excursion 32, 10 Hz); the convolution equal
        to the direct sum (error < 1e-4 of the peak) and without latency; the five rooms decay
        as built; WAV files (16-bit stereo, 32-bit float mono, 44.1 kHz) load, resample and
        give their decay; an impulse on an NTSC audio wire through the module decays at the knob
        (1 s) with nothing back in the first 5 ms; an old saved reverb loads as described.
        Listening files rendered for every type (drums, a plucked phrase, clicks) and their
        spectrograms looked at. Levels alike: a 2 s reverb's response energy 0.18–0.22 for every
        type. Cost in real time 6–11 ms a frame for three wires and the sound. Tests: lib 342 +
        the screen tests one at a time (`rf_governor_holds_the_cpu_cap` passes alone — a time
        cap, failed only under the full run's load), the app's 39.

433. (v0.8.161) The inspector's *Module* tab becomes *Help*: a page per module (owner: "Today
     we're overhauling the "Module" Tab ... make a proper "Wiki"/information page that the user
     can read in that TAB ... describe every option the module has ... what it does but also
     information on what that thing is ... can also use images and graphs ... rename that TAB
     "Help" ... Next to every slider's "Pin" button ... an "i" inside a circle ... brings him to
     that information tab and to that section ... resize by default the bottom section to this
     size ... FOR NOW, do only one module, update the software and then I will see how you did
     it").
     a. The page (`src/help/`): drawn by the program in the inspector, not a web page — a
        contents column (from 860 points of width) and an article at most 860 points wide: the
        module's name, a one-line tagline, its sections (headings with an accent bar, paragraphs
        with bold / italic / code marks, lists, terms beside their texts, tinted note boxes,
        framed figures with captions), then every setting in the Settings tab's order: its name;
        chips with its range, its default and its value now; what it does; its choices, the one
        in use on a tinted background; a *What it is* box for the idea behind it (written for
        someone with no analog video background); its figures. A page is static data
        (`Page`, `Setting`, `B`, `Fig`), so a page is text, not code.
     b. The Source's page (`help/source.rs`): what the module is and where it sits (a patch's
        flow drawn), how to choose what it plays (the real file extensions, the transport bar),
        its outputs (R′G′B′, BT.601 luma, the audio jacks), the framing's idea (aspect ratios
        drawn), and all 19 settings: the 22 test patterns each explained from the generator's
        own code (frequencies, levels, which move) with a gallery of the patterns as
        `pattern::test_image` draws them (NTSC, shrunk by box average on a thread of its own the
        first time the page shows) and the SMPTE bars annotated; the timing with fields drawn
        and a field-by-field chart of progressive, interlaced and 3:2 film; Fit / Fill / Stretch,
        auto-crop (a 4:3 programme pillarboxed in a 16:9 file, with and without) and the crop
        drawn from a painted scene. Every figure and claim checked against the code: the moving
        patterns (`pattern::moving`), the purity fields' 2 s, the PLUGE's ±4 %, the multiburst's
        packets per standard, the 2T's 250 / 200 ns, the AV sync's per-frame marker and 1 kHz
        beep, the tone's −12 dBFS, the programme audio's first-Source rule (`engine`), auto-crop
        with Fit sizing what is left to fill the screen (`io.rs` `auto_size`: a 2.39:1 film 1.79
        times taller), the pan's directions (`framing::place`).
     c. Every other module: its short description, a note that its page is not written yet, its
        jacks, and its settings with their ranges and choices — until the owner has judged the
        Source's page. The six modules with live figures (LaserDisc, satellite, TBC, vision mixer,
        coax, RF link) keep them, first, under *Figures now*.
     d. The **i** button: a circle with an i, 22 points beside each row's pin in the Settings tab
        (`settings_ui::info`, `Extra::help`), hover text "Help: what this setting does and what it
        is". A click switches to Help, scrolls the article to the setting's entry (egui's
        animated scroll), lights it (an accent outline and tint fading over 1.8 s) and brings its
        contents entry into view. The contents' entries do the same for their sections.
     e. The inspector opens 320 points tall (the owner's screenshot), from 260 — which it never
        showed: egui keeps a bottom panel's first height, taken while the window is still small
        at start, so it began at its 160-point minimum. Until the panel has had its height once,
        a panel cut short in a window with room for it is made again under a new name
        (`App::insp_gen`); after that the owner's dragging is kept for the session (egui's state
        is not saved between runs).
     f. Checked (Linux, this VM, screenshots at 1920 × 1100 under Xvfb / lavapipe): the panel at
        320 points from the start; the whole Source page scrolled through at a tall inspector;
        the contents' links; the i buttons of Timing, Framing and Crop right (scrolled, lit, the
        contents entry brought into view); a module without a page (Encoder). Inter has every
        character the page uses (checked with fontTools); "ⓘ" is not in it, so the text names
        "the round i button" and the button is painted. Clippy on the program: clean for these
        files; `lumafx.rs`'s loop over a module's inputs, empty for one without inputs, now
        allowed by name (`reversed_empty_ranges`, a lint that stopped clippy; no code change).

434. (v0.8.162) The Generators' help pages, the figures every page can use, and the inspector's
     height done right (owner, after v0.8.161: "you did great anyway despite not obeying, so now
     go and do all the modules").
     a. The inspector (DECISIONS 433e was wrong about the cause): egui 0.37 stores a bottom
        panel's height as the height of what it drew (`PanelState` = the frame's rect: the
        content, at least the minimum), so a module with a few settings shrank the inspector
        and it stayed small for the next module — what the owner had to drag up every time.
        v0.8.161 made the panel again under a new name while it was short of 320 points:
        with a short page shown (no module selected, or a module of few settings selected
        first) that happened every frame, and the inspector's tabs and rows took no clicks
        (found taking the Generators' screenshots: Help did not open). Now the content fills
        the panel (`set_min_height` of its height): 320 points at start, then the owner's
        drag, whatever is shown; one name.
     b. Figures as data (`help/figs.rs`): `Chain`, `Plot`, `Pics` (DECISIONS 433a's page model
        otherwise as it was, plus `Page::jacks` — every jack with what it carries, shown as a
        "Jacks" section — and `Page::also`, shared setting tables, and `#` in a key for any
        number, for the modules with repeated settings). The Settings section now says what a
        pin does for every module (README *Patch bay*, knobs): per sample, or once per frame
        from the signal's mean for the whole-frame modules (`Desc::modulatable`).
     c. The twelve Generators, every setting and jack, from their code (`gen.rs`,
        `colorgen.rs`, `adsr.rs`, `digital.rs` `chemical`, `newfreq.rs` `pll`), with figures
        that follow the knobs where the module is simple enough to draw by its own arithmetic:
        the six ramps (with Repeat, Phase, Invert), a 525-line line's sync / burst / active /
        H-ramp timing (`standard.rs`), the colour field with the colour picked, the Oscillator's
        and the LFO's waves, the ADSR as the settings make it, the four noises, the six shapes
        and the one chosen, the Waveform generator's four directions, the Polarizer's bars /
        rings / diamonds / squares / spiral / now, the chemical oscillator's and the PLL's loops.
        Checked against the code while writing: the Oscillator's Amplitude is peak to peak
        (`off ± amp/2`), the LFO's a peak (`off + amp`); the Noise's values run from Offset to
        Offset + Amplitude; a Polarizer's positive Speed moves rings inward; the ADSR's
        exponential attack aims at 120 % and arrives at the peak at Attack, its decay and
        release are 98 % done at their times (e^−4).
     d. Checked (Linux, Xvfb): every Generator's page opened and scrolled, its figures looked
        at; the inspector at 320 points with nothing selected, with a five-setting module
        selected (Help opens), the Source's page as before.

435. (v0.8.163) Help pages for the Colour, Mixers, Processors, Spatial, Time, Digital FX, Text,
     Visualisers and Motion graphics modules, the I/O modules but the TV and the Decoder, the
     picture devices, the line devices, the Time-base corrector and the Vision mixer (owner:
     "now go and do all the modules").
     a. 90 pages (104 written in all): every setting with what it does (and *What it is* for the
        ideas a newcomer needs: chroma subsampling, impulse responses, phosphors…), every choice
        by the name the module gives it, every jack. Written from each module's code and the
        README, facts checked there (corrections found while writing: the Spectrum bands' Lowest
        band from is a lower edge; the Filter's text had 26 cycles where the code gives about
        53; a field of the Delay is 262.5 lines, so the delayed picture also moves half a line
        sideways; the 625-line sample rate is 17.75 MHz, not 17.7).
     b. A test (`help::tests::pages_cover_their_modules`) checks every written page against its
        module: each setting written, each choice written under its exact name (so the page can
        mark the one in use), no entry for a setting or jack the module does not have, each jack
        written. It found 153 choices written only in prose on the earlier pages (Envelope
        follower, Spectrum bands, Pitch follower, Cosine palettes, Graphical EQ, Phaser, PLL…):
        all are now listed one by one.
     c. Figures the module draws itself: `Fx` runs a new module's picture effect (`PicFx`, through
        `PicFx::effect_mut`, the only change to a module for this) on a 720 × 480 test picture;
        `Run` runs a module's `process` on raster frames as the engine would (inputs as raster
        signals, outputs read back), for the sample-by-sample modules (Transform, Scroll,
        Displace, Motion blur, the luma processors, Moiré, Tunnel, Colour background, Pattern
        wipe). A figure is then what the module does, not a drawing of it. Elsewhere the figures'
        functions mirror the code (the CCD's delays, the echo's head train with Intensity, the
        reverb's decay, the chorus's sweeps, the phosphors' decay laws from `phosphor::SCREENS`,
        the wipe patterns by `lumafx::pattern`, the band palettes by `lumafx::palette`, the
        folds by `lumafx::fold`: these three now `pub` for the help, unchanged).
     d. The Vision mixer's wipe figures are drawn by the mixer's own wipe generator, wipe and key
        mask: `switcher::WipeFig` (new, public, not used by the stage) asks them place by place,
        what `Wg::line`, `Switcher::wipe` and `Switcher::masked` make there; a test
        (`the_help_figure_is_the_generator`) checks it against `Wg::line` for every pattern, plain
        and with every modifier turned. The mixes (mix, additive, NAM) and the keys' figures use
        the mixer's sums on RGB pictures (the chroma key's `K = X − |Y|·cot(α/2)` on U, V,
        normalised to the 75 % bars' green). Written from the code: the chroma key's default hue
        241° is green (the 75 % green bar's vectorscope angle), not blue (347°).
     e. A chain of boxes sized every box alike (64–150 points): seven boxes in a narrow panel
        broke words inside ("Composit e", "Modulato r"). Each box is now at least its longest
        word wide, then its whole label, the rest to the gaps and the boxes; the type goes down
        to 10 points, then the chain takes two rows.
     f. Checked (Linux, Xvfb): every new page opened in the Help tab and its first screen looked
        at, the figures among them (the module-drawn ones with the modules' defaults); the
        coverage test passes for all 104 pages. The pages still to write (TV, Decoder, VCR,
        LaserDisc, RF link, CATV, Satellite, SDR, RF field) are the next release's work, not
        deferred: the test lists them with their settings (`HELP_TODO=1`).

436. (v0.8.164) Help pages for the last nine modules: the VCR, LaserDisc, Satellite FM link, Cable
     TV plant, RF link, TV, Decoder, SDR and RF field (owner: "now go and do all the modules").
     Every module now has its page (113).
     a. The TV and the Decoder share the receiver's 113 settings in one table (`rx::RECEIVER`,
        each page's `also`); the TV adds its three (Show picture, the composite out's VBI data and
        colour). The SDR's and the RF field's numbered settings and jacks are written once each with
        `#` keys (`v#_mod`, `rx#_bw`; the jacks `v#`, `p#`); their transmitters' and receivers'
        groups carry no group text (it would repeat at every one of their headings).
     b. Figures from the modules' own functions where there is one: the CATV's operating window
        (C/N, C/CTB, C/CSO over the amplifiers' level) by `catv::figures_at`; the RF link's channel
        (the transmitter's VSB filter and the receiver's IF curve with the IF coils as set) by
        `rf::link_curves` (new, public, not used by the stage: `vsb_response`, `if_response` and
        `if_align` as `design_if` uses them) and its C/N against the aerial level by
        `rf::ktb_dbuv` with `front_end_cnr`'s rule; the RF field's environment noise by
        `rf::worker::ENV_NOISE` (ITU-R P.372); the waterfall's and the heatmap's colour scales by
        `viz::grad_rgb`. A graph whose curve is flat at the defaults (the receiver's sharpness, 0
        by default) also draws the setting at a telling value (at 1) beside the curve for the
        settings now. Drawn figures say they are drawn (the LaserDisc's and the VCR's recorded
        spectra, the disc's CAV / CLV frame starts, the tape's tracks and the head's path with the
        tracking settings, the SDR's transmitter plan, the satellite's baseband); formulas
        mirrored from the code where it has no function to call (CCIR 405's network, the
        dispersal triangle, the receiver's aperture corrector, the 2D world's spreading against
        Friis, the demodulators' axes).
     c. Written from the code and the README, facts checked there (e.g. the receiver's I/Q axes
        at 123° / 33°, the satellite's pre-emphasis: the brightness deviates 3.2 to 3.5 times less
        and the colour about 1.4 times more than the set deviation, the LaserDisc's dropout
        compensator from two lines above).
     d. Checked (Linux, Xvfb): every new page opened in the Help tab and scrolled through, its
        figures looked at with the modules' defaults; the coverage test passes for all 113 pages
        and lists no module without one.

437. (v0.8.165) The speed slider and CRTX's slow-down (owner: "I don't like how the speed slider
     is linear/exponential … it's not smooth when you slow things down. it should act how the
     speed slider acted in the original CRTX program … not halved every click"; "I want that
     slider to not follow raw mouse input but like every other UI elements … such as knobs that
     it lags behind the mouse a bit"; "there is a bug in CRTX when we slow down time the entire
     screen flashes white").
     a. The CRT app's *Tube speed* (read in the CRT Simulator's folder, nothing changed there):
        `egui::Slider::new(&mut time_scale, 0.0002..=1.0).logarithmic(true)` at egui 0.36's
        defaults — 100 points wide, the thumb (18 / 2.5 = 7.2) taking 14.4 — so ln 5000 over
        85.6 points, the speed × 1.104 a point; the tube's time each frame the real time × it.
        NTSC Synth's was as exponential but 1/1000000 … 1 over 94 points (× 1.158 a point: half
        the speed in 4.7 points), its value a whole divisor (1/1×, 1/2×, 1/3×). Now its track is
        139 points long (`topbar::SPEED_LEN` 145, at the bar's scale): the CRT app's rate along
        it, the whole range kept (the 2D screen's beam pixel by pixel at 1/100000); the value
        shows the divisor in three figures (`speed_text`).
     b. The glide: `ui_kit::Slider::glide(tau)`, the knobs' critically damped spring
        (`patch_ui::KnobAnim`) on the track's position — the speed eases exponentially — with
        their *Knob glide* time (Patch settings, 70 ms by default; 0: straight to the pointer).
        The track's press and drag set where it glides to; the value field's drag moves that
        target (the field shows it while dragged); a value typed in, the *Real time* button or a
        preset take at once and end the glide. Other sliders are unchanged (they glide only
        when built with it).
     c. The flash: the renderer took the slowing from the drawn tube time against the real time,
        smoothed over a third of a second (v0.8.119, DECISIONS 325, against flashes with lag),
        for the eye's time constant and its share of the picture, while the exposure
        (`ntsc_crtx::exposure_time`, dt · speed^−0.45) followed the speed at once: after a
        slow-down the eye still held full speed's light — kept as energy, its time constant still
        long — and the picture showed it ÷ the slow exposure. A CPU mirror of beam.comp's and
        resolve.comp's arithmetic (`crt_gpu` `slowing_down_does_not_flash`: dots lit once a
        field of tube time, P22 red, the eye's share of each landing and of the stored light)
        gives the brightest 10 frames after a sudden slow-down at 3.1 × the light before (to
        1/10), 12.3 × (1/100), 44.6 × (1/1000) — 2.2, 8.7 and 38 × glided — and in PAL (two
        frames a field) 1.66 × gliding to 1/2 (the eye's light there was twice the frames').
        Now: (1) the slow-motion look follows the host's speed itself, at once
        (`RenderInput::speed`, `slow_look`: a frame left short or catching up is still no slow
        motion, as v0.8.119 wanted); (2) resolve.comp keeps the eye's held light as a rate (what
        a frame adds ÷ its time constant), so a change of speed neither brightens nor dims what
        it holds; (3) that light shows at speed^0.45 (`phos.z`, `SLOW_EXPOSURE`), the brightness
        a frame's own light has at that speed, not ÷ the exposure — the two agree at every speed
        and frame rate —, times the eye's time constant over its unclamped one below its 1 µs
        floor (from about 1/16000 down in NTSC, where it holds longer and its light showed that
        much brighter: kept, the slowest speeds look as before). The same cases: never above the brighter of the steady levels before and
        after (to 1/10, 1/100, 1/1000, stepped or glided, back up to real time, PAL). At a steady
        speed in NTSC (eye persistence 2 fields) the picture is as before; PAL's slow motion is
        half as bright as before (as bright as its frames), and another eye persistence no
        longer changes the brightness, only the trail. The SPIR-V rebuilt with glslang 15.1
        (`compile.sh`), which reproduces every other checked-in binary byte for byte.
     d. The tube's frame clock was re-anchored at every change of the speed (`FrameClock::retune`):
        gliding, every frame — each waited a whole slot from wherever the last had ended and drew
        one slot: frames late, the picture stuttering while the speed moved. Now only a change
        of the frame rate re-anchors it; the speed only scales the drive a slot takes.
     e. Checked (Linux): `slowing_down_does_not_flash`; `a_gliding_slider_eases_to_the_pointer`
        and `a_gliding_slider_field_drag_eases` (the real widget in an egui context, a press and
        a drag simulated: the value between where it was and the pointer the first frame, never
        past it, within 5 % after half a second, exactly there when the glide ends; the field's
        drag trails and ends where the drag puts it); `the_speed_reads_in_three_figures`; the
        top bar under Xvfb at 1920 × 1100 (the longer slider, a press mid-track caught on its
        way at 1/359× towards 1/1000, the slowed controls after). CRTX itself was not run: no
        GPU with ray tracing here.
438. (after v0.8.165, pull request #2 by BlueJayLouche) Live video in and out: NDI, Spout
     (Windows), Syphon (macOS), cameras and V4L2 (Linux), through his `rustjay-io`
     (`src/external_io.rs`).
     a. Its controls made the program's own, in sections of their own: *Live inputs* (the
        Source) and *Live outputs* (the Audio / record tab). The Source's live input is a group
        well after its first settings (`settings_ui::section`, and `section_row`: a setting's row
        with the pin's place left empty and an ⓘ; `choice`; `action`: a button where the fields
        start, its status after it; `patch_ui::live_inputs`):
        *Live input* (None, the sources found, the one playing even when the last search did not
        find it) and *Sources* (Refresh: not searched yet, searching…, none found, N found). Its ⓘ
        opens the Help page's new *Live inputs* section. The Audio / record tab's outputs are
        that tab's switch rows, each with its name in a field row under it (`App::live_outputs`;
        `ExternalVideo::apply` and `errors`: the library draws nothing). The line beside the
        Source's buttons shows a live input's name (`SourceSpec::label`), not its data.
     b. `rustjay-io` and `rustjay-core` 0.2.0 are built from a copy in `external/rustjay`: their
        crates.io packages (the same files as rustjay-engine commit a4eb763, which was reviewed;
        no code changed, rustjay-io's own 57 Windows warnings allowed in its `Cargo.toml`), through
        `[patch.crates-io]`, so the build needs nothing from their author. The
        rule (`external/README.md`): outside code the program needs that is not an ordinary
        crates.io library is copied into `external/<name>/` with its origin, changes and licence.
        Ordinary crates.io libraries stay pinned in `Cargo.lock`: a published version cannot be
        deleted.
     c. Licences: `licenses/rust-crates.md` made again with cargo-about (the pull request's
        libraries were not in it; the IJG licence of `mozjpeg` / `mozjpeg-sys`, which the camera
        input brings, accepted). THIRD_PARTY_NOTICES: the Independent JPEG Group statement the
        IJG licence asks for, and the NDI trademark notice. BUILDING.md: the macOS sections of
        pull requests #1 and #2 made one; live video's run-time needs under *Live video*.
     d. Known: the Windows exe now imports Media Foundation (`mf.dll`, `mfplat.dll`,
        `mfreadwrite.dll`: nokhwa's camera backend), so it does not start on Windows N editions
        without the Media Feature Pack. rustjay's camera capture decodes every image as YUYV,
        though it may open a camera in MJPEG or NV12.
     e. Checked: the Linux build run under Xvfb (the sections, Refresh, the menu, the ⓘ, the
        tabs); the Windows release build compiled (34.08 MB; v0.8.165's 33.03 MB). macOS not
        compiled.
