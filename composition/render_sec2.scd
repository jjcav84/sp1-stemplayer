
// section render — 2 — bars 24..32-1
s.boot;
s.waitForBoot {
	var drumsBus = Bus.audio(s, 2);
	var bassBus = Bus.audio(s, 2);
	var padsBus = Bus.audio(s, 2);
	var leadBus = Bus.audio(s, 2);
	var buses = [drumsBus, bassBus, padsBus, leadBus];
	var det25 = 2.pow(-25/1200);
	var det8 = 2.pow(8/1200);
	var kickamps, snaramps, hatamps, percamps;
	var bassroot, bassnotes, bassamps, padprog, padamps, bassslide, basssus, snarfqs, bellseq, bellfreq;
	var zapseq, zapfreq;
	var bufs, recs;
	var barstart = 24, barend = 32;
	var nbars = barend - barstart;
	var seclen = nbars * 4.0 * (60.0/112.0);
	var t = TempoClock(112/60);

	"~/sp1-hacking/instruments.scd".standardizePath.load;
	s.sync;

	SynthDef(\apxdisk, { |out=0, bufnum=0, in=0|
		DiskOut.ar(bufnum, In.ar(in, 2));
	}).add;
	s.sync;

	bufs = buses.collect { |b, i|
		var buf = Buffer.alloc(s, 65536, 2);
		buf.write("/tmp/sp1stem" ++ (i+1) ++ "_2.wav", "wav", "float", 0, 0, true);
		buf
	};
	s.sync;
	recs = buses.collect { |b, i| Synth(\apxdisk, [\bufnum, bufs[i].bufnum, \in, b.index]) };
	s.sync;

	~sect = { |bar|
		case
		{ bar < 8 } { \intro }
		{ bar < 24 } { \grooveA }
		{ bar < 32 } { \breakA }
		{ bar < 48 } { \grooveB }
		{ bar < 56 } { \breakB }
		{ bar < 72 } { \peak }
		{ bar < 80 } { \repr }
		{ \outro };
	};

	// ---- full-song arrangement arrays (96 bars), sliced to this section ----





	// ---- RDJ drum engine: explicit events in continuous time, not a grid ----
	// events: [time_in_beats, amp, fq] — sorted then delta-encoded per instrument
	~mkevts = { |barstart, barend|
		var kevents = [], sevents = [], hevents = [];
		(barstart..(barend - 1)).do { |b|
			var sct = ~sect.(b);
			var h = ((b * 37 + 11) % 16);
			var h2 = ((b * 53 + 7) % 13);
			var bt = (b - barstart) * 4;
			var base = case
				{ sct == \intro } { 0.72 }
				{ sct == \breakA } { 0.6 }
				{ sct == \breakB } { 0.52 }
				{ sct == \outro } { 0.75 }
				{ sct == \peak } { 0.98 }
				{ 0.9 };
			var on = (b >= 8) && (b < 88) && (sct != \breakB) && (sct != \breakA);
			var half = (sct == \outro);
			var rush = ((b + 1) % 8) == 0;
			// KICK: quarters with microtiming jitter (+-10ms-ish in beats), flams, ghosts
			4.do { |q|
				var jit = (((h + q * 5) % 7) - 3) * 0.008;
				var amp = [1.0, 0.84, 0.92, 0.82][q] * base;
				kevents = kevents ++ [[bt + q + jit, amp]];
				// flammed kick: grace hit 30ms before on hashed beats
				if(((h + q) % 11) == 4) {
					kevents = kevents ++ [[bt + q + jit - 0.06, amp * 0.35]];
				};
			};
			// ghost doubles off-grid
			if(h > 10) { kevents = kevents ++ [[bt + 1.5 + (h2 * 0.004), base * 0.3]] };
			if((h % 7) == 3) { kevents = kevents ++ [[bt + 2.75, base * 0.26]] };
			// SNARE: backbeat with flam grace notes — the drummer signature
			if(on) {
				var a2 = if(half) { 0.42 } { 0.58 };
				var a4 = if(half) { 0.38 } { 0.52 };
				// beat 2: grace + main
				sevents = sevents ++ [[bt + 1 - 0.045, a2 * 0.35, 176]];
				sevents = sevents ++ [[bt + 1, a2, 188]];
				// beat 4
				sevents = sevents ++ [[bt + 3 - 0.04, a4 * 0.3, 180]];
				sevents = sevents ++ [[bt + 3, a4, 196]];
				// displaced ghosts
				if((h % 5) == 2) { sevents = sevents ++ [[bt + 1.75, 0.22, 205]] };
				if((h % 9) == 4) { sevents = sevents ++ [[bt + 3.5 + 0.02, 0.17, 171]] };
				// buzz: quick triplet-feel stutters on hashed bars
				if((h % 6) == 1) {
					sevents = sevents ++ [[bt + 2.5, 0.2, 200], [bt + 2.58, 0.15, 207], [bt + 2.66, 0.11, 214]];
				};
			};
			// the rush: ACCELERANDO roll — shrinking intervals, climbing pitch
			if(rush && on) {
				var ints = [0.5, 0.42, 0.34, 0.27, 0.21, 0.16, 0.12];
				var pos = bt + 1.5;
				var amps = [0.28, 0.3, 0.33, 0.37, 0.42, 0.48, 0.58];
				var pitches = [182, 188, 195, 203, 212, 222, 234];
				ints.do { |iv, j|
					pos = pos + iv;
					sevents = sevents ++ [[pos, amps[j], pitches[j]]];
				};
			};
			// HATS: swung 16ths with microtiming + occasional 32nd bursts
			16.do { |st|
				var isoff = (st % 2) == 1;
				var swing = if(isoff) { 0.055 } { 0.0 };
				var jit = (((h + st * 3) % 5) - 2) * 0.006;
				var damp = if(sct == \breakB) { 0.1 } { if(sct == \breakA) { 0.14 } { 0.24 } };
				if(((st % 2) == 0) || (damp > 0.12)) {
					hevents = hevents ++ [[bt + (st * 0.25) + swing + jit, damp * (0.7 + ((h + st) % 4) * 0.12)]];
				};
				// 32nd double burst on hashed bars
				if(((h + st) % 23) == 5) {
					hevents = hevents ++ [[bt + (st * 0.25) + 0.125, damp * 0.5]];
				};
			};
		};
		[kevents, sevents, hevents]
	};

	~deltaEncode = { |events|
		var sorted = events.sort { |a, b| a[0] < b[0] };
		var durs = [], amps = [], fqs = [], prev = 0.0;
		if(sorted.isEmpty) {
			[[4], [0], [190]]
		} {
			sorted.do { |e, idx|
				durs = durs ++ [(e[0] - prev).max(0.0001)];
				prev = e[0];
				amps = amps ++ [e[1]];
				if(e.size > 2) { fqs = fqs ++ [e[2]] };
			};
			[durs, amps, fqs]
		}
	};

	~deltaEncodeE = { |events|
		var sorted = events.sort { |a, b| a[0] < b[0] };
		var durs = [], prev = 0.0;
		if(sorted.isEmpty) {
			[[4], [[0, 0, 1, 0]]]
		} {
			sorted.do { |e|
				durs = durs ++ [(e[0] - prev).max(0.0001)];
				prev = e[0];
			};
			[durs, sorted]
		}
	};

	~violence = { |kevents, sevents, hevents, barstart, barend|
		var stutters = [], revs = [];
		(barstart..(barend - 1)).do { |b|
			var sct = ~sect.(b);
			var h = ((b * 37 + 11) % 16);
			var bt = (b - barstart) * 4;
			var isgroove = (sct == \grooveA) || (sct == \grooveB) || (sct == \peak);
			var isbreak = (sct == \breakA) || (sct == \breakB);
			// back-half dropout — the floor falls out, hats keep rolling
			if(isgroove && ((h % 8) == 3) && ((b % 8) > 1)) {
				kevents = kevents.reject { |e| (e[0] >= (bt + 2)) && (e[0] < (bt + 4)) };
				sevents = sevents.reject { |e| (e[0] >= (bt + 2)) && (e[0] < (bt + 4)) };
			};
			// machine-gun stutter edit — beat 4 replaced by amen-slice retriggers
			if(isgroove && (((b + 2) % 8) == 0)) {
				kevents = kevents.reject { |e| (e[0] >= (bt + 3)) && (e[0] < (bt + 4)) };
				sevents = sevents.reject { |e| (e[0] >= (bt + 3)) && (e[0] < (bt + 4)) };
				8.do { |j|
					stutters = stutters ++ [[bt + 3 + (j * 0.125), 0.18 + (j * 0.05), 1.0 + (j * 0.05), (h + j) % 8]];
				};
			};
			// reverse cymbal swelling into the next section's downbeat
			if(b == (barend - 1)) {
				revs = revs ++ [[bt + 1.4, 0.5, 2.0, 0]];
			};
			// false-start intrusion — the groove tries to return inside a break and gets cut off
			if(isbreak && ((h % 4) == 1) && ((b % 8) >= 4)) {
				4.do { |q|
					kevents = kevents ++ [[bt + q, 0.85]];
				};
				sevents = sevents ++ [[bt + 1, 0.5, 188], [bt + 3, 0.45, 192]];
			};
		};
		[kevents, sevents, hevents, stutters, revs]
	};

	~devt = ~mkevts.(barstart, barend);
	~vev = ~violence.(~devt[0], ~devt[1], ~devt[2], barstart, barend);
	~kd = ~deltaEncode.(~vev[0]);
	~sd = ~deltaEncode.(~vev[1]);
	~hd = ~deltaEncode.(~vev[2]);
	~clapevts = ~vev[1].select { |e| e[1] > 0.4 }.collect { |e| [e[0] + 0.008, e[1] * 0.5] };
	~cld = ~deltaEncode.(~clapevts);
	~ste = ~deltaEncodeE.(~vev[3]);
	~rve = ~deltaEncodeE.(~vev[4]);

	~dirt = "~/Library/Application Support/SuperCollider/downloaded-quarks/Dirt-Samples/jungle/".standardizePath;
	~dirt8 = "~/Library/Application Support/SuperCollider/downloaded-quarks/Dirt-Samples/".standardizePath;
	~bkick1 = Buffer.read(s, ~dirt8 ++ "808bd/BD0050.WAV");
	~bkick2 = Buffer.read(s, ~dirt8 ++ "808bd/BD0025.WAV");
	~bsnare1 = Buffer.read(s, ~dirt8 ++ "808sd/SD0050.WAV");
	~bsnare2 = Buffer.read(s, ~dirt8 ++ "808sd/SD0025.WAV");
	~bhh = Buffer.read(s, ~dirt8 ++ "808hc/HC10.WAV");
	~boh = Buffer.read(s, ~dirt8 ++ "808oh/OH10.WAV");
	~bclap = Buffer.read(s, ~dirt8 ++ "realclaps/2.wav");
	~bcrash = Buffer.read(s, ~dirt ++ "jungle4crash.wav");
	~amendir = "~/Library/Application Support/SuperCollider/downloaded-quarks/Dirt-Samples/amencutup/".standardizePath;
	~amen = ["000_AMENCUT_001.wav", "001_AMENCUT_002.wav", "002_AMENCUT_003.wav", "003_AMENCUT_004.wav", "004_AMENCUT_005.wav", "005_AMENCUT_006.wav", "006_AMENCUT_007.wav", "007_AMENCUT_008.wav"].collect { |f| Buffer.read(s, ~amendir ++ f) };
	s.sync;

	~kick_bufs = ~kd[1].collect { |a| if(a > 0.5) { ~bkick1.bufnum } { ~bkick2.bufnum } };
	~kick_rates = ~kd[1].collect { |a, i| if(a > 0.5) { 0.96 + ((i * 3) % 3) * 0.008 } { 0.9 } };
	Pbind(\instrument, \brk, \out, drumsBus.index,
		\dur, Pseq(~kd[0], 1),
		\buf, Pseq(~kick_bufs, 1),
		\rate, Pseq(~kick_rates, 1),
		\amp, Pseq(~kd[1], 1) * 1.7,
		\pan, 0).play(t);

	~snr_bufs = ~sd[1].collect { |a| if(a > 0.28) { ~bsnare1.bufnum } { ~bsnare2.bufnum } };
	~snr_rates = ~sd[2].collect { |f| ((f / 190) ** 1.6).clip(0.8, 1.65) };
	Pbind(\instrument, \brk, \out, drumsBus.index,
		\dur, Pseq(~sd[0], 1),
		\buf, Pseq(~snr_bufs, 1),
		\rate, Pseq(~snr_rates, 1),
		\amp, Pseq(~sd[1], 1) * 1.35,
		\decay, 0.28,
		\pan, 0.05).play(t);

	~hat_bufs = ~hd[1].collect { |a, i| if(((i * 7) % 11) == 5) { ~boh.bufnum } { ~bhh.bufnum } };
	~hat_rates = ~hd[1].collect { |a, i| 0.98 + ((i * 13) % 4) * 0.015 };
	Pbind(\instrument, \brk, \out, drumsBus.index,
		\dur, Pseq(~hd[0], 1),
		\buf, Pseq(~hat_bufs, 1),
		\rate, Pseq(~hat_rates, 1),
		\amp, Pseq(~hd[1], 1) * 1.0,
		\decay, Pseq(~hat_bufs, 1).collect { |b| if(b == ~boh.bufnum) { 0.5 } { 0.11 } },
		\pan, Pseq([-0.25, 0.2, -0.15, 0.25], inf)
	).play(t);

	~stut_sorted = ~ste[1];
	~stut_amps = ~stut_sorted.collect { |e| e[1] };
	~stut_rates = ~stut_sorted.collect { |e| e[2] };
	~stut_bufs = ~stut_sorted.collect { |e| ~amen[(e[3].asInteger) % 8].bufnum };
	Pbind(\instrument, \brk, \out, drumsBus.index,
		\dur, Pseq(~ste[0], 1),
		\buf, Pseq(~stut_bufs, 1),
		\rate, Pseq(~stut_rates, 1),
		\amp, Pseq(~stut_amps, 1) * 2.0,
		\decay, 0.06,
		\pan, 0).play(t);

	Pbind(\instrument, \brk, \out, drumsBus.index,
		\dur, Pseq(~cld[0], 1),
		\buf, ~bclap.bufnum,
		\rate, 1.0,
		\amp, Pseq(~cld[1], 1) * 1.2,
		\decay, 0.4,
		\pan, 0.08).play(t);

	~rev_sorted = ~rve[1];
	~rev_amps = ~rev_sorted.collect { |e| e[1] };
	~rev_rates = ~rev_sorted.collect { |e| e[2] };
	Pbind(\instrument, \brkrev, \out, drumsBus.index,
		\dur, Pseq(~rve[0], 1),
		\buf, ~bcrash.bufnum,
		\rate, Pseq(~rev_rates, 1),
		\amp, Pseq(~rev_amps, 1) * 1.6,
		\pan, 0).play(t);


	percamps = [];
	96.do { |b|
		var sct = ~sect.(b);
		var act = (sct == \grooveB) || (sct == \peak);
		percamps = percamps ++ [0, 0, if(act) { 0.25 } { 0 }, 0, 0, if(act) { 0.18 } { 0 }, 0, 0, 0, 0, if(act) { 0.22 } { 0 }, 0, 0, 0, if(act) { 0.3 } { 0 }, 0];
	};
	percamps = percamps.copyRange(barstart * 16, barend * 16 - 1);
	Pbind(\instrument, \apxperc, \out, drumsBus.index, \dur, 0.25,
		\amp, Pseq(percamps, 1),
		\fq, Pseq([800, 940, 720, 1050, 860, 660], inf),
		\pan, Pseq([0.5, -0.4, 0.6, -0.55], inf)).play(t);

	bassroot = 33;
	bassnotes = []; bassamps = [];
	96.do { |b|
		var sct = ~sect.(b);
		var prog = [0, 0, -2, 3][b % 4];
		var act = case
			{ sct == \intro } { 0 }
			{ sct == \breakA } { if(b < 30) { 0 } { 1 } }
			{ sct == \breakB } { if(b < 55) { 0 } { 1 } }
			{ sct == \outro } { if(b < 88) { 2 } { if(b < 92) { 1 } { 0 } } }
			{ 2 };
		16.do { |st|
			var hit = case
				{ act == 0 } { 0 }
				{ act == 1 } { if(st % 4 == 0) { 1 } { 0 } }
				{ if(st % 2 == 0) { 1 } { if(st % 4 == 3) { 1 } { 0 } } };
			var oct = if((sct == \peak) && (st == 14)) { 12 } { 0 };
			bassnotes = bassnotes ++ [bassroot + prog + oct];
			bassamps = bassamps ++ [hit * if(st % 4 == 0) { 0.42 } { 0.3 }];
		};
	};
	bassslide = bassnotes.collect { |n, k| if((k % 16) == 14) { 2.0 } { if((k % 32) == 27) { 1.5 } { 1.0 } } };
	basssus = bassnotes.collect { |n, k|
		case { (k % 16) == 14 } { 0.14 }
		     { (k % 4) == 0 } { 0.09 }
		     { 0.06 }
	};
	bassnotes = bassnotes.copyRange(barstart * 16, barend * 16 - 1);
	bassamps = bassamps.copyRange(barstart * 16, barend * 16 - 1);
	bassslide = bassslide.copyRange(barstart * 16, barend * 16 - 1);
	basssus = basssus.copyRange(barstart * 16, barend * 16 - 1);
	Pbind(\instrument, \pulseplus, \out, bassBus.index, \dur, 0.25,
		\freq, Pseq(bassnotes, 1).midicps,
		\amp, Pseq(bassamps, 1),
		\slideup, Pseq(bassslide, 1), \slidedur, 0.07,
		\sustain, Pseq(basssus, 1), \voice, 0.2, \resonance, 0.35).play(t);

	padprog = [];
	96.do { |b|
		var sct = ~sect.(b);
		var ch = [[45, 55, 59, 64], [45, 55, 59, 64], [41, 53, 57, 60], [43, 55, 59, 62]][b % 4];
		var hit = case
			{ sct == \intro } { (b % 2) == 0 }
			{ (sct == \breakA) || (sct == \breakB) } { (b % 2) == 0 }
			{ sct == \outro } { (b % 2) == 0 }
			{ true };
		padprog = padprog ++ [if(hit) { ch } { \rest }];
	};
	padamps = [];
	96.do { |b|
		var sct = ~sect.(b);
		padamps = padamps ++ [case
			{ sct == \intro } { 0.38 }
			{ (sct == \breakA) || (sct == \breakB) } { 0.26 }
			{ sct == \outro } { 0.32 }
			{ sct == \peak } { 0.55 }
			{ 0.5 }];
	};
	padamps = padamps.copyRange(barstart, barend - 1);
	padprog = padprog.copyRange(barstart, barend - 1);
	Pbind(\instrument, \juno, \out, padsBus.index, \dur, 4,
		\freq, Pseq(padprog, 1).collect { |x| if(x == \rest) { \rest } { if(x.isArray) { x.collect { |n| n.midicps * det25 } } { x.midicps * det25 } } },
		\attack, 0.35,
		\cutoff, 1500, \lfoamt, 0.3, \lforate, 0.08, \chorusmix, 0.4,
		\sustain, 2.4, \voice, Pseq(padamps, 1), \resonance, 0.35).play(t);

	zapseq = Array.fill(768, \rest);
	[[64, [57,60,64]], [84, [59,62,64]], [96, [57,60,64]], [102, [59,62,66]],
	 [112, [53,57,60]], [118, [57,60,62]], [128, [57,60,64]], [150, [59,62,64]],
	 [160, [53,57,60]], [182, [57,60,64]]].do { |h| zapseq[h[0]] = h[1] };
	[256, 262, 272, 278, 288, 294, 304, 310, 320, 326, 336, 342, 352, 358, 368, 374].do { |sl, j|
		zapseq[sl] = [[57,60,64], [59,62,66], [53,57,60], [55,59,62]][j % 4];
	};
	zapseq[384] = [57,60,64];
	40.do { |j|
		var sl = 448 + (j * 4) + [0, 3][j % 2];
		zapseq[sl] = [[57,60,64], [59,62,66], [53,57,60], [57,60,62], [55,59,62], [52,55,59]][j % 6];
	};
	[576, 582, 592, 598, 608, 614, 624, 630].do { |sl, j|
		zapseq[sl] = [[57,60,64], [59,62,66]][j % 2];
	};
	zapseq[640] = [57,60,64]; zapseq[672] = [53,57,60]; zapseq[704] = [57,60,64];
	zapfreq = zapseq.collect { |x|
		if(x == \rest) { \rest } {
			if(x.isArray) { x.collect { |nn| nn.midicps * det8 } } { x.midicps * det8 }
		}
	};
	bellseq = Array.fill(768, \rest);
	[[64,81],[76,84],[88,79],[96,76],[112,81],[124,79],[136,84],[148,76],
	 [256,81],[268,79],[280,84],[292,88],[304,86],[316,84],[328,79],[344,81],
	 [456,81],[468,84],[480,88],[492,86],[504,84],[516,91],[528,88],[544,86],[560,84],
	 [576,81],[588,79],[600,76],[616,81]].do { |h| bellseq[h[0]] = h[1] };
	bellfreq = bellseq.collect { |x| if(x == \rest) { \rest } { x.midicps * 2.pow(7/1200) } };
	bellfreq = bellfreq.copyRange(barstart * 8, barend * 8 - 1);
	Pbind(\instrument, \bell, \out, leadBus.index, \dur, 0.5,
		\freq, Pseq(bellfreq, 1),
		\amp, 0.16, \sustain, 1.9, \bright, 0.5,
		\pan, Pseq([-0.3, 0.25, -0.15, 0.3], inf)).play(t);

	zapfreq = zapfreq.copyRange(barstart * 8, barend * 8 - 1);
	Pbind(\instrument, \juno, \out, leadBus.index, \dur, 0.5,
		\freq, Pseq(zapfreq, 1),
		\attack, 0.004, \chorusmix, 0.3,
		\cutoff, 900, \fenvamt, 3800, \fenvdec, 0.16,
		\sustain, 0.35, \voice, 0.45).play(t);

	("SECTION-2-PLAYING").postln;

	SystemClock.sched(seclen + 1.0, {
		recs.do { |r| r.free };
		bufs.do { |b| b.close; b.free };
		("SECTION-2-DONE").postln;
		SystemClock.sched(0.5, { s.quit; 0.exit; nil });
		nil;
	});
};
