#!/usr/bin/env python3
"""Relevé de l'hôte pour la page Infra de Moli : écrit data/infra.json (écriture atomique).

Lancé chaque minute par cron. Lecture seule : docker ps / stats, df, systemctl --failed.
Usage : infra-export.py <chemin de infra.json>
"""
import json
import os
import re
import subprocess
import sys
import time

SORTIE = sys.argv[1]
UNITES = {"B": 1, "kB": 1000, "KB": 1000, "MB": 1000**2, "GB": 1000**3, "KiB": 1024, "MiB": 1024**2, "GiB": 1024**3}


def run(cmd, timeout=40):
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout).stdout


def octets(texte):
    m = re.match(r"\s*([\d.]+)\s*([A-Za-z]+)", texte)
    return int(float(m.group(1)) * UNITES.get(m.group(2), 1)) if m else None


def conteneurs():
    stats = {}
    for ligne in run(["docker", "stats", "--no-stream", "--format", "{{json .}}"]).splitlines():
        s = json.loads(ligne)
        stats[s["Name"]] = (
            float(s["CPUPerc"].strip("%") or 0),
            octets(s["MemUsage"].split("/")[0]),
        )
    sortie = []
    for ligne in run(["docker", "ps", "-a", "--format", "{{json .}}"]).splitlines():
        c = json.loads(ligne)
        statut = c.get("Status", "")
        sante = "unhealthy" if "(unhealthy)" in statut else "healthy" if "(healthy)" in statut else None
        cpu, mem = stats.get(c["Names"], (None, None))
        sortie.append({
            "name": c["Names"], "image": c.get("Image", ""), "state": c.get("State", ""),
            "status": statut, "health": sante, "cpu": cpu, "memory": mem,
        })
    return sorted(sortie, key=lambda c: (c["state"] != "running", -(c["cpu"] or 0)))


def disques():
    sortie = []
    for ligne in run(["df", "-B1", "-x", "tmpfs", "-x", "devtmpfs", "-x", "squashfs", "-x", "overlay", "-x", "efivarfs",
                      "--output=target,size,used,avail"]).splitlines()[1:]:
        cible, total, utilise, libre = ligne.rsplit(None, 3)
        total, utilise, libre = int(total), int(utilise), int(libre)
        if total < 10 * 1024**3:
            continue
        sortie.append({
            "path": cible, "label": "Système" if cible == "/" else cible,
            "total": total, "used": utilise, "free": libre,
            "percent": round(100 * utilise / total, 1),
        })
    # Plusieurs dossiers montés d'un même volume (le NAS) : une seule ligne.
    uniques = {}
    for d in sortie:
        cle = (d["total"], d["used"] // 10**9)
        if cle not in uniques or d["path"] == "/":
            uniques[cle] = d
        if d["path"].startswith("/mnt/nas"):
            uniques[cle] = {**d, "path": "/mnt/nas", "label": "NAS"}
    return sorted(uniques.values(), key=lambda d: d["path"] != "/")


def echecs():
    return [l.split()[1] if l.startswith("●") else l.split()[0]
            for l in run(["systemctl", "--failed", "--no-legend", "--plain"]).splitlines() if l.strip()]


donnees = {"ts": int(time.time() * 1000), "containers": conteneurs(), "disks": disques(), "failed": echecs()}
tmp = SORTIE + ".tmp"
with open(tmp, "w") as f:
    json.dump(donnees, f, ensure_ascii=False)
os.replace(tmp, SORTIE)
