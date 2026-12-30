#!/usr/bin/env python3
"""Independent, network-key-free HTTP evidence for a built Candel node.

All prices in this runner are synthetic arithmetic fixtures, never app defaults,
quotes or trading recommendations. No external market or broker is contacted.
"""
import argparse
import contextlib
import hashlib
import json
import math
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

DAY_START = 1_767_225_600_000_000_000
MINUTE = 60_000_000_000
FIXED = 100_000_000
PORTFOLIO = "/api/v1/cluster/portfolio"
NO_TRADES = 'plot(close, "Fixture close")'
LONG = 'signal_long(close > 0, "One fixture position")'
WORKERS = ("/app/file-worker.mjs", "/mobile/file-worker.mjs",
           "/js/local-worker-entry.mjs", "/js/price-file-worker.mjs")


def timestamp(i):
    return DAY_START + i * MINUTE


def series(label, indices, cash):
    return {"symbol": label, "candles": [dict(timestamp_ns=timestamp(i), open=cash * FIXED,
            high=cash * FIXED, low=cash * FIXED, close=cash * FIXED, volume=0) for i in indices]}


def config(capital, fees=0, spread=None, ppy=None):
    value = {"initial_capital":capital,"weighting":"equal_weight","commission_bps":fees,
             "slippage_bps":0,"allow_short":False,"target_annual_vol_pct":None,"periods_per_year":ppy}
    if spread is not None:
        value["spread_bps"] = spread
    return value


@contextlib.contextmanager
def node(executable):
    """Only variables required by the OS, no real provider or account settings."""
    with tempfile.TemporaryDirectory(prefix="candel-portfolio-proof-") as private:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        origin = f"http://127.0.0.1:{port}"
        env = {k:os.environ[k] for k in ("PATH","SystemRoot","WINDIR","TEMP","TMP","TMPDIR") if k in os.environ}
        env.update(CANDEL_DATA_DIR=private,CANDEL_BIND=f"127.0.0.1:{port}",TOKIO_WORKER_THREADS="2")
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        def api(path, body=None, status=200, raw=False):
            req = urllib.request.Request(origin+path, data=None if body is None else json.dumps(body).encode(),
                                         headers={} if body is None else {"Content-Type":"application/json"})
            try:
                response = opener.open(req, timeout=15)
            except urllib.error.HTTPError as error:
                response = error
            with response as r:
                data = r.read()
                assert r.status==status,(path, r.status, status, data[:300])
                if raw:
                    return r.headers.get_content_type(),data
                return json.loads(data) if status==200 else data.decode()
        with subprocess.Popen([str(executable)],cwd=private,env=env,stdin=subprocess.DEVNULL,
                              stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,
                              creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0)) as child:
            try:
                end=time.monotonic()+12
                while True:
                    if child.poll() is not None:
                        raise RuntimeError("private daemon exited before readiness")
                    try:
                        assert api("/health")["capabilities"]["broker_execution"] is False
                        break
                    except OSError:
                        if time.monotonic()>=end:
                            raise
                        time.sleep(.05)
                yield api
            finally:
                child.terminate()
                try:
                    child.wait(10)
                except subprocess.TimeoutExpired:
                    child.kill();child.wait()


def near(observed, expected):
    assert isinstance(observed,(int,float)) and math.isclose(observed,expected,rel_tol=1e-10,abs_tol=1e-9),(observed,expected)


def oracle(api, explicit_spread):
    # The two lists intentionally have a missing interior minute and different end
    # points. The report must use exactly the independently calculated intersection.
    a = list(range(80)); b = [v for v in range(1,81) if v!=25]
    common=sorted(set(a)&set(b)); calibration=max(25,len(common)//3)
    assets=[series("FIXTURE:A",a,100),series("FIXTURE:B",b,50)]
    observed=api(PORTFOLIO,{"assets":assets,"script_source":NO_TRADES,"config":config(3)})
    assert observed["common_timestamp_bars"]==len(common)==78
    assert observed["original_bars_per_asset"]==[len(a),len(b)]
    assert observed["calibration_bars"]==calibration
    assert observed["evaluation_bars"]==len(common)-calibration
    assert observed["calibration_through_ns"]==timestamp(common[calibration-1])
    assert observed["evaluated_from_ns"]==timestamp(common[calibration])
    assert [x["timestamp_ns"] for x in observed["equity_curve"]]==[timestamp(t) for t in common[calibration:]]
    near(observed["final_equity"],3);near(observed["net_profit"],0)
    assert observed["total_trades"]==0 and observed["correlation_matrix"]==[[None,None],[None,None]]
    assert all(observed[k] is None for k in ("sharpe_ratio","sortino_ratio","sharpe_per_observation","sortino_per_observation","diversification_ratio"))
    for sleeve in observed["asset_attributions"]:
        near(sleeve["allocated_capital"],1.5); assert sleeve["win_rate_pct"] is None
    print(f"PASS exact fees-free/no-trade fixture: {len(a)}+{len(b)} source bars, {len(common)} common, {calibration} calibration, {len(common)-calibration} independently matched evaluation timestamps; 2 x 1.50 notional")
    # For an always-long, constant-price sleeve with 100% allocation, entry and
    # exit fill spreads/commissions each occur once. Independent closed-form oracle:
    # units = capital / ((1+fee) * entry_price); final cash = units * exit_price * (1-fee).
    scenarios=[(1,False)] if not explicit_spread else [(1,False),(0,True),(1,True),(25,True)]
    for side_bps,send_spread in scenarios:
        cap=10000; fee=.01
        cfg=config(cap,100,side_bps if send_spread else None)
        out=api(PORTFOLIO,{"assets":[assets[0]],"script_source":LONG,"config":cfg})
        if explicit_spread:
            assert out["execution_assumptions"]=={"commission_bps":100.0,"slippage_bps":0.0,
                    "spread_bps":float(side_bps),"cost_basis":"per_side_basis_points"}
        spread=side_bps/10000
        expected=cap*(1-fee)/(1+fee)*(1-spread)/(1+spread)
        assert out["total_trades"]==1
        near(out["final_equity"],expected);near(out["net_profit"],expected-cap)
        near(out["equity_curve"][-1]["equity"],expected)
        near(out["equity_curve"][-1]["drawdown_pct"],(cap-expected)*100/cap)
        near(out["max_drawdown_pct"],(cap-expected)*100/cap)
        assert out["sharpe_ratio"] is None and out["periods_per_year"] is None
        print(f"PASS one forced-close fixture, 100 bps commission each side, {side_bps} bps spread each side: independent ending equity {expected:.8f}, last point and drawdown agree")
    if explicit_spread:
        for bad_spread,bad_slippage in ((-.1,0),(10_000,0),(3000,7000),(9999,2)):
            invalid=config(3,0,bad_spread);invalid["slippage_bps"]=bad_slippage
            detail=api(PORTFOLIO,{"assets":[assets[0]],"script_source":LONG,"config":invalid},400)
            assert "spread" in detail
        # Independently check both adverse fill inputs are additive, not just serialized.
        cfg=config(10000,0,9);cfg["slippage_bps"]=16
        out=api(PORTFOLIO,{"assets":[assets[0]],"script_source":LONG,"config":cfg})
        assert out["execution_assumptions"]=={"commission_bps":0.0,"slippage_bps":16.0,
                "spread_bps":9.0,"cost_basis":"per_side_basis_points"}
        near(out["final_equity"],10000*(1-.0025)/(1+.0025))
        print("PASS 9 bps spread + 16 bps slippage give a 25 bp adverse fill each way; 4 invalid price adjustments rejected")
    wrong=series("FIXTURE:B",b,50)
    for bar in wrong["candles"]:
        bar["timestamp_ns"]+=1
    api(PORTFOLIO,{"assets":[assets[0],wrong],"script_source":NO_TRADES,"config":config(3)},400)
    invalid=config(3);invalid["target_annual_vol_pct"]=15
    api(PORTFOLIO,{"assets":assets,"script_source":NO_TRADES,"config":invalid},400)
    missing=api("/api/v1/backtest/run",{"exchange":"BCXE","ticker":"1AAPLm","tf":"1D","limit":60,"source":NO_TRADES},503)
    assert "TWELVE_DATA_API_KEY" in missing
    print("PASS disjoint input clocks and ungrounded annual risk target rejected; separate provider route returned 503 without a key, not invented history")


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--daemon",type=Path,required=True)
    parser.add_argument("--expect-sha256")
    parser.add_argument("--check-file-workers",action="store_true")
    parser.add_argument("--explicit-spread",action="store_true")
    args=parser.parse_args()
    exe=args.daemon.resolve(strict=True)
    with exe.open("rb") as f:
        digest=hashlib.file_digest(f,"sha256").hexdigest()
    if args.expect_sha256:
        assert digest==args.expect_sha256.lower(),"not the requested executable"
    with node(exe) as api:
        oracle(api,args.explicit_spread)
        if args.check_file_workers:
            for path in WORKERS:
                mime,body=api(path,raw=True)
                assert mime in ("text/javascript","application/javascript") and body.strip(),(path,mime)
                print(f"PASS worker {path}: HTTP 200 {mime} ({len(body)} bytes)")
    print("Verified local Candel daemon SHA256:",digest)


if __name__=="__main__":
    main()
