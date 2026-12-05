#!/usr/bin/env python3
"""zenterm master controller (in-session substrate). Only the master runs this.
usage: master.py accept ID      re-run ID's oracle; on PASS mark [x], log evidence, refresh Gantt
       master.py submit ID      mark [_] (worker handoff harvested)
       master.py reject ID NOTE mark [ ] and log note
       master.py status         counts + frontier
"""
import sys, re, json, subprocess, hashlib, pathlib, datetime, os
ROOT = pathlib.Path(__file__).resolve().parent.parent
SK = pathlib.Path.home() / ".claude/skills/execution-cron-builder/scripts"
MAN = ROOT / "blueprints/blueprint_stack.json"
EVID = ROOT / "verify/receipts/acceptance.tsv"
SPEC_VERSION = "zenterm-exec-spec/v1"
ITEM = re.compile(r"^- \[(.)\] \[([A-Z]{3}-\d{3})\] ")

def items():
    out = {}
    for bp in json.loads(MAN.read_text())["blueprints"]:
        p = ROOT / bp["path"]; cur = None
        for line in p.read_text().splitlines():
            m = ITEM.match(line)
            if m:
                cur = m.group(2); out[cur] = {"mark": m.group(1), "bp": bp["blueprint_id"], "path": p, "deps": [], "oracle": None}
            elif cur and line.startswith("  - oracle: "):
                out[cur]["oracle"] = line.split(": ", 1)[1].strip()
            elif cur and line.startswith("  - depends_on: "):
                out[cur]["deps"] = [d.strip().split("#")[-1] for d in line.split(": ", 1)[1].strip("[] ").split(",") if d.strip()]
    return out

def setmark(iid, mark):
    it = items()[iid]; s = it["path"].read_text()
    s2, n = re.subn(rf"^- \[.\] \[{iid}\] ", f"- [{mark}] [{iid}] ", s, flags=re.M)
    assert n == 1, iid
    it["path"].write_text(s2)

def gantt():
    subprocess.run([sys.executable, str(SK / "render_stack_gantt.py"), str(MAN), "--repo-root", str(ROOT)], check=True, stdout=subprocess.DEVNULL)

def accept(iid):
    its = items(); it = its[iid]
    unmet = [d for d in it["deps"] if its[d]["mark"] != "x"]
    if unmet:
        print(f"REFUSE {iid}: deps not accepted: {unmet}"); return 2
    env = dict(os.environ, PATH=f"{pathlib.Path.home()}/.rustup/toolchains/stable-aarch64-apple-darwin/bin:{pathlib.Path.home()}/.cargo/bin:/opt/homebrew/bin:" + os.environ["PATH"])
    t0 = datetime.datetime.now()
    r = subprocess.run(["bash", it["oracle"]], cwd=ROOT, capture_output=True, text=True, env=env)
    out = r.stdout + r.stderr
    logp = ROOT / f"verify/receipts/{iid}.log"; logp.write_text(out)
    print(out[-3000:])
    if r.returncode != 0:
        print(f"REJECT {iid}: oracle exit {r.returncode}"); return 1
    tree = subprocess.run(["git", "write-tree"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    setmark(iid, "x"); gantt()
    if not EVID.exists(): EVID.write_text("item\toracle\texit\toutput_sha256\tgit_tree\taccepted_at\tseconds\tspec\n")
    with EVID.open("a") as f:
        f.write(f"{iid}\t{it['oracle']}\t0\t{hashlib.sha256(out.encode()).hexdigest()}\t{tree}\t{t0.isoformat(timespec='seconds')}\t{(datetime.datetime.now()-t0).seconds}\t{SPEC_VERSION}\n")
    print(f"ACCEPT {iid}"); return 0

def status():
    its = items(); c = {" ": 0, "_": 0, "x": 0}
    for v in its.values(): c[v["mark"]] += 1
    ready = [k for k, v in its.items() if v["mark"] != "x" and all(its[d]["mark"] == "x" for d in v["deps"])]
    print(f"[x]={c['x']} [_]={c['_']} [ ]={c[' ']}  acceptance-frontier={ready}")

if __name__ == "__main__":
    a = sys.argv[1:]
    if a[0] == "accept": sys.exit(accept(a[1]))
    if a[0] == "submit": setmark(a[1], "_"); gantt()
    if a[0] == "reject": setmark(a[1], " "); gantt(); open(ROOT/"verify/receipts/rejections.tsv","a").write(f"{a[1]}\t{datetime.datetime.now().isoformat(timespec='seconds')}\t{' '.join(a[2:])}\n")
    if a[0] == "status": status()
