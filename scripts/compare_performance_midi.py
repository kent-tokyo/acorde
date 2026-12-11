#!/usr/bin/env python3
"""List note attacks, lengths, velocities and pitch-bend ranges of two MIDI files side by side.

Usage: python3 scripts/compare_performance_midi.py ALPHATAB.mid ACORDE.mid  (needs `mido`).
"""
import sys, json, mido
def load(path):
    m = mido.MidiFile(path)
    tempo_map = []  # (tick, us_per_beat)
    evs = []
    for tr in m.tracks:
        t = 0
        for msg in tr:
            t += msg.time
            if msg.type == 'set_tempo': tempo_map.append((t, msg.tempo))
            evs.append((t, msg))
    tempo_map.sort()
    def secs(tick):
        s, last_t, us = 0.0, 0, 500000
        for tt, tu in tempo_map:
            if tt > tick: break
            s += (tt - last_t) * us / 1e6 / m.ticks_per_beat; last_t, us = tt, tu
        return s + (tick - last_t) * us / 1e6 / m.ticks_per_beat
    notes, open_, bends, rng = [], {}, {}, {}
    rpn = {}
    for t, msg in sorted(evs, key=lambda e: e[0]):
        if msg.type == 'control_change':
            c = msg.channel
            if msg.control in (101, 100): rpn[(c, msg.control)] = msg.value
            if msg.control == 6 and rpn.get((c,101)) == 0 and rpn.get((c,100)) == 0: rng[c] = msg.value
        if msg.type == 'pitchwheel': bends.setdefault(msg.channel, []).append((secs(t), msg.pitch))
        if msg.type == 'note_on' and msg.velocity > 0:
            open_.setdefault((msg.channel, msg.note), []).append((secs(t), msg.velocity))
        elif msg.type in ('note_off', 'note_on'):
            lst = open_.get((msg.channel, msg.note))
            if lst:
                s, v = lst.pop(0); notes.append(dict(ch=msg.channel, key=msg.note, start=round(s,3), dur=round(secs(t)-s,3), vel=v))
    for n in notes:
        r = rng.get(n['ch'], 2) * 100
        vals = [p for (s, p) in bends.get(n['ch'], []) if n['start'] - 1e-4 <= s < n['start'] + n['dur'] - 1e-4]
        n['bend_cents'] = [round(min(vals)/8192*r), round(max(vals)/8192*r)] if vals else [0, 0]
        n['bend_msgs'] = len(vals)
    return sorted(notes, key=lambda n: (n['start'], n['key']))
a, b = load(sys.argv[1]), load(sys.argv[2])
print(json.dumps({'alphatab': a, 'acorde': b}, indent=0))
