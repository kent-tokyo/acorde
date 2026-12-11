#!/usr/bin/env node
// Read AlphaTex with an installed alphaTab, write the same score as a GP7 file (Gp7Exporter) and
// alphaTab's own MIDI (MidiFileGenerator), so acorde can be compared on identical input.
// Usage: node scripts/alphatab_tex_to_gp_and_midi.mjs INPUT.atex OUTPUT.gp OUTPUT.mid
// Run it from a directory where `npm i @coderline/alphatab@1.9.0` was installed.
import fs from 'node:fs';
import * as alphaTab from '@coderline/alphatab';
const settings = new alphaTab.Settings();
const tex = fs.readFileSync(process.argv[2], 'utf8');
const score = alphaTab.importer.ScoreLoader.loadAlphaTex(tex, settings);
fs.writeFileSync(process.argv[3], new alphaTab.exporter.Gp7Exporter().export(score, settings));
const midiFile = new alphaTab.midi.MidiFile();
const handler = new alphaTab.midi.AlphaSynthMidiFileHandler(midiFile, true);
new alphaTab.midi.MidiFileGenerator(score, settings, handler).generate();
fs.writeFileSync(process.argv[4], midiFile.toBinary());
console.log(JSON.stringify({ bars: score.masterBars.length, tempo: score.tempo }));
