"""Verification of measurement and aggregation rules; no production profiles."""
from http.client import HTTPConnection
from contextlib import redirect_stdout
from io import StringIO
from itertools import count, product
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from unittest.mock import Mock, patch
from urllib.parse import urlsplit

from check_background import activity, growth, handle_growth
from config import BROWSERS, PAGES_PER_SCENARIO, check_visibility, one_visible_page, reset_profile
from check_native import enough_memory, player_result, sample_playback, steady_window
from fixtures import Lab
from gpu import grouped
from diagnostics import (confirm_resume, prepare, resources, resume_state, resume_summary,
                         tab_point, video_logs)
from report import RESTING_CPU_LIMIT, aggregate, export, first_completed, labels_for, percentile, p95_of, read_sources, resting_cpu_verdict, validate
from run import EXTRA_SCENARIOS, SCENARIOS, baseline, schedule, startup_sample
from uso import summarize
from winjob import Job, SessionDisplay, reserves_mib, session_display


class ProtocolTests(TestCase):
    def test_windows_handles_omit_startup_and_need_a_long_enough_recording(self):
        rows = [{"t": t, "handles": 9000 if t < 30 else 8000 + (t-30)*10}
                for t in range(60)]
        self.assertEqual(handle_growth(rows[:40]), {})
        self.assertEqual(handle_growth(rows)["handles_s"], 10)
        self.assertTrue(handle_growth(rows)["retaining_handles"])
        for row in rows[30:]:
            row["handles"] = 8000
        self.assertFalse(handle_growth(rows)["retaining_handles"])
        del rows[-1]["handles"]
        with self.assertRaises(ValueError):
            handle_growth(rows)

    def test_background_growth_requires_both_signals_and_ignores_one_spike(self):
        rows = [{"t": t, "private_ws": 220+t, "private_commit": 500+t} for t in range(31)]
        self.assertTrue(growth(rows)["growing"])
        for row in rows:
            row["private_commit"] = 500
        rows[-1]["private_commit"] += 300
        self.assertFalse(growth(rows)["growing"])
        with self.assertRaises(ValueError):
            growth(rows[:18])

    def test_background_check_rejects_frozen_tabs_and_unexpected_animation(self):
        start = {i: {"state": "hidden" if i < 5 else "visible", "frames": 10, "ticks": 5}
                 for i in range(1, 6)}
        end = {i: dict(v, ticks=30) for i, v in start.items()}
        end[5]["frames"] += 60
        self.assertEqual(activity(start, end)["ticks"], [25]*5)
        for change in ({"frames": 12}, {"ticks": 5}, {"state": "visible"}):
            with self.assertRaises(ValueError):
                activity(start, {**end, 1: {**end[1], **change}})
        with self.assertRaises(ValueError):
            activity(start, {**end, 5: {**end[5], "frames": 10}})

    def test_memory_diagnostics_never_change_comparison_fields(self):
        import os
        probe = Mock()
        probe.ids.return_value = {os.getpid()}
        standard = Job.memory(probe)
        detailed = Job.memory(probe, details=True)
        self.assertEqual(set(standard), {"private_ws", "private_commit", "ws_sum", "processes"})
        self.assertEqual(standard["processes"], 1)
        self.assertGreaterEqual(detailed["shared_commit_sum"], 0)
        self.assertGreater(detailed["handles"], 0)
        free, remaining, limit = reserves_mib()
        self.assertGreater(free, 0)
        self.assertTrue(0 <= remaining <= limit)

    def test_video_check_requires_moving_and_repainted_players(self):
        line = "advancing players 4/4, min repaints 83"
        flags = ["--check", "--stress=4"]
        self.assertTrue(player_result(flags, line)["ok"])
        self.assertFalse(player_result(["--stress"], line)["ok"])
        self.assertFalse(player_result(flags, line.replace("83", "0"))["ok"])
        self.assertFalse(player_result(flags, line.replace("4/4", "3/4"))["ok"])
        self.assertFalse(player_result(flags, "stage 12 ok")["ok"])
        self.assertIsNone(player_result([], line))

    def test_video_check_excludes_ramp_up_and_shutdown(self):
        rows = [dict(seconds=t, cpu_time=2*t, private_ws=10*t, private_commit=20*t)
                for t in range(14)]
        self.assertEqual(steady_window(rows, 5, 9, 8),
                         dict(seconds=4, cpu_pct=25, private_ws_mib=70, private_commit_mib=140))
        self.assertIsNone(steady_window(rows, None, 9, 8))
        self.assertIsNone(steady_window(rows, 13, 9, 8))
        self.assertIsNone(steady_window(rows, 5, 9, 0))

    def test_video_stress_preserves_both_memory_reserves(self):
        self.assertFalse(enough_memory(True, 1049, 5000))
        self.assertFalse(enough_memory(True, 5000, 1549))
        self.assertTrue(enough_memory(True, 1050, 1550))
        self.assertFalse(enough_memory(False, 499, 999))
        self.assertFalse(enough_memory(False, 900, 599))
        self.assertTrue(enough_memory(False, 500, 600))

    def test_playback_gpu_starts_after_opening_and_ends_before_capture(self):
        job, gpu = Mock(), Mock()
        job.ids.return_value = {4, 12}
        previous = None
        for t in (-1, 0, .13, .5, .75, 1.1, 1.95, 2, 3):
            previous = sample_playback(gpu, job, t, 6, previous)
        gpu.begin_interval.assert_called_once()
        self.assertEqual(gpu.sample.call_count, 3)
        self.assertTrue(all(call.args == ({4, 12},) for call in gpu.sample.call_args_list))
        self.assertEqual(previous, 1.95)

    def test_playback_deltas_ignore_spikes_and_missing_or_changed_groups(self):
        rows = [dict(seconds=t/4, cpu_time=t/4, private_ws=35, private_commit=68,
                     processes=3, shared_commit_sum=100 if t < 12 else 103, handles=250-t)
                for t in range(21)]
        rows[4]["shared_commit_sum"] = 999
        stats = steady_window(rows, 1, 8, 8)
        self.assertEqual(stats["shared_sum_delta_mib"], 3)
        self.assertEqual(stats["handle_delta"], -12)
        del rows[5]["handles"]
        self.assertNotIn("handle_delta", steady_window(rows, 1, 8, 8))
        rows[10]["processes"] = 2
        self.assertNotIn("shared_sum_delta_mib", steady_window(rows, 1, 8, 8))

    def test_baseline_requires_two_quiet_seconds_with_both_memory_reserves(self):
        with (patch("run.CLOCK", side_effect=range(8)),
              patch("run.system_cpu", return_value=1),
              patch("run.time.sleep") as pause,
              patch("run.free_mib", return_value=3500),
              patch("run.commit_headroom_mib", side_effect=[2500, 1000, 2000, 2000])):
            self.assertEqual(baseline(), 0)
            self.assertEqual(pause.call_count, 4)

    def test_display_is_optional_and_never_guesses_the_initial_state(self):
        with session_display(False) as screen:
            self.assertIsNone(screen)
        screen = SessionDisplay()
        with patch.object(screen.ready, "wait", return_value=False):
            with self.assertRaises(RuntimeError):
                screen.wait_until_on()
        for state in (2, 0):
            screen.update(state)
            self.assertFalse(screen.on.is_set())
        screen.update(1)
        self.assertEqual(screen.wait_until_on(), 2)

    def test_baseline_restarts_after_display_change(self):
        screen = SessionDisplay()
        screen.update(1)
        def on_second(_):
            if pause.call_count == 2:
                screen.update(0)
                screen.update(1)
        with (patch("run.CLOCK", side_effect=range(8)),
              patch("run.system_cpu", return_value=1),
              patch("run.time.sleep", side_effect=on_second) as pause,
              patch("run.free_mib", return_value=3500),
              patch("run.commit_headroom_mib", return_value=2500)):
            self.assertEqual(baseline(screen), 0)
            self.assertEqual(pause.call_count, 4)

    def test_live_totals_require_same_process_and_creation_time(self):
        mib = 1024**2
        samples = [
            (100, 20, 1024, {"Zen": {(2, 8): (5, mib)}, "Walden": None}),
            (200, 90, 512, {"Zen": {(2, 8): (10, 2*mib)}, "Walden": {(8, 9): (2, mib)}}),
            (300, 180, 768, {"Zen": {(2, 12): (14, 3*mib)}}),
        ]
        cpu, free, rows = summarize(samples)
        self.assertEqual((cpu, free), (20, 768))
        self.assertEqual(rows, [("Walden", 1, None, 0), ("Zen", 2, 5, 1)])

    def test_unknown_samples_are_never_counted_as_idle(self):
        self.assertEqual(summarize([(10, 0, 123, {}), (20, 10, 123, {"Zen": None})]),
                         (0, 123, [("Zen", None, None, 0)]))
        with self.assertRaises(ValueError):
            summarize([(20, 10, 123, {}), (20, 10, 123, {})])

    @patch("diagnostics.os.cpu_count", return_value=8)
    def test_diagnostics_report_machine_cpu_and_distinguish_commit(self, _):
        samples = [dict(private_ws=ws, private_commit=commit)
                   for ws, commit in [(10, 40), (18, 52), (12, 45)]]
        self.assertEqual(resources(5, 2, samples),
                         dict(seconds=5, cpu_pct=5, private_mib=12, commit_mib=45,
                              first_mib=10, last_mib=12))
        for values in ((0, 1, samples), (5, -1, samples), (5, 1, [])):
            with self.assertRaises(ValueError):
                resources(*values)

    def test_gpu_counters_keep_only_the_job_and_dont_add_parallel_engines(self):
        values=[("pid_13_luid_0_phys_0_eng_0_engtype_3D",12.25),
                ("pid_15_luid_0_phys_0_eng_0_engtype_3D",7.75),
                ("pid_15_luid_0_phys_0_eng_2_engtype_3D",12),
                ("pid_14_luid_0_phys_0_eng_1_engtype_Copy",75),
                ("pid_13_luid_0_phys_0_eng_1_engtype_Copy",2)]
        self.assertEqual(grouped(values,{13,15}),{"3D":20, "Copy":2})

    def test_unknown_video_counters_are_not_reported_as_zero(self):
        with TemporaryDirectory() as folder:
            root=Path(folder)
            self.assertIsNone(video_logs(root)["sink_dropped"])
            (root/"media-1.log").write_text(
                "gst_video_decoder_setcaps:<vp9dec0> setcaps video/x-vp9\n"
                "<appsink0> rendered: 150, dropped: 3\n<audio> rendered: 80, dropped: 9")
            self.assertEqual(video_logs(root),dict(decoder="vp9dec0", sink_rendered=150, sink_dropped=3))

    def test_extra_diagnostics_do_not_change_the_control_page(self):
        with Lab() as lab:
            self.assertEqual(len(prepare(lab,"active")),5)
            self.assertIn(b"visibilitychange", lab.work["pages"]["page1"])
            prepare(lab,"script")
            self.assertIn(b"getComputedStyle", lab.work["pages"]["page1"])
            self.assertEqual(len(prepare(lab,"resume")),5)
            self.assertIn(b"visibilityState", lab.work["pages"]["page1"])
            lab.prepare("single")
            self.assertNotIn(b"getComputedStyle", lab.work["pages"]["page1"])

    def resume_events(self):
        events = []
        clock = iter(float(t) for t in count(1))
        def load(index, layout=5664, visible=False):
            events.append((next(clock), "load", index,
                           dict(layout=layout, visible="visible" if visible else "hidden")))
        for index in range(1, 6):
            load(index, visible=index == 5)
        return events

    def test_tab_points_follow_the_collapsed_rail_geometry(self):
        # Coluna única do trilho estreito, passada de 36 px a partir de (22, 67).
        self.assertEqual(tab_point(0),(22,67))
        self.assertEqual(tab_point(3),(22,67+3*36))

    def test_resume_state_counts_loads_and_finds_the_second(self):
        events = self.resume_events()
        counts, resumed = resume_state(events)
        self.assertEqual(counts, {i: 1 for i in range(1, 6)})
        self.assertIsNone(resumed)
        events.append((30.0, "load", 1, dict(layout=5664, visible="visible")))
        counts, resumed = resume_state(events)
        self.assertEqual(counts[1], 2)
        self.assertEqual(resumed, 30.0)

    def test_resume_case_confirms_the_native_suspension_invariants(self):
        events = self.resume_events()
        events.append((17.5, "load", 1, dict(layout=5664, visible="visible")))
        self.assertEqual(confirm_resume(events, 5), 17.5)

    def test_resume_confirmations_reject_suspension_misfires(self):
        events = self.resume_events()
        events.append((20.0, "load", 1, dict(layout=5664, visible="visible")))
        def without_resume(rows=None):
            return [e for e in (rows or events) if not (e[1] == "load" and e[2] == 1 and e[0] == 20.0)]
        # Uma suspensão que recarregou quem não devia (resto em espera quebrado).
        mistaken = events + [(21.0, "load", 3, dict(layout=5664, visible="hidden"))]
        with self.assertRaises(RuntimeError):
            confirm_resume(mistaken, 5)
        # Menu que fechou a aba alvo: o segundo load nunca chega.
        with self.assertRaises(RuntimeError):
            confirm_resume(without_resume(), 5)
        # A página reportou erro.
        with self.assertRaises(RuntimeError):
            confirm_resume(events + [(22.0, "error", 1, dict(cause="script"))], 5)
        # Conteúdo restaurado com layout diferente.
        events[-1] = (20.0, "load", 1, dict(layout=9999, visible="visible"))
        with self.assertRaises(RuntimeError):
            confirm_resume(events, 5)
        # A retomada voltou oculta em vez de visível.
        events[-1] = (20.0, "load", 1, dict(layout=5664, visible="hidden"))
        with self.assertRaises(RuntimeError):
            confirm_resume(events, 5)
        # A aba ativa na abertura não é a última aberta.
        swapped = [(e[0], e[1], e[2], dict(e[3], visible="visible" if e[2] == 1 else "hidden"))
                   if e[1] == "load" and e[0] < 10 else e for e in events]
        with self.assertRaises(RuntimeError):
            confirm_resume(swapped, 5)

    def test_resume_summary_reports_median_and_marks_short_p95(self):
        with self.assertRaises(ValueError):
            resume_summary([])
        self.assertEqual(resume_summary([3.0, 1.0, 2.0]),
                         dict(median_ms=2.0, p95_ms="amostras insuficientes"))
        ten = [float(i) for i in range(1, 11)]
        summary = resume_summary(ten)
        self.assertEqual(summary["median_ms"], 5.5)
        self.assertEqual(summary["p95_ms"], round(percentile(ten, .95), 3))

    def test_balanced_and_no_duplicate_trials(self):
        jobs = list(schedule(BROWSERS, SCENARIOS, 5, 1))
        self.assertCountEqual(jobs, product(range(1,6), SCENARIOS, BROWSERS))
        for kind in SCENARIOS:
            order = [b for i,k,b in jobs if k==kind]
            for pos in range(5):
                self.assertCountEqual(order[pos::5], BROWSERS)

    def test_extra_scenarios_rotate_like_the_standard_battery(self):
        # O padrão da bateria permanece 1 aba, 5 abas e vídeo; 20 e 50 abas só
        # entram quando pedidos, com o mesmo revezamento.
        self.assertEqual(SCENARIOS,("single","five","video"))
        self.assertEqual(EXTRA_SCENARIOS,("twenty","fifty"))
        choices = SCENARIOS+EXTRA_SCENARIOS
        jobs = list(schedule(BROWSERS, choices, 5, 1))
        self.assertCountEqual(jobs, product(range(1,6), choices, BROWSERS))
        for kind in choices:
            order = [b for i,k,b in jobs if k==kind]
            for pos in range(5):
                self.assertCountEqual(order[pos::5], BROWSERS)

    def test_private_fixture_ranges_and_expired_addresses(self):
        with Lab() as lab:
            urls = lab.prepare("five")
            self.assertEqual(len(set(urls)),5)
            client = HTTPConnection("127.0.0.1", lab.server_port, timeout=4)
            def read(path,headers=None):
                client.request("GET",path, headers=headers or {})
                response=client.getresponse()
                return response.status,response.read()
            page = urlsplit(urls[0]).path
            self.assertEqual(read(page)[0],200)
            self.assertEqual(read("/")[0],404)
            clip = urlsplit(lab.prepare("video")[0]).path.rsplit("/",1)[0]+"/clip.webm"
            self.assertEqual(read(page)[0],404)
            self.assertEqual(read(clip,{"Range":"bytes=123-140"}),(206,lab.clip[123:141]))
            self.assertEqual(read(clip,{"Range":"bytes=9-2"})[0],416)
            client.close()

    def test_twenty_tab_fixture_serves_and_collects_every_page(self):
        with Lab() as lab:
            urls = lab.prepare("twenty")
            self.assertEqual(len(set(urls)),PAGES_PER_SCENARIO["twenty"])
            self.assertEqual(len(lab.work["pages"]),20)
            client = HTTPConnection("127.0.0.1", lab.server_port, timeout=4)
            path = urlsplit(urls[-1]).path
            client.request("GET",path)
            self.assertEqual(client.getresponse().status,200)
            def post(index):
                client.request("POST",urlsplit(urls[0]).path.rsplit("/",1)[0]+f"/data/load/{index}",
                               body=b"{}",headers={"Content-Type":"application/json"})
                return client.getresponse().status
            self.assertEqual(post(20),200)
            self.assertEqual(post(21),404)
            self.assertEqual(lab.work["events"][0][2],20)
            client.close()

    @staticmethod
    def examples():
        # Synthetic placeholders exclusively for unit testing validation. The
        # metadata (round, attempt, date) matches what every run() row carries,
        # including rejected ones, because export() reads it.
        return [
            dict(browser=name,scenario=kind,round=i,attempt=1,
                 date="2026-01-01T10:00:00-03:00",ok=True,accepted=True,
                 baseline_cpu=1,other_cpu=1,min_free=1800,private_ws=1,
                 private_commit=2,cpu=1,processes=1,sample_s=5,windows=[[1240,800]],
                 samples_mib=[1]*11,load_ms=i,first_ms=i,
                 docs=[dict(layout=5664,scale=1,visible="visible" if j==0 else "hidden")
                       for j in range(5 if kind=="five" else 1)],
                 task=dict(signature=4838,height=128320,items=192,ms=i),
                 video=dict(width=800,height=450,delta=5,elapsed=5))
            for i,kind,name in schedule(BROWSERS,SCENARIOS,5,1)
        ]

    def test_visibility_requires_one_foreground_tab_and_a_known_state_for_the_rest(self):
        row = next(r for r in self.examples() if r["scenario"] == "five")
        row["docs"].reverse()
        self.assertTrue(one_visible_page(row))
        self.assertIs(check_visibility(row), row)
        for state in ("prerender", None, "visible"):
            row["docs"][0]["visible"] = state
            self.assertFalse(check_visibility(row)["accepted"])
        row["docs"][0]["visible"] = "hidden"
        row["docs"][-1]["visible"] = "hidden"
        rejected = check_visibility(row)
        self.assertTrue(rejected["visibility_rejected"])
        self.assertFalse(rejected["accepted"])
        self.assertTrue(row["accepted"])
        self.assertEqual(rejected["docs"], row["docs"])
        self.assertEqual(check_visibility(rejected), rejected)
        self.assertEqual(check_visibility({"ok": False, "error": "timeout"}),
                         {"ok": False, "error": "timeout"})

    def test_interrupted_screen_invalidates_even_an_initially_visible_page(self):
        rows = [dict(r, date="2026-12-28T12:00:00") for r in self.speed_examples()]
        trial = dict(rows[0], date="2026-12-28T11:00:00", load_ms=0.5, first_ms=0.5,
                     display_interrupted=True)
        self.assertFalse(one_visible_page(trial))
        self.assertFalse(check_visibility(trial)["accepted"])
        with self.assertRaises(ValueError):
            validate([trial, *rows[1:]], startup=True)
        self.assertEqual(first_completed([trial, *rows])["Walden"]["single"]["load_ms"][0], 1)

    def test_hidden_loads_cannot_win_the_first_attempt_or_replace_valid_trials(self):
        rows = [dict(r, date="2026-12-28T12:00:00") for r in self.speed_examples()]
        bad = dict(rows[0],date="2026-12-28T11:00:00",load_ms=0.5,first_ms=0.5,
                   docs=[dict(layout=5664,scale=1,visible="hidden")])
        with self.assertRaises(ValueError):
            validate([bad, *rows[1:]], startup=True)
        self.assertEqual(len(validate([bad, *rows[1:]], startup=True, legacy_visibility=True)), 50)
        self.assertEqual(len(validate([check_visibility(bad), *rows], startup=True)), 50)
        self.assertEqual(first_completed([bad, *rows])["Walden"]["single"]["load_ms"][0], 1)

    def test_retries_do_not_bias_result(self):
        rows=self.examples()
        # A rejected attempt from run() keeps the same metadata as an accepted
        # one; only the verdict differs.
        records=validate([dict(browser="Walden",scenario="single",round=1,accepted=False)]+rows)
        self.assertEqual(len(records),75)
        self.assertEqual(aggregate(records)["Walden"]["single"]["load_ms"],[1,2,3,4,5])
        with self.assertRaises(ValueError):
            validate(rows+[rows[0]])
        with self.assertRaises(ValueError):
            validate(rows[:-1])

    def test_incomplete_and_overloaded_trials_rejected(self):
        for changes in [dict(other_cpu=36),dict(min_free=995),dict(windows=[]),
                        dict(docs=[]),dict(ok=False),dict(samples_mib=[10])]:
            rows=self.examples()
            rows[0].update(changes)
            with self.assertRaises(ValueError):
                validate(rows)
        rows=self.examples()
        next(r for r in rows if r["scenario"]=="video")["video"]["delta"]=0
        with self.assertRaises(ValueError):
            validate(rows)

    def speed_examples(self):
        rows=[r for r in self.examples() if r["scenario"]!="video"]
        for r in rows:
            snapshot=dict(elapsed_ms=10,cpu_ms=2,other=1,free=1800)
            r.update(startup=True,at_load=snapshot.copy(),at_end=snapshot.copy())
        return rows

    @patch("run.free_mib",return_value=2000)
    @patch("run.CLOCK",return_value=20.5)
    @patch("run.system_cpu",return_value=11.75)
    @patch("run.NCPU",4)
    def test_cpu_excludes_the_browser_tree(self,*_):
        job=Mock()
        job.cpu.return_value=1.25
        self.assertEqual(startup_sample(job,(20,10)),
                         dict(elapsed_ms=500,cpu_ms=1250,other=25,free=2000))

    def test_no_mixing_between_protocols(self):
        speed=self.speed_examples()
        self.assertEqual(len(validate(speed,startup=True)),50)
        for data,is_speed in [(speed,False),(self.examples(),True),(speed[1:],True),(speed+speed[:1],True)]:
            with self.assertRaises(ValueError):
                validate(data,startup=is_speed)
        for name in ("at_load","at_end"):
            rows=self.speed_examples()
            rows[0][name]["other"]=25.1
            rows[0]["other_cpu"]=25.1
            with self.assertRaises(ValueError):
                validate(rows,startup=True)

    def test_sensitivity_uses_each_slot_once_even_after_resuming(self):
        rows=[dict(r,date="2026-12-28T12:00:00-03:00") for r in self.speed_examples()]
        original=rows[0]
        retry=dict(original,accepted=False,other_cpu=38,load_ms=7,date="2026-12-28T11:00:00-03:00")
        failed=dict(retry,ok=False,load_ms=12,date="2026-12-28T10:55:00-03:00")
        later=dict(retry,load_ms=9,date="2026-12-28T11:10:00-03:00")
        samples=rows+[later,failed,retry]
        self.assertEqual(first_completed(samples)["Walden"]["single"]["load_ms"],[7,2,3,4,5])
        self.assertEqual(len(validate(samples,startup=True)),50)
        self.assertEqual(original["load_ms"],1)

    def resumo_lines(self,path,name="resumo.csv"):
        lines=(path/name).read_text(encoding="utf-8-sig").splitlines()
        return lines[0].split(";"),[line.split(";") for line in lines[1:]]

    def test_p95_matches_reference_with_ten_or_more_samples(self):
        # Cálculo de referência: na série ordenada, a posição é (n-1)*0,95 e o
        # valor é interpolado entre os dois vizinhos (mesmo método do report).
        def reference(values):
            ordered=sorted(values)
            position=(len(ordered)-1)*0.95
            lower=int(position)
            return ordered[lower]+(ordered[lower+1]-ordered[lower])*(position-lower)
        samples=[5,1,4,2,3,10,6,9,7,8,3,2]
        self.assertEqual(round(percentile(samples,.95),3),round(reference(samples),3))
        rounds=self.examples()
        rows=rounds+[dict(r,round=r["round"]+5,load_ms=r["round"]+5) for r in rounds]
        speed=self.speed_examples()
        opening=speed+[dict(r,round=r["round"]+5,load_ms=r["round"]+5) for r in speed]
        self.assertEqual(len(validate(rows)),150)
        for r in rows+opening:
            r.update(attempt=1,date="2026-01-01T10:00:00-03:00")
        with TemporaryDirectory() as tmp,redirect_stdout(StringIO()):
            path=Path(tmp)
            export(rows,path,opening)
            header,summary=self.resumo_lines(path)
            header_abertura,abertura=self.resumo_lines(path,"resumo-abertura.csv")
        column=header.index("p95 até carregar (ms)")
        # Rodadas 1..10 por combinação: valores de 1 a 10, p95 de referência 9,55.
        expected=f"{reference(range(1,11)):.2f}".replace(".",",")
        self.assertEqual(expected,"9,55")
        self.assertEqual({row[column] for row in summary},{expected})
        column_abertura=header_abertura.index("p95 até carregar (ms)")
        self.assertEqual({row[column_abertura] for row in abertura},{expected})

    def test_p95_is_marked_insufficient_with_five_samples(self):
        self.assertEqual(p95_of(list(range(9))),"amostras insuficientes")
        with TemporaryDirectory() as tmp,redirect_stdout(StringIO()):
            path=Path(tmp)
            export(self.examples(),path,self.speed_examples())
            header,summary=self.resumo_lines(path)
            header_abertura,abertura=self.resumo_lines(path,"resumo-abertura.csv")
        column=header.index("p95 até carregar (ms)")
        self.assertEqual({row[column] for row in summary},{"amostras insuficientes"})
        column_abertura=header_abertura.index("p95 até carregar (ms)")
        self.assertEqual({row[column_abertura] for row in abertura},{"amostras insuficientes"})

    def test_resting_cpu_column_marks_only_static_scenarios(self):
        self.assertEqual(resting_cpu_verdict("single",1.0),"reprovado")
        self.assertEqual(resting_cpu_verdict("single",RESTING_CPU_LIMIT),"aprovado")
        self.assertEqual(resting_cpu_verdict("video",0.0),"")
        # Todo cenário estático é julgado, presente ou futuro; o tipo de página
        # vem de config, não de um conjunto fixo de cenários.
        for kind in ("twenty","fifty"):
            self.assertEqual(resting_cpu_verdict(kind,0.0),"aprovado")
            self.assertEqual(resting_cpu_verdict(kind,1.0),"reprovado")
        with TemporaryDirectory() as tmp,redirect_stdout(StringIO()):
            path=Path(tmp)
            export(self.examples(),path)
            header,failing=self.resumo_lines(path)
            column=header.index("CPU em repouso (critério: até 0,5%)")
            verdicts={row[1]:row[column] for row in failing}
            export([dict(r,cpu=0.2) for r in self.examples()],path)
            _,passing=self.resumo_lines(path)
            quiet={row[1]:row[column] for row in passing}
        self.assertEqual(verdicts,{"1 aba":"reprovado","5 abas":"reprovado","Vídeo":""})
        self.assertEqual(quiet,{"1 aba":"aprovado","5 abas":"aprovado","Vídeo":""})

    def twenty_examples(self):
        # Mesmo gabarito dos exemplos sintéticos, com vinte documentos por
        # tentativa e sem tarefa de JS nem vídeo (cenário estático).
        return [
            dict(browser=name,scenario="twenty",round=i,ok=True,accepted=True,
                 baseline_cpu=1,other_cpu=1,min_free=1800,private_ws=1,
                 private_commit=2,cpu=1,processes=1,sample_s=5,windows=[[1240,800]],
                 samples_mib=[1]*11,load_ms=i,first_ms=i,
                 docs=[dict(layout=5664,scale=1,visible="visible" if j==0 else "hidden")
                       for j in range(PAGES_PER_SCENARIO["twenty"])])
            for i,name in product(range(1,6),BROWSERS)
        ]

    def test_rejecting_every_trial_fails_loudly_with_no_accepted_measurements(self):
        # Caso degenerado (revisão A2): sem aceitas, a validação recusa em vez
        # de passar em silêncio e produzir relatório vazio.
        rejected=[dict(r,accepted=False) for r in self.examples()]
        self.assertEqual(len(validate(self.examples())),75)
        with self.assertRaises(ValueError):
            validate(rejected)

    def test_validation_derives_the_document_count_from_the_scenario(self):
        rows=self.twenty_examples()
        self.assertEqual(len(validate(rows)),25)
        rows[0]["docs"]=rows[0]["docs"][:19]
        with self.assertRaises(ValueError):
            validate(rows)
        rows=self.twenty_examples()
        rows[0]["scenario"]="tweny"
        with self.assertRaises(ValueError):
            validate(rows)

    def test_visibility_expects_one_visible_among_twenty_hidden(self):
        row=dict(scenario="twenty",docs=[dict(visible="hidden") for _ in range(20)])
        row["docs"][3]["visible"]="visible"
        self.assertTrue(one_visible_page(row))
        row["docs"][7]["visible"]="visible"
        self.assertFalse(one_visible_page(row))
        row["docs"][7]["visible"]="prerender"
        self.assertFalse(one_visible_page(row))
        # Cenário estático: o critério de CPU em repouso se aplica (A3).
        self.assertEqual(resting_cpu_verdict("twenty",0.0),"aprovado")

    def test_cold_rows_are_flagged_and_never_mix_with_the_warm_series(self):
        rows=[dict(r,cold=True) for r in self.examples()]
        self.assertEqual(len(validate(rows)),75)
        with self.assertRaises(ValueError):
            validate(self.examples()+rows[:1])
        speed=[dict(r,cold=True) for r in self.speed_examples()]
        self.assertEqual(len(validate(speed,startup=True)),50)
        with self.assertRaises(ValueError):
            validate(speed[:1]+self.speed_examples(),startup=True)
        self.assertEqual(labels_for(True)["single"],"1 aba (fria)")
        self.assertEqual(labels_for(False)["single"],"1 aba")
        with TemporaryDirectory() as tmp,redirect_stdout(StringIO()):
            path=Path(tmp)
            export(rows,path)
            header,summary=self.resumo_lines(path)
            _,medicoes=self.resumo_lines(path,"medicoes.csv")
            html=(path/"Comparativo.html").read_text(encoding="utf-8")
        self.assertIn("(fria)",summary[0][1])
        self.assertIn("(fria)",medicoes[0][1])
        self.assertIn("partida fria",html)

    def test_cold_profile_is_recreated_and_spares_the_warm_profile(self):
        with TemporaryDirectory() as tmp:
            folder=Path(tmp)
            warm=reset_profile(folder,"Walden",False)
            (warm/"marca.txt").write_text("aquecido",encoding="utf-8")
            cold=reset_profile(folder,"Walden",True)
            self.assertEqual(warm.parent,cold.parent)
            self.assertEqual(list(cold.iterdir()),[])
            (cold/"perfil.json").write_text("{}",encoding="utf-8")
            again=reset_profile(folder,"Walden",True)
            self.assertEqual(again,cold)
            self.assertEqual(list(again.iterdir()),[])
            self.assertEqual((warm/"marca.txt").read_text(encoding="utf-8"),"aquecido")
            self.assertEqual(reset_profile(folder,"Walden",False),warm)

    def test_rebuild_both_series_from_exported_data(self):
        general,opening=self.examples(),self.speed_examples()
        for r in general+opening:
            r.update(attempt=1,date="2026-01-01T10:00:00-03:00")
        with TemporaryDirectory() as tmp,redirect_stdout(StringIO()):
            path=Path(tmp)
            export(general,path)
            self.assertFalse((path/"abertura.csv").exists())
            export(general,path,opening)
            self.assertEqual(len((path/"abertura.csv").read_text(encoding="utf-8-sig").splitlines()),51)
            self.assertEqual(len((path/"medicoes.csv").read_text(encoding="utf-8-sig").splitlines()),76)
            replica=path/"new"
            export(read_sources([path/"medicoes.jsonl"]),replica,read_sources([path/"abertura.jsonl"]))
            self.assertEqual((path/"Comparativo.html").read_bytes(),(replica/"Comparativo.html").read_bytes())


if __name__=="__main__":
    main()
