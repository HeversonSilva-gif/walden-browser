"""Verification of measurement and aggregation rules; no production profiles."""
from http.client import HTTPConnection
from contextlib import redirect_stdout
from io import StringIO
from itertools import product
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from unittest.mock import Mock, patch
from urllib.parse import urlsplit

from config import BROWSERS
from fixtures import Lab
from gpu import grouped
from diagnostics import prepare, video_logs
from report import aggregate, export, first_completed, read_sources, validate
from run import SCENARIOS, schedule, startup_sample


class ProtocolTests(TestCase):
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
            lab.prepare("single")
            self.assertNotIn(b"getComputedStyle", lab.work["pages"]["page1"])

    def test_balanced_and_no_duplicate_trials(self):
        jobs = list(schedule(BROWSERS, SCENARIOS, 5, 1))
        self.assertCountEqual(jobs, product(range(1,6), SCENARIOS, BROWSERS))
        for kind in SCENARIOS:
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

    @staticmethod
    def examples():
        # Synthetic placeholders exclusively for unit testing validation.
        return [
            dict(browser=name,scenario=kind,round=i,ok=True,accepted=True,
                 baseline_cpu=1,other_cpu=1,min_free=1800,private_ws=1,
                 private_commit=2,cpu=1,processes=1,sample_s=5,windows=[[1240,800]],
                 samples_mib=[1]*11,load_ms=i,first_ms=i,
                 docs=[dict(layout=5664,scale=1)]*(5 if kind=="five" else 1),
                 task=dict(signature=4838,height=128320,items=192,ms=i),
                 video=dict(width=800,height=450,delta=5,elapsed=5))
            for i,kind,name in schedule(BROWSERS,SCENARIOS,5,1)
        ]

    def test_retries_do_not_bias_result(self):
        rows=self.examples()
        records=validate([dict(accepted=False)]+rows)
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
