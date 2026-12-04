#!/usr/bin/env python3
"""U5 (CPU en reposo) y U6 (memoria con salida intermitente) de los dos prototipos.

Mismo método para iced y GPUI: se lanza el binario con el motor libghostty-vt y se mide
desde fuera con `ps` (tiempo de CPU acumulado y RSS del proceso de la interfaz y de sus
descendientes: shells, programas y vigilante).

  python3 -I scripts/medir-u5-u6.py u5 iced   # dos shells de inicio de sesión; 10 s + 60 s
  python3 -I scripts/medir-u5-u6.py u6 gpui   # autoprueba u6; 60 s + 600 s, muestra cada 10 s
  python3 -I scripts/medir-u5-u6.py u6 gpui 1av   # el tercer argumento va en el nombre de los archivos

Escribe results/u5-<interfaz>[-<sufijo>].json o results/u6-<interfaz>[-<sufijo>].json.
"""
import json
import math
import os
import signal
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
TAG = ""  # «-<sufijo>» del tercer argumento
VALID_GAP_S = 10


def ps_table():
    out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time=,comm="], capture_output=True, text=True).stdout
    rows = {}
    for line in out.splitlines():
        parts = line.split(None, 4)
        if len(parts) < 5:
            continue
        pid, ppid, rss, cpu, comm = parts
        rows[int(pid)] = (int(ppid), int(rss), cpu_seconds(cpu), comm)
    return rows


def cpu_seconds(t):
    # macOS: «M:SS.cc» o «H:MM:SS.cc» (con «D-» delante si pasa de un día).
    days = 0
    if "-" in t:
        d, t = t.split("-", 1)
        days = int(d)
    secs = 0.0
    for part in t.split(":"):
        secs = secs * 60 + float(part)
    return days * 86400 + secs


def descendants(rows, root):
    kids, todo = [], [root]
    while todo:
        p = todo.pop()
        for pid, (ppid, *_rest) in rows.items():
            if ppid == p:
                kids.append(pid)
                todo.append(pid)
    return kids


def sample(root):
    rows = ps_table()
    if root not in rows:
        return None
    kids = descendants(rows, root)
    _, rss, cpu, _ = rows[root]
    return {
        "t": time.monotonic(),
        "app_rss_kib": rss,
        "app_cpu_s": cpu,
        "hijos_rss_kib": sum(rows[k][1] for k in kids),
        "hijos_cpu_s": sum(rows[k][2] for k in kids),
        "hijos": sorted({rows[k][3].rsplit("/", 1)[-1] for k in kids}),
        "pids_hijos": kids,
    }


def t_975(df):
    # Cuantil 0,975 de la t de Student (aproximación de Cornish-Fisher; error < 0,001 con df ≥ 10).
    z = 1.959964
    return z + (z**3 + z) / (4 * df) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * df**2)


def regression(xs, ys):
    n = len(xs)
    mx, my = sum(xs) / n, sum(ys) / n
    sxx = sum((x - mx) ** 2 for x in xs)
    slope = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx
    intercept = my - slope * mx
    resid = [y - (intercept + slope * x) for x, y in zip(xs, ys)]
    se = math.sqrt(sum(r * r for r in resid) / (n - 2) / sxx)
    half = t_975(n - 2) * se
    return {"n": n, "pendiente": slope, "ic95": [slope - half, slope + half], "error_tipico": se, "ordenada": intercept, "compatible_con_cero": slope - half <= 0 <= slope + half}


def launch(ui, extra_env, log_path):
    env = {k: v for k, v in os.environ.items() if not k.startswith("ZELLIJ")}
    env["VKTERM_POC_ENGINE"] = "ghostty"
    env.update(extra_env)
    log = open(log_path, "w")
    return subprocess.Popen([os.path.join(ROOT, "target/release", f"poc-{ui}")], cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT), log


def stop(proc, known_kids):
    report = {"terminado_por": "sí mismo" if proc.poll() is not None else "SIGTERM"}
    if proc.poll() is None:
        proc.send_signal(signal.SIGTERM)
        try:
            proc.wait(timeout=15)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            report["terminado_por"] = "SIGKILL (no respondió a SIGTERM en 15 s)"
    time.sleep(3)
    alive = [p for p in known_kids if p in ps_table()]
    report["descendientes_vivos_3s_despues"] = alive
    for p in alive:
        try:
            os.kill(p, signal.SIGKILL)
        except ProcessLookupError:
            pass
    return report


def u5(ui):
    warm, span, step = 10, 60, 5
    proc, log = launch(ui, {}, os.path.join(ROOT, f"results/u5-{ui}{TAG}.log"))
    time.sleep(warm)
    first = sample(proc.pid)
    series, kids = [first], set(first["pids_hijos"])
    end = first["t"] + span
    while time.monotonic() < end:
        time.sleep(min(step, max(0.0, end - time.monotonic())))
        s = sample(proc.pid)
        if s is None:
            break
        series.append(s)
        kids |= set(s["pids_hijos"])
    last = series[-1]
    wall = last["t"] - first["t"]
    app = (last["app_cpu_s"] - first["app_cpu_s"]) / wall * 100
    hijos = (last["hijos_cpu_s"] - first["hijos_cpu_s"]) / wall * 100
    tramos = [round((b["app_cpu_s"] - a["app_cpu_s"]) / (b["t"] - a["t"]) * 100, 3) for a, b in zip(series, series[1:])]
    end_report = stop(proc, kids)
    log.close()
    res = {
        "medida": "U5 CPU en reposo",
        "interfaz": ui,
        "motor": "libghostty-vt 1.0.1",
        "condiciones": "dos shells de inicio de sesión ($SHELL -l) en reposo, sin teclas; ventana sin tocar",
        "metodo": "ps -o time (CPU acumulada, usuario + sistema) del proceso de la interfaz al principio y al final; % = ΔCPU / Δreloj",
        "calentamiento_s": warm,
        "duracion_s": round(wall, 2),
        "cpu_media_app_pct": round(app, 3),
        "cpu_media_hijos_pct": round(hijos, 3),
        "cpu_app_por_tramo_de_5s_pct": tramos,
        "procesos_hijos": first["hijos"],
        "umbral": "≤ 2 % de CPU media",
        "cumple": app <= 2.0,
        "cierre": end_report,
        "muestras": [{k: v for k, v in s.items() if k != "pids_hijos"} for s in series],
    }
    return res


def drawing_check(ui, path):
    """Validez de U6: cada ráfaga de salida (segundos seguidos con bytes en el panel B) tiene
    que tener algún fotograma construido en los VALID_GAP_S s desde que empieza (resolución
    de 1 s). Las ráfagas que empiezan a menos de VALID_GAP_S s del final quedan sin evaluar."""
    try:
        with open(path) as f:
            st = json.load(f)
    except (OSError, ValueError) as e:
        return {"valida": False, "motivo": f"sin autoprueba legible: {e}"}
    frames = st.get("fotogramas_construidos_por_segundo") or []
    data = st.get("bytes_panel_b_por_segundo") or []
    n = max(len(frames), len(data))
    frames = frames + [0] * (n - len(frames))
    bursts, start = [], None
    for s in range(n + 1):
        active = s < n and data[s] > 0
        if active and start is None:
            start = s
        elif not active and start is not None:
            bursts.append((start, s - 1))
            start = None
    with_frame, without, pending = 0, [], 0
    for b0, _ in bursts:
        if b0 + VALID_GAP_S >= n:
            pending += 1
        elif sum(frames[b0:b0 + VALID_GAP_S + 1]) > 0:
            with_frame += 1
        else:
            without.append(b0)
    vis = st.get("visibilidad")
    if vis is None:
        visibility = "no disponible: iced 0.14 no transmite el estado de oclusión de la ventana (winit lo detecta); la persona anota si estuvo visible" if ui == "iced" else "sin avisos"
    else:
        hidden, last = 0.0, None
        for v in vis + [{"t_s": st.get("duracion_s", 0), "visible": True}]:
            if last is not None and not last["visible"]:
                hidden += v["t_s"] - last["t_s"]
            last = v
        visibility = {"cambios": vis, "segundos_oculta": round(hidden, 1)}
    return {
        "valida": bool(bursts) and not without and with_frame > 0,
        "criterio_validez": f"cada ráfaga de salida con algún fotograma construido en los {VALID_GAP_S} s desde su comienzo (resolución de 1 s)",
        "fotogramas_construidos": sum(frames),
        "nota_fotogramas": "construidos, no presentados: la presentación en pantalla no se mide (U3 sigue parcial)",
        "rafagas": {"total": len(bursts), "con_fotograma": with_frame, "sin_fotograma": len(without), "segundos_sin_fotograma": without, "sin_evaluar_al_final": pending},
        "bytes_panel_b": st.get("bytes_leidos_panel_b"),
        "visibilidad": visibility,
    }


def u6(ui):
    warm, span, step = 60, 600, 10
    out = os.path.join(ROOT, f"results/u6-{ui}{TAG}-autoprueba.json")
    proc, log = launch(ui, {"VKTERM_POC_SELFTEST": "u6", "VKTERM_POC_SELFTEST_SECS": str(warm + span + 20), "VKTERM_POC_SELFTEST_OUT": out}, os.path.join(ROOT, f"results/u6-{ui}{TAG}.log"))
    t0 = time.monotonic()
    series, kids = [], set()
    nxt = t0 + warm
    while nxt <= t0 + warm + span + 0.5:
        time.sleep(max(0.0, nxt - time.monotonic()))
        s = sample(proc.pid)
        if s is None:
            break
        s["min_desde_calentamiento"] = (s["t"] - t0 - warm) / 60
        series.append(s)
        kids |= set(s["pids_hijos"])
        nxt += step
    try:
        proc.wait(timeout=60)
    except subprocess.TimeoutExpired:
        pass
    end_report = stop(proc, kids)
    log.close()
    drawing = drawing_check(ui, out)
    xs = [s["min_desde_calentamiento"] for s in series]
    app = regression(xs, [s["app_rss_kib"] / 1024 for s in series])
    total = regression(xs, [(s["app_rss_kib"] + s["hijos_rss_kib"]) / 1024 for s in series])
    res = {
        "medida": "U6 memoria estable",
        "interfaz": ui,
        "motor": "libghostty-vt 1.0.1",
        "condiciones": "autoprueba u6: panel A con cat en reposo; panel B con ráfagas de 20 000 líneas cada 5 s (scrollback de 10 000 líneas, lleno desde la primera ráfaga)",
        "metodo": "RSS de ps cada 10 s tras 60 s de calentamiento; regresión lineal por mínimos cuadrados (MiB/min) con IC del 95 %",
        "umbral": "pendiente de la regresión lineal compatible con cero fuera del scrollback",
        "regresion_app_mib_por_min": app,
        "regresion_app_mas_hijos_mib_por_min": total,
        "cumple": app["compatible_con_cero"],
        "valida": drawing["valida"],
        "dibujo": drawing,
        "rss_app_mib_min_max": [min(s["app_rss_kib"] for s in series) / 1024, max(s["app_rss_kib"] for s in series) / 1024],
        "cierre": end_report,
        "muestras": [{k: v for k, v in s.items() if k != "pids_hijos"} for s in series],
    }
    return res


def main():
    global TAG
    if len(sys.argv) not in (3, 4) or sys.argv[1] not in ("u5", "u6") or sys.argv[2] not in ("iced", "gpui"):
        sys.exit(__doc__)
    kind, ui = sys.argv[1], sys.argv[2]
    if len(sys.argv) == 4:
        TAG = "-" + sys.argv[3]
    res = u5(ui) if kind == "u5" else u6(ui)
    path = os.path.join(ROOT, f"results/{kind}-{ui}{TAG}.json")
    with open(path, "w") as f:
        json.dump(res, f, ensure_ascii=False, indent=2)
    keys = ("cpu_media_app_pct", "cpu_media_hijos_pct", "cumple") if kind == "u5" else ("regresion_app_mib_por_min", "rss_app_mib_min_max", "cumple", "valida", "dibujo")
    print(json.dumps({k: res[k] for k in keys}, ensure_ascii=False))
    print("cierre:", json.dumps(res["cierre"], ensure_ascii=False))


if __name__ == "__main__":
    main()
